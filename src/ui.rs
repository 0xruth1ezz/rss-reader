//! Narrow interface between the bundled, trusted TSX application and Rust.
//! Feedly's browser has no JS bridge to this module.
use crate::{
    db::{Filter, Library},
    feedly, local,
    state::State,
};
use nsh_core::prelude::*;
use serde_json::{Value, json};

pub fn sets() -> Vec<Registry> {
    let mut reader = Registry::ui_set("reader/store");
    reader.module::<Reader>();
    vec![nsh_base::registry(), reader]
}

pub fn bundle() -> nsh_engine::Bundle {
    let mut bundle =
        nsh_engine::Bundle::source(include_str!(concat!(env!("OUT_DIR"), "/reader.js")).into());
    bundle.app_id = Some("io.github.0xruth1ezz.rssreader".into());
    bundle
}

#[cfg(test)]
pub fn engine(fixture: &str) -> nsh_engine::EngineConfig {
    let mut bundle = bundle();
    if !fixture.is_empty() {
        let source = include_str!(concat!(env!("OUT_DIR"), "/reader.js"));
        bundle = nsh_engine::Bundle::source(format!(
            "globalThis.__fixture = {};\n{source}",
            json!(fixture)
        ));
    }
    nsh_engine::EngineConfig {
        ui_sets: sets(),
        viewport: size(px(1260.), px(820.)),
        environment: nsh_core::platform::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        },
        ..nsh_engine::EngineConfig::new(bundle)
    }
}
#[cfg(not(test))]
fn library() -> anyhow::Result<Library> {
    let dirs = directories::ProjectDirs::from("io", "rss-reader", "NetNewsWire")
        .ok_or_else(|| anyhow::anyhow!("无法定位本地目录"))?;
    std::fs::create_dir_all(dirs.data_local_dir())?;
    Library::open(&dirs.data_local_dir().join("library.sqlite"))
}
#[cfg(test)]
fn library() -> anyhow::Result<Library> {
    let path = global::<Option<std::path::PathBuf>>().get_untracked();
    Library::open(path.as_deref().unwrap_or(std::path::Path::new(":memory:")))
}

fn stamp(ts: i64, long: bool) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| {
            let t = dt.with_timezone(&chrono::Local);
            let fmt = if long {
                "%Y 年 %m 月 %d 日   %H:%M"
            } else if t.date_naive() == chrono::Local::now().date_naive() {
                "%H:%M"
            } else {
                "%m/%d"
            };
            t.format(fmt).to_string()
        })
        .unwrap_or_default()
}

// Each surface owns one store. Keep full article bodies off the list channel.
struct Store {
    state: Option<State>,
    model: Signal<Value>,
    rows: Signal<Value>,
    feeds: Signal<Value>,
    article: Signal<Value>,
}
impl Default for Store {
    fn default() -> Self {
        let rows = signal(json!([]));
        let feeds = signal(json!([]));
        let article = signal(Value::Null);
        let model = signal(Value::Null);
        let state = match library() {
            Err(error) => {
                model.set(json!({"fatal":format!("无法打开本地资料库。{error}")}));
                None
            }
            Ok(db) => {
                let a = State::new(db);
                let widths = a.db().widths();
                let oauth = feedly::registration_available();
                effect(move || {
                    rows.set(a.rows.with(|all|Value::Array(all.iter().map(|r|json!({
                        "id":r.id,"title":r.title,"date":stamp(r.date,false),"time":r.date,"read":r.read,
                        "star":r.star,"source":r.source,"body":r.body.split_whitespace().collect::<Vec<_>>().join(" ")
                    })).collect())));
                });
                effect(move || {
                    feeds.set(a.feeds.with(|all| {
                        Value::Array(all.iter().map(|f|json!({
                        "key":f.key,"name":f.name,"folder":f.folder,"remote":f.remote,
                        "unread":f.unread,"error":f.error,"collapsed":f.collapsed
                    })).collect())
                    }));
                });
                effect(move || {
                    article.set(a.selection.with(|sel| {
                        sel.as_ref().map_or(Value::Null, |item| {
                            let mut data = json!(item);
                            data["date"] = stamp(item.date, true).into();
                            data["time"] = item.date.into();
                            data
                        })
                    }));
                });
                effect(move || {
                    a.feeds.with(|_| ());
                    model.set(json!({
                        "filter":a.filter.get(),"scope":a.scope.get(),"query":a.query.get(),"busy":a.busy.get(),
                        "status":a.status.get(),"adding":a.adding.get(),"editing":a.editing.get(),
                        "write":a.write.get(),"writeError":a.write_error.get(),
                        "stream":a.stream.get(),"streamError":a.stream_error.get(),
                        "unreadSources":a.unread_sources.get(),"catalog":a.catalog.get(),"hits":a.hits.get(),"toolResult":a.tool_result.get(),
                        "legacy":a.db().legacy_marks().unwrap_or_default(),
                        "pending":a.db().has_pending().unwrap_or_default(),
                        "draft":a.draft.get(),"folder":a.folder.get(),"remote":a.remote_add.get(),
                        "login":a.login.get(),"web":a.web_profile.with(Option::is_some),"profile":a.web_profile.get(),
                        "restoring":a.restoring.get(),"webReady":a.web_ready.get(),
                        "notice":a.web_notice.get(),"load":a.web_load.get(),
                        "connected":a.connected(),"renewable":a.renewable(),"cached":a.cached(),
                        "oauth":oauth,"widths":widths,
                    }));
                });
                Some(a)
            }
        };
        Self {
            state,
            model,
            feeds,
            rows,
            article,
        }
    }
}

#[module]
pub struct Reader;
#[module]
impl Reader {
    pub fn logo() -> String {
        use base64::Engine;
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD
                .encode(include_bytes!(concat!(env!("OUT_DIR"), "/logo.png")))
        )
    }
    pub fn model(_fixture: String, _cx: &mut ModuleCx) -> Signal<Value> {
        #[cfg(test)]
        if let Some(path) = _fixture.strip_prefix("database:") {
            global::<Option<std::path::PathBuf>>().set(Some(path.into()));
        }
        let store = global::<Store>();
        #[cfg(test)]
        if !_fixture.is_empty()
            && !_fixture.starts_with("database:")
            && let Some(state) = store.with_untracked(|s| s.state)
        {
            feedly::tests::setup(&_fixture, state);
        }
        store.with_untracked(|s| s.model)
    }
    pub fn rows(_cx: &mut ModuleCx) -> Signal<Value> {
        global::<Store>().with_untracked(|s| s.rows)
    }
    pub fn feeds(_cx: &mut ModuleCx) -> Signal<Value> {
        global::<Store>().with_untracked(|s| s.feeds)
    }
    pub fn article(_cx: &mut ModuleCx) -> Signal<Value> {
        global::<Store>().with_untracked(|s| s.article)
    }
    pub fn dispatch(name: String, value: Value, _cx: &mut ModuleCx) {
        if let Some(state) = global::<Store>().with_untracked(|s| s.state)
            && let Err(e) = dispatch(state, &name, value)
        {
            state.status.set(e.to_string());
        }
    }
}

fn dispatch(a: State, name: &str, value: Value) -> anyhow::Result<()> {
    use anyhow::Context;
    let string = || value.as_str().unwrap_or_default().to_string();
    match name {
        "refresh" => a.refresh(),
        "filter" => a.choose(serde_json::from_value::<Filter>(value)?),
        "scope" => a.set_scope(serde_json::from_value(value)?),
        "collapseGroups" => {
            a.db().collapse_groups(serde_json::from_value(value)?)?;
            a.catalog.set(a.db().catalog()?);
        }
        "toggleFolder" => {
            let (remote, folder): (bool, String) = serde_json::from_value(value)?;
            a.db().toggle_folder(remote, &folder)?;
            a.feeds.set(a.db().feeds()?);
            a.catalog.set(a.db().catalog()?);
        }
        "query" => {
            a.query.set(string());
            a.search();
        }
        "select" => a.select(value.as_i64().context("无效文章")?),
        "read" | "star" => {
            if let Some(article) = a.selection.get_untracked() {
                a.mark(
                    &[article.id],
                    name == "star",
                    if name == "star" {
                        !article.star
                    } else {
                        !article.read
                    },
                )
            }
        }
        "all" | "markScope" => {
            let unread = |rows: &[crate::db::Article]| {
                rows.iter()
                    .filter(|r| !r.read)
                    .map(|r| r.id)
                    .collect::<Vec<_>>()
            };
            let ids = if name == "markScope" {
                let filter = serde_json::from_value(value)?;
                unread(&a.db().list(&filter, "")?)
            } else {
                a.rows.with_untracked(|rows| unread(rows))
            };
            if ids.is_empty() {
                return Ok(());
            }
            let answer = nsh_base::alert_dialog()
                .title(format!(
                    "将{}的 {} 篇文章标为已读？",
                    if name == "all" {
                        "当前列表"
                    } else {
                        "所选来源"
                    },
                    ids.len()
                ))
                .cancel("cancel", "取消")
                .action("yes", "全部已读")
                .show();
            a.run(async move {
                if answer
                    .await
                    .is_ok_and(|r| r.action.as_deref() == Some("yes"))
                {
                    a.mark(&ids, false, true)
                }
                Ok(())
            })
        }
        "begin" if !a.login.get_untracked() => {
            let (remote, folder) = if let Some(flag) = value.as_bool() {
                (flag, String::new())
            } else {
                serde_json::from_value::<(bool, String)>(value)?
            };
            anyhow::ensure!(!remote || a.can_sync(), "请先登录 Feedly");
            a.status.set(String::new());
            a.editing.set(None);
            a.draft.set(String::new());
            a.folder.set(folder);
            a.remote_add.set(remote);
            a.adding.set(true);
        }
        "cancel" => a.close_add(),
        "add" => {
            let [draft, folder] = serde_json::from_value::<[String; 2]>(value)?;
            a.status.set(String::new());
            a.draft.set(draft);
            a.folder.set(folder);
            a.add()
        }
        "edit" | "remove" => {
            let feed = a
                .feeds
                .with_untracked(|fs| fs.iter().find(|f| f.key == string()).cloned())
                .context("找不到订阅")?;
            if feed.remote {
                if name == "remove" && a.can_sync() {
                    a.remove_remote(feed)
                }
            } else if name == "edit" {
                a.edit(feed)
            } else {
                a.remove(Some(feed.key))
            }
        }
        "opml" => a.opml(value == true),
        "manage" => a.manage(serde_json::from_value(value)?)?,
        "unreadSources" => {
            let enabled = serde_json::from_value(value)?;
            a.db().save_unread_sources(enabled)?;
            a.unread_sources.set(enabled);
        }
        "feedlyOpml" => a.feedly_opml(value == true),
        "importMarks" => a.import_marks()?,
        "forget" => a.remove(None),
        "web" => a.open_web()?,
        "disconnect" => a.disconnect()?,
        "sync" => a.sync(),
        "api" if !a.busy.get_untracked() && !a.web_open() => {
            a.close_add();
            a.login.set(true)
        }
        "dismiss" => a.login.set(false),
        "token" if a.login.get_untracked() && !a.web_open() => {
            a.connect(feedly::Session::manual(&string())?)
        }
        #[cfg(windows)]
        "authorized" => {
            if let Some(grant) = value.as_u64().and_then(feedly::login::take) {
                a.authorize(async move { blocking(move || feedly::redeem(grant)).await? })
            }
        }
        "webEvent" => {
            let (name, data): (String, Value) = serde_json::from_value(value)?;
            a.web_event(&NativeEvent {
                name: name.into(),
                data,
            });
        }
        "open" => {
            let url = local::web_url(&string())?;
            let answer = open_url(url.to_string());
            a.run(async move {
                anyhow::ensure!(answer.await, "无法打开浏览器");
                Ok(())
            });
        }
        "resize" => {
            let [left, middle] = serde_json::from_value::<[u32; 2]>(value)?;
            a.db().save_widths(left, middle)?;
        }
        _ => {}
    }
    Ok(())
}

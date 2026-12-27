//! Opt-in web reader. Only the official Feedly page performs networking.
//! Do not expose a generic fetch or JavaScript bridge to either side.
use super::sources::{Catalog, Operation, Ordering};
use super::{Article, Feed, parse_article, parse_collections};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    Mark {
        star: bool,
        value: bool,
        ids: Vec<String>,
    },
    Manage {
        action: Operation,
    },
    Subscription {
        add: bool,
        folder: String,
        key: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    pub ticket: u64,
    pub generation: u64,
    pub user: String,
    pub change: Change,
}

impl Write {
    pub fn valid(&self) -> bool {
        if !user_id(&self.user) || self.ticket == 0 {
            return false;
        }
        match &self.change {
            Change::Mark { ids, .. } => {
                !ids.is_empty()
                    && ids.len() <= 100
                    && ids.iter().all(|id| {
                        !matches!(id.as_str(), "" | "." | "..")
                            && id.len() <= 1024
                            && !id.contains(',')
                    })
            }
            Change::Manage { action } => action.valid(&self.user),
            Change::Subscription { folder, key, .. } => {
                !folder.trim().is_empty()
                    && folder.len() <= 512
                    && key
                        .strip_prefix("feed/")
                        .is_some_and(|url| crate::local::web_url(url).is_ok())
            }
        }
    }
    #[cfg(any(windows, test))]
    pub fn script(&self) -> Result<String> {
        ensure!(self.valid(), "无效的 Feedly 操作");
        // The only dynamic argument is a serialized, typed change.
        Ok(format!(
            "({})({})",
            include_str!("write.js"),
            serde_json::to_string(self)?
        ))
    }
}

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const HOME: &str = "https://feedly.com/i/my/me";

// A fresh profile for every explicit connection. Never reuse disconnected
// profiles, even if the runtime has not finished removing their data.
pub fn new_profile() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("无法创建 Feedly 浏览器配置"))?;
    Ok(format!("reader-{:032x}", u128::from_le_bytes(bytes)))
}

pub fn valid_profile(name: &str) -> bool {
    name.strip_prefix("reader-")
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn user_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

// Only navigate to a reader page. Never navigate to a caller-supplied URL.
pub fn all_page(id: &str) -> Option<String> {
    user_id(id).then(|| {
        format!("https://feedly.com/i/collection/content/user%2F{id}%2Fcategory%2Fglobal.all")
    })
}

fn https(u: &Url) -> bool {
    u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && u.password().is_none()
}

pub fn reader(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        https(&u)
            && matches!(u.host_str(), Some("feedly.com" | "www.feedly.com"))
            && u.path().starts_with("/i/")
    })
}

#[derive(Debug, PartialEq)]
pub enum Endpoint {
    Profile,
    Preferences,
    Collections,
    Stream(String),
}

fn owner(id: &str) -> Option<&str> {
    let (user, path) = id.strip_prefix("user/")?.split_once('/')?;
    (user_id(user) && (path.starts_with("category/") || path.starts_with("tag/"))).then_some(user)
}

impl Endpoint {
    // Called BEFORE asking WebView2 for content. Never access request headers,
    // request bodies, auth endpoints, login pages or browser storage.
    pub fn match_get(page: &str, method: &str, url: &str) -> Option<Self> {
        if !reader(page) || method != "GET" {
            return None;
        }
        let u = Url::parse(url).ok()?;
        if !https(&u) || !matches!(u.host_str(), Some("api.feedly.com" | "cloud.feedly.com")) {
            return None;
        }
        match u.path() {
            "/v3/profile" => Some(Self::Profile),
            "/v3/preferences" => Some(Self::Preferences),
            "/v3/collections" => Some(Self::Collections),
            "/v3/streams/contents" => {
                let mut ids = u.query_pairs().filter(|(k, _)| k == "streamId");
                let stream = ids.next()?.1;
                if ids.next().is_some()
                    || stream.len() > 4096
                    || (owner(&stream).is_none() && !stream.starts_with("feed/"))
                {
                    return None;
                }
                Some(Self::Stream(stream.into_owned()))
            }
            _ => None,
        }
    }
}

pub fn json_type(s: &str) -> bool {
    s.split(';')
        .next()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
}

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub generation: u64,
    pub user: String,
    pub feeds: Vec<Feed>,
    #[serde(default)]
    pub catalog: Option<Catalog>,
    pub entries: Vec<(String, Article)>,
    pub stream_received: bool,
}

#[derive(Default)]
pub struct Collector {
    generation: u64,
    profile: Option<String>,
    folders: Option<(Option<String>, Vec<Feed>)>,
    catalog: Option<Catalog>,
    changed: bool,
    ordering: Ordering,
    waiting: Vec<(String, Article)>,
    stream_owner: Option<String>,
    stream_received: bool,
    rejected: bool,
}

impl Collector {
    pub fn waiting_for(&self, generation: u64) -> Option<&'static str> {
        if generation != self.generation || self.rejected {
            None
        } else if self.profile.is_none() {
            Some("need-profile")
        } else if self.folders.is_none() {
            Some("need-folders")
        } else {
            None
        }
    }

    pub fn receive(
        &mut self,
        generation: u64,
        endpoint: Endpoint,
        bytes: &[u8],
    ) -> Result<Option<Batch>> {
        if generation < self.generation {
            return Ok(None);
        }
        if generation != self.generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        if self.rejected {
            return Ok(None);
        }
        ensure!(bytes.len() <= MAX_BYTES, "Feedly 网页响应过大");
        match endpoint {
            Endpoint::Profile => {
                // Ignore all other fields, including account details.
                #[derive(Deserialize)]
                struct Profile {
                    id: String,
                }
                let id = serde_json::from_slice::<Profile>(bytes)?.id;
                ensure!(user_id(&id), "无效的账户标识");
                if self.profile.as_ref().is_some_and(|old| old != &id) {
                    self.rejected = true;
                }
                self.profile = Some(id);
            }
            Endpoint::Preferences => {
                self.ordering = Ordering::parse(&serde_json::from_slice(bytes)?);
                if let Some(catalog) = &mut self.catalog {
                    catalog.apply_order(&self.ordering);
                    self.changed = true;
                }
            }
            Endpoint::Collections => {
                let data: Value = serde_json::from_slice(bytes)?;
                let folders = data.as_array().context("缺少订阅分组")?;
                let mut id = None;
                for folder in folders {
                    let current = folder["id"]
                        .as_str()
                        .and_then(owner)
                        .context("缺少个人分组标识")?;
                    if id.replace(current).is_some_and(|prev| prev != current) {
                        self.rejected = true;
                    }
                }
                let mut catalog = Catalog::parse(folders)?;
                catalog.apply_order(&self.ordering);
                self.catalog = Some(catalog);
                self.changed = true;
                self.folders = Some((id.map(str::to_owned), parse_collections(&data)?));
            }
            Endpoint::Stream(stream) => {
                let data: Value = serde_json::from_slice(bytes)?;
                ensure!(
                    data["id"].as_str().is_none_or(|v| v == stream),
                    "文章流标识不匹配"
                );
                if let Some(id) = owner(&stream)
                    && self
                        .stream_owner
                        .replace(id.to_string())
                        .is_some_and(|old| old != id)
                {
                    self.rejected = true;
                }
                let items = data["items"].as_array().context("缺少文章列表")?;
                self.stream_received = true;
                for item in items
                    .iter()
                    .take(100usize.saturating_sub(self.waiting.len()))
                {
                    let Some(key) = item["origin"]["streamId"].as_str() else {
                        continue;
                    };
                    if !key.starts_with("feed/") || (stream.starts_with("feed/") && key != stream) {
                        continue;
                    }
                    if let Ok(entry) = parse_article(key, item) {
                        self.waiting.push(entry)
                    }
                }
            }
        }
        ensure!(!self.rejected, "网页账户发生变化");
        let (Some(user), Some((folder_owner, feeds))) = (&self.profile, &self.folders) else {
            return Ok(None);
        };
        if [folder_owner, &self.stream_owner]
            .into_iter()
            .flatten()
            .any(|id| id != user)
        {
            self.rejected = true;
            anyhow::bail!("网页账户不匹配");
        }
        let keys: HashSet<_> = feeds.iter().map(|f| &f.key).collect();
        let entries = self
            .waiting
            .drain(..)
            .filter(|(key, _)| keys.contains(key))
            .collect();
        Ok(Some(Batch {
            generation,
            user: user.clone(),
            feeds: feeds.clone(),
            catalog: if std::mem::take(&mut self.changed) {
                self.catalog.clone()
            } else {
                None
            },
            stream_received: std::mem::take(&mut self.stream_received),
            entries,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Filter, Library};
    use nsh_core::prelude::{px, size};
    use serde_json::json;

    const PROFILE: &[u8] = br#"{"id":"demo","email":"discard-me","other":"discard-me"}"#;
    const GROUPS: &[u8] = br#"[{"id":"user/demo/category/news","label":"News","feeds":[
        {"id":"feed/https://example.test/rss","title":"Journal","private":"discard-me"}]}]"#;
    const STREAM: &str = "user/demo/category/global.all";
    const ITEMS: &[u8] = br#"{"id":"user/demo/category/global.all","items":[
        {"id":"one","title":"Web story","unread":true,"extra":"discard-me",
        "origin":{"streamId":"feed/https://example.test/rss"},
        "summary":{"content":"<p>Hello</p><script>discard-me</script>"}},
        {"id":"other","title":"discard-me","unread":true,"origin":{"streamId":"feed/https://other.test"}}
    ]}"#;
    fn fixture() -> Batch {
        let mut c = Collector::default();
        assert!(
            c.receive(2, Endpoint::Stream(STREAM.into()), ITEMS)
                .unwrap()
                .is_none()
        );
        assert!(
            c.receive(2, Endpoint::Collections, GROUPS)
                .unwrap()
                .is_none()
        );
        assert_eq!(c.waiting_for(2), Some("need-profile"));
        c.receive(2, Endpoint::Profile, PROFILE).unwrap().unwrap()
    }

    #[test]
    fn only_selected_reader_responses_are_accepted() {
        let profile = "https://api.feedly.com/v3/profile?ct=feedly.desktop";
        assert_eq!(
            Endpoint::match_get(HOME, "GET", profile),
            Some(Endpoint::Profile)
        );
        assert_eq!(
            Endpoint::match_get(
                HOME,
                "GET",
                "https://api.feedly.com/v3/streams/contents?streamId=user%2Fdemo%2Fcategory%2Fglobal.all"
            ),
            Some(Endpoint::Stream(STREAM.into()))
        );
        assert!(reader(&all_page("demo").unwrap()));
        assert!(all_page("other/../login").is_none());
        assert!(Endpoint::match_get(HOME, "POST", profile).is_none());
        assert!(
            Endpoint::match_get("https://accounts.google.com/i/auth", "GET", profile).is_none()
        );
        assert!(Endpoint::match_get("https://feedly.com.test/i/my", "GET", profile).is_none());
        for url in [
            "https://api.feedly.com/v3/auth/token",
            "https://api.feedly.com/v3/markers",
            "https://api.feedly.com/v3/streams/contents?streamId=user/demo/category/news&streamId=feed/abc",
            "https://api.feedly.com.example.test/v3/profile",
            "http://api.feedly.com/v3/profile",
            "https://api.feedly.com:9999/v3/profile",
            "https://user@api.feedly.com/v3/collections",
        ] {
            assert!(Endpoint::match_get(HOME, "GET", url).is_none(), "{url}");
        }
        assert!(json_type("Application/JSON; charset=UTF-8"));
        assert!(!json_type("text/html"));
    }

    #[test]
    fn only_subscribed_articles_and_selected_fields_cross_the_bridge() {
        let batch = fixture();
        assert_eq!(batch.entries.len(), 1);
        assert_eq!(batch.entries[0].1.html, "<p>Hello</p>");
        assert_eq!(batch.feeds[0].name, "Journal");
        assert!(
            !serde_json::to_string(&batch)
                .unwrap()
                .contains("discard-me")
        );
        let mut c = Collector::default();
        assert!(
            c.receive(1, Endpoint::Profile, &vec![0; MAX_BYTES + 1])
                .is_err()
        );
        assert!(c.receive(1, Endpoint::Collections, b"{}").is_err());
    }

    #[test]
    fn mismatched_accounts_and_obsolete_pages_never_merge() {
        let mut c = Collector::default();
        c.receive(1, Endpoint::Profile, PROFILE).unwrap();
        assert!(
            c.receive(2, Endpoint::Collections, GROUPS)
                .unwrap()
                .is_none()
        );
        assert!(c.receive(1, Endpoint::Profile, PROFILE).unwrap().is_none());
        assert!(
            c.receive(2, Endpoint::Profile, br#"{"id":"different"}"#)
                .is_err()
        );
        assert!(c.receive(2, Endpoint::Profile, PROFILE).unwrap().is_none());
        c.receive(3, Endpoint::Profile, PROFILE).unwrap();
        c.receive(3, Endpoint::Collections, GROUPS).unwrap();
        assert!(
            c.receive(
                3,
                Endpoint::Stream("user/other/category/news".into()),
                br#"{"items":[]}"#
            )
            .is_err()
        );
        assert!(
            c.receive(3, Endpoint::Stream(STREAM.into()), ITEMS)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn web_marks_survive_restarts_and_only_matching_acknowledgements_clear_them() {
        let b = fixture();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("web.sqlite");
        let db = Library::open(&file).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        let id = db.list(&Filter::Unread, "").unwrap()[0].id;
        db.mark(&[id], false, true).unwrap();
        db.mark(&[id], true, true).unwrap();
        drop(db);
        let db = Library::open(&file).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert_eq!(db.pending(false, true).unwrap(), ["one"]);
        assert_eq!(db.pending(true, true).unwrap(), ["one"]);
        db.mark(&[id], false, false).unwrap();
        db.ack(false, true, &["one".into()]).unwrap();
        assert_eq!(db.pending(false, false).unwrap(), ["one"]);
        assert!(db.sync_web("other", &b.feeds, &b.entries).is_err());
        db.sync(&b.user, &b.feeds, &b.entries).unwrap();
        assert!(db.article(id).unwrap().star);
        db.ack(false, false, &["one".into()]).unwrap();
        db.ack(true, true, &["one".into()]).unwrap();
        assert!(!db.has_pending().unwrap());
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert!(!db.article(id).unwrap().star);
    }

    #[test]
    fn private_marks_need_explicit_import_or_a_new_action() {
        let b = fixture();
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        let id = db.list(&Filter::All, "").unwrap()[0].id;
        db.0.execute("INSERT INTO web_marks VALUES (?,1,1)", [id])
            .unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert!(db.article(id).unwrap().read && !db.has_pending().unwrap());
        db.mark(&[id], false, false).unwrap();
        assert_eq!(db.pending(false, false).unwrap(), ["one"]);
        assert!(db.pending(true, true).unwrap().is_empty());
        assert!(db.legacy_marks().unwrap());
        db.import_marks().unwrap();
        assert!(!db.legacy_marks().unwrap());
        assert_eq!(db.pending(true, true).unwrap(), ["one"]);
        assert_eq!(db.pending(false, false).unwrap(), ["one"]);
        db.forget().unwrap();
        assert!(!db.has_pending().unwrap());
    }

    fn writes(app: &nsh_testing::Headless) -> Vec<Write> {
        app.screen()
            .commands()
            .iter()
            .filter_map(|(_, cmd)| match cmd {
                nsh_core::Command::Native { name, args } if name.as_ref() == "write" => {
                    Some(serde_json::from_value(args.clone()).unwrap())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn login_minimize_read_reopen_and_disconnect() {
        let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
        app.set_viewport(size(px(1260.), px(820.))).unwrap();
        app.wait_for("登录 Feedly").unwrap();
        app.press("登录 Feedly").unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        app.native_event("id:feedly-web", "generation", json!(2))
            .unwrap();
        let node = app.screen().id("id:feedly-web").unwrap();
        let mut b = fixture();
        b.generation = 1;
        app.native_event("id:feedly-web", "batch", json!(b))
            .unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        b.generation = 2;
        app.native_event("id:feedly-web", "batch", json!(b))
            .unwrap();
        app.wait_for("Web story").unwrap();
        assert!(app.screen().layout("id:feedly-web").unwrap().is_none());
        b.entries[0].1.title = "Updated in background".into();
        // The headless selector only sees visible nodes. Dispatch to the original
        // node ID exactly as ComponentContext::emit does on the Windows host.
        let host = app.engine().control();
        let emit = |name: &str, data: Value| {
            host.dispatch_event(
                node,
                nsh_core::EventKind::NativeEvent,
                nsh_core::EventPayload::Native {
                    name: name.into(),
                    data,
                },
            )
        };
        emit("batch", json!(b));
        app.wait_for("Updated in background").unwrap();
        app.press("Updated in background").unwrap();
        app.wait_for("标为未读").unwrap();
        app.press("☆ 星标").unwrap();
        app.wait_for("★ 已星标").unwrap();
        let jobs = writes(&app);
        assert_eq!(jobs.len(), 1);
        let job = &jobs[0];
        assert_eq!(
            job.change,
            Change::Mark {
                star: false,
                value: true,
                ids: vec!["one".into()]
            }
        );
        assert!(job.script().unwrap().contains("markAsRead"));
        app.wait_until(
            "poll the same WebView job",
            std::time::Duration::from_secs(2),
            |screen| {
                screen.commands().iter().any(|(_, cmd)| {
                    matches!(cmd,nsh_core::Command::Native{name,args}
                if name.as_ref()=="poll" && args==&json!([job.generation,job.ticket]))
                })
            },
        )
        .unwrap();
        emit("written", json!([job.ticket + 1, 1]));
        app.settle();
        assert_eq!(writes(&app).len(), 1);
        emit("written", json!([job.ticket, 1]));
        app.settle();
        let jobs = writes(&app);
        assert_eq!(
            jobs[1].change,
            Change::Mark {
                star: true,
                value: true,
                ids: vec!["one".into()]
            }
        );
        emit("written", json!([jobs[1].ticket, 6]));
        app.wait_for("重试同步").unwrap();
        app.press("role:button[Feedly 选项]").unwrap();
        app.press("打开网页").unwrap();
        app.wait_for("返回阅读器").unwrap();
        assert_eq!(app.screen().id("id:feedly-web").unwrap(), node);
        assert!(
            !app.screen()
                .layout("id:feedly-web")
                .unwrap()
                .unwrap()
                .hidden
        );
        app.press("返回阅读器").unwrap();
        emit("expired", Value::Null);
        app.wait_for("重新登录").unwrap();
        app.press("重新登录").unwrap();
        app.press("重新载入").unwrap();
        app.native_event("id:feedly-web", "generation", json!(3))
            .unwrap();
        app.native_event("id:feedly-web", "need-folders", json!(3))
            .unwrap();
        app.wait_for("正在载入订阅…").unwrap();
        b.generation = 3;
        app.native_event("id:feedly-web", "batch", json!(b))
            .unwrap();
        app.wait_for("Updated in background").unwrap();
        app.press("Updated in background").unwrap();
        app.press("断开").unwrap();
        app.wait_for("登录 Feedly").unwrap();
        app.wait_for("★ 已星标").unwrap();
    }

    #[test]
    fn a_fresh_engine_restores_the_verified_web_profile_in_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("restart.sqlite");
        let start = || {
            nsh_testing::Headless::start(crate::ui::engine(&format!("database:{}", path.display())))
                .unwrap()
        };
        let profile = |app: &nsh_testing::Headless| {
            app.screen()
                .native_component("id:feedly-web")
                .unwrap()
                .unwrap()
                .props
                .get("profile")
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        };
        let mut app = start();
        app.wait_for("登录 Feedly").unwrap();
        app.press("登录 Feedly").unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        let name = profile(&app);
        assert!(valid_profile(&name));
        assert_eq!(Library::open(&path).unwrap().web_profile().unwrap(), None);
        app.native_event("id:feedly-web", "generation", json!(2))
            .unwrap();
        app.native_event("id:feedly-web", "batch", json!(fixture()))
            .unwrap();
        app.wait_for("Web story").unwrap();
        app.press("Web story").unwrap();
        app.wait_for("标为未读").unwrap();
        assert_eq!(writes(&app).len(), 1);
        drop(app);
        assert_eq!(
            Library::open(&path)
                .unwrap()
                .web_profile()
                .unwrap()
                .as_ref(),
            Some(&name)
        );
        let mut app = start();
        app.wait_for("Web story").unwrap();
        assert!(!app.screen().matches("Feedly 网页阅读 · 实验功能").unwrap());
        let hidden = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some("feedly-web"))
            .expect("background reader");
        assert!(hidden.hidden);
        let host = app.engine().control();
        let emit = |name: &str, data: Value| {
            host.dispatch_event(
                hidden.id,
                nsh_core::EventKind::NativeEvent,
                nsh_core::EventPayload::Native {
                    name: name.into(),
                    data,
                },
            )
        };
        assert!(writes(&app).is_empty());
        emit("generation", json!(2));
        emit("batch", json!(fixture()));
        app.settle();
        let jobs = writes(&app);
        assert_eq!(jobs.len(), 1);
        assert!(Library::open(&path).unwrap().has_pending().unwrap());
        emit("written", json!([jobs[0].ticket, 1]));
        app.settle();
        assert!(!Library::open(&path).unwrap().has_pending().unwrap());
        app.wait_for("Web story").unwrap();
        app.press("role:button[Feedly 选项]").unwrap();
        app.press("打开网页").unwrap();
        app.wait_for("返回阅读器").unwrap();
        assert_eq!(profile(&app), name);
        app.press("断开连接").unwrap();
        app.wait_for("登录 Feedly").unwrap();
        drop(app);
        let mut app = start();
        app.wait_for("登录 Feedly").unwrap();
        app.wait_for("Web story").unwrap();
        app.press("登录 Feedly").unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        assert_ne!(profile(&app), name);
    }

    #[test]
    fn web_subscription_changes_wait_for_confirmation() {
        let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
        app.wait_for("登录 Feedly").unwrap();
        app.press("登录 Feedly").unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        let node = app.screen().id("id:feedly-web").unwrap();
        let host = app.engine().control();
        let emit = |name: &str, data: Value| {
            host.dispatch_event(
                node,
                nsh_core::EventKind::NativeEvent,
                nsh_core::EventPayload::Native {
                    name: name.into(),
                    data,
                },
            )
        };
        emit("generation", json!(2));
        emit("batch", json!(fixture()));
        app.wait_for("Web story").unwrap();
        app.press("role:button[Feedly 选项]").unwrap();
        app.press("添加 Feedly 订阅").unwrap();
        app.wait_for("添加 Feedly 订阅").unwrap();
        app.type_text(
            "text:输入 RSS 或 Atom 订阅源网址",
            "https://example.test/new",
        )
        .unwrap();
        app.type_text("text:Feedly 文件夹（必填）", "News").unwrap();
        app.press("role:button[订阅]").unwrap();
        let add = writes(&app).pop().unwrap();
        assert_eq!(
            add.change,
            Change::Subscription {
                add: true,
                key: "feed/https://example.test/new".into(),
                folder: "News".into()
            }
        );
        emit("written", json!([add.ticket, 1]));
        app.settle();
        emit("generation", json!(3));
        let mut batch = fixture();
        batch.generation = 3;
        emit("batch", json!(batch));
        app.settle();
        app.press("role:button[Journal]").unwrap();
        app.on_dialog(|_| nsh_testing::DialogAnswer::Press("移除".into()));
        app.press("从 Feedly 文件夹移除").unwrap();
        app.settle();
        let remove = writes(&app).pop().unwrap();
        assert_eq!(
            remove.change,
            Change::Subscription {
                add: false,
                key: batch.feeds[0].key.clone(),
                folder: "News".into()
            }
        );
        assert!(app.screen().matches("Web story").unwrap());
        emit("written", json!([remove.ticket, 2]));
        app.wait_for("刷新核对").unwrap();
        assert!(app.screen().matches("Web story").unwrap());
        app.press("从 Feedly 文件夹移除").unwrap();
        app.settle();
        let retry = writes(&app).pop().unwrap();
        assert_ne!(retry.ticket, remove.ticket);
        emit("written", json!([retry.ticket, 1]));
        app.wait_for("暂无文章").unwrap();
        assert!(!app.screen().matches("role:button[Journal]").unwrap());
    }

    #[test]
    fn cached_articles_are_not_login_consent() {
        let b = fixture();
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        let name = new_profile().unwrap();
        db.sync_reader(&name, None, &b.user, &b.feeds, &b.entries)
            .unwrap();
        assert!(
            db.sync_reader(
                &new_profile().unwrap(),
                None,
                "another",
                &b.feeds,
                &b.entries
            )
            .is_err()
        );
        assert_eq!(db.web_profile().unwrap().as_ref(), Some(&name));
        db.sync(&b.user, &b.feeds, &b.entries).unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        db.sync_reader(&name, None, &b.user, &b.feeds, &b.entries)
            .unwrap();
        db.forget().unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        assert!(
            db.sync_reader("../SignIn", None, &b.user, &b.feeds, &b.entries)
                .is_err()
        );
    }

    #[test]
    fn source_manager_dispatches_typed_jobs_and_returns_to_the_same_webview() {
        let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
        app.wait_for("登录 Feedly").unwrap();
        app.press("登录 Feedly").unwrap();
        app.wait_for("Feedly 网页阅读 · 实验功能").unwrap();
        let node = app.screen().id("id:feedly-web").unwrap();
        let host = app.engine().control();
        let emit = |name: &str, data: Value| {
            host.dispatch_event(
                node,
                nsh_core::EventKind::NativeEvent,
                nsh_core::EventPayload::Native {
                    name: name.into(),
                    data,
                },
            )
        };
        emit("generation", json!(2));
        emit("batch", json!(fixture()));
        app.wait_for("Web story").unwrap();
        app.press("role:button[Feedly 选项]").unwrap();

        app.press("id:sidebar >> role:button[管理订阅源]").unwrap();
        app.wait_for("我的订阅").unwrap();
        app.press("role:button[重新整理]").unwrap();
        app.wait_for("应用到所选来源").unwrap();
        app.on_dialog(|_| nsh_testing::DialogAnswer::Press("取消".into()));
        app.press("role:button[应用到所选来源]").unwrap();
        app.settle();
        assert!(writes(&app).is_empty());
        app.press("所有文件夹").unwrap();
        app.press("role:option[News]").unwrap();
        app.press("全部来源").unwrap();
        app.press("role:option[无法访问]").unwrap();
        app.wait_for("没有匹配的订阅源").unwrap();
        app.press("role:button[文件夹]").unwrap();
        app.wait_for("新文件夹名称").unwrap();
        app.type_text("text:新文件夹名称", "Science").unwrap();
        app.press("role:button[创建]").unwrap();
        let job = writes(&app).pop().unwrap();
        assert_eq!(
            job.change,
            Change::Manage {
                action: Operation::Create {
                    label: "Science".into()
                }
            }
        );
        emit("written", json!([job.ticket, 1]));
        app.settle();
        app.on_dialog(|_| nsh_testing::DialogAnswer::Press("取消".into()));
        app.press("role:button[删除文件夹]").unwrap();
        app.settle();
        assert_eq!(writes(&app).len(), 1);
        app.press("role:button[发现]").unwrap();
        app.type_text("text:输入网站地址或关键词", "Design")
            .unwrap();
        app.press("role:button[搜索]").unwrap();
        let search = writes(&app).pop().unwrap();
        assert_eq!(
            search.change,
            Change::Manage {
                action: Operation::Search {
                    query: "Design".into()
                }
            }
        );
        let hit = json!({"title":"A new journal","website":"https://example.test/","key":"feed/https://example.test/found"});
        emit("results", json!([job.ticket, [hit]]));
        app.settle();
        assert!(!app.screen().matches("A new journal").unwrap());
        emit("results", json!([search.ticket, [hit]]));
        app.wait_for("A new journal").unwrap();
        app.press("role:button[添加到News]").unwrap();
        let follow = writes(&app).pop().unwrap();
        assert_eq!(
            follow.change,
            Change::Manage {
                action: Operation::Assign {
                    keys: vec![hit["key"].as_str().unwrap().to_string()],
                    from: None,
                    to: vec!["user/demo/category/news".into()]
                }
            }
        );
        emit("written", json!([follow.ticket, 1]));
        app.settle();
        app.press("role:button[更多]").unwrap();
        app.press("role:button[邮件简报]").unwrap();
        app.wait_for("返回阅读器").unwrap();
        assert_eq!(app.screen().id("id:feedly-web").unwrap(), node);
        assert!(app.screen().commands().iter().any(|(_,c)|matches!(c,nsh_core::Command::Native{name,args} if name.as_ref()=="sourcePage" && args=="newsletters")));
    }

    #[test]
    fn catalog_handles_multiple_folders_favorites_and_remote_removal() {
        let mut c = Collector::default();
        let id = "user/demo/category/news";
        let second = "user/demo/category/two";
        let key = "feed/https://example.test/rss";
        let mut groups: Vec<Value> = serde_json::from_slice(GROUPS).unwrap();
        groups[0]["feeds"][0]["velocity"] = json!(5);
        groups[0]["feeds"][0]["numReadEntriesPastMonth"] = json!(15);
        groups.push(json!({"id":second,"label":"Also","feeds":groups[0]["feeds"]}));
        groups.push(json!({"id":"user/demo/category/empty","label":"Empty","feeds":[]}));
        c.receive(2, Endpoint::Profile, PROFILE).unwrap();
        let prefs = json!({"emptyCategories":"show","favoritesOrderingId":[key,"user/demo/tag/board",id],"categoriesOrderingId":format!(r#"["{second}","{id}"]"#),"secret":"discard-me"});
        c.receive(
            2,
            Endpoint::Preferences,
            &serde_json::to_vec(&prefs).unwrap(),
        )
        .unwrap();
        c.receive(2, Endpoint::Stream(STREAM.into()), ITEMS)
            .unwrap();
        let b = c
            .receive(
                2,
                Endpoint::Collections,
                &serde_json::to_vec(&groups).unwrap(),
            )
            .unwrap()
            .unwrap();
        let name = new_profile().unwrap();
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.toggle_folder(true, "News").unwrap();
        db.sync_reader(&name, b.catalog.as_ref(), &b.user, &b.feeds, &b.entries)
            .unwrap();
        let catalog = db.catalog().unwrap();
        assert_eq!(catalog.groups.len(), 3);
        assert!(catalog.show_empty);
        assert_eq!(catalog.groups[0].id, second);
        assert!(catalog.groups[1].collapsed);
        assert!(catalog.groups[2].keys.is_empty());
        assert_eq!(catalog.details[key].reads, Some(15));
        assert_eq!(catalog.favorites, [key, id]);
        assert!(
            !serde_json::to_string(&catalog)
                .unwrap()
                .contains("discard-me")
        );
        db.collapse_groups(true).unwrap();
        assert!(db.catalog().unwrap().groups.iter().all(|g| g.collapsed));
        db.collapse_groups(false).unwrap();
        assert!(db.catalog().unwrap().groups.iter().all(|g| !g.collapsed));
        assert_eq!(db.feeds().unwrap().len(), 1);
        for f in [
            Filter::All,
            Filter::Collection(id.into()),
            Filter::Collection(second.into()),
        ] {
            assert_eq!(db.list(&f, "").unwrap().len(), 1);
        }
        db.sync_reader(&name, Some(&Catalog::default()), &b.user, &[], &[])
            .unwrap();
        assert!(db.feeds().unwrap().is_empty());
        assert!(db.list(&Filter::All, "").unwrap().is_empty());
        db.sync_reader(&name, Some(&catalog), &b.user, &b.feeds, &[])
            .unwrap();
        assert_eq!(db.list(&Filter::All, "").unwrap()[0].title, "Web story");
    }

    #[test]
    fn confirmed_stream_cutoff_preserves_newer_stories_and_pending_edits() {
        let mut b = fixture();
        b.entries[0].1.date = 15;
        let mut newer = b.entries[0].clone();
        newer.1.guid = "recent".into();
        newer.1.date = 20;
        b.entries.push(newer);
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.sync_reader(
            &new_profile().unwrap(),
            b.catalog.as_ref(),
            &b.user,
            &b.feeds,
            &b.entries,
        )
        .unwrap();
        db.confirm_stream_read("user/demo/category/news", 16000)
            .unwrap();
        let list = db.list(&Filter::All, "").unwrap();
        assert!(!list[0].read && list[1].read);
        db.mark(&[list[1].id], false, false).unwrap();
        db.confirm_stream_read(&b.feeds[0].key, 22000).unwrap();
        let list = db.list(&Filter::All, "").unwrap();
        assert!(list[0].read && !list[1].read);
        assert_eq!(db.pending(false, false).unwrap(), ["one"]);
    }

    #[test]
    fn source_routes_stay_inside_feedly_and_reject_invalid_operations() {
        use super::super::sources::page;
        for route in [
            "home",
            "https://other.test",
            "source:javascript:bad",
            "folder:../bad",
            "organize:",
        ] {
            assert!(page(route).is_none());
        }
        for route in [
            "rss",
            "opml",
            "filters",
            "newsletters",
            "social",
            "alerts",
            "team",
            "reddit",
            "ai",
            "discover",
            "organize",
            "similar:feed/https://a?q=1#id",
            "source:feed/https://a?q=1#id",
            "folder:user/demo/category/test",
        ] {
            let path = page(route).unwrap();
            assert!(reader(&path), "{path}");
            assert!(!path.contains('#'));
        }
        assert!(page("organize:feed/https://example.test").is_none());
        assert_eq!(
            page("organize:user/demo/category/news").unwrap(),
            "https://feedly.com/i/organize/me?feed=user%2Fdemo%2Fcategory%2Fnews"
        );
        let invalid = Operation::Assign {
            keys: vec!["feed/test".into()],
            from: Some("user/x/category/news".into()),
            to: vec![],
        };
        assert!(!invalid.valid("demo"));
        assert!(
            !Operation::DeleteFolder {
                id: "user/demo/category/global.all".into()
            }
            .valid("demo")
        );
        assert!(!Operation::Unfollow { keys: vec![] }.valid("demo"));
    }
}

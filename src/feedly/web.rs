//! One-way, opt-in reader. Only the official Feedly page performs networking.
//! Do not expose a generic fetch or JavaScript bridge to either side.
use super::{Article, Feed, parse_article, parse_collections};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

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
    pub entries: Vec<(String, Article)>,
    pub stream_received: bool,
}

#[derive(Default)]
pub struct Collector {
    generation: u64,
    profile: Option<String>,
    folders: Option<(Option<String>, Vec<Feed>)>,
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
    fn web_marks_are_local_even_across_restarts_and_api_reconnects() {
        let b = fixture();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("web.sqlite");
        let db = Library::open(&file).unwrap();
        db.sync(&b.user, &b.feeds, &b.entries).unwrap();
        let id = db.list(&Filter::Unread, "").unwrap()[0].id;
        db.mark(&[id], false, true).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        db.mark(&[id], false, false).unwrap();
        db.mark(&[id], true, true).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        drop(db);
        let db = Library::open(&file).unwrap();
        assert_eq!(db.feeds().unwrap()[0].unread, 1);
        assert_eq!(db.list(&Filter::Starred, "").unwrap().len(), 1);
        assert!(db.article(id).unwrap().star);
        assert!(db.pending(true, true).unwrap().is_empty());
        assert!(db.pending(false, false).unwrap().is_empty());
        assert_eq!(db.pending(false, true).unwrap(), ["one"]);
        assert!(db.sync_web("other", &b.feeds, &b.entries).is_err());
        db.sync(&b.user, &b.feeds, &b.entries).unwrap();
        assert!(!db.article(id).unwrap().star);
        assert!(db.article(id).unwrap().read);
        assert!(db.pending(true, true).unwrap().is_empty());
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert!(db.article(id).unwrap().star);
        db.forget().unwrap();
        assert!(db.feeds().unwrap().is_empty());
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM web_marks", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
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
        app.wait_for("网页阅读 · 标记仅本机").unwrap();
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
        app.wait_for("网页需要登录").unwrap();
        app.press("打开网页").unwrap();
        app.press("重新载入").unwrap();
        app.native_event("id:feedly-web", "generation", json!(3))
            .unwrap();
        app.native_event("id:feedly-web", "need-folders", json!(3))
            .unwrap();
        app.wait_for("已确认账户，正在等网页载入订阅列表。")
            .unwrap();
        b.generation = 3;
        app.native_event("id:feedly-web", "batch", json!(b))
            .unwrap();
        app.wait_for("网页阅读 · 标记仅本机").unwrap();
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
        app.wait_for("网页阅读 · 标记仅本机").unwrap();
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
        app.wait_for("正在恢复登录…").unwrap();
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
        emit("generation", json!(2));
        emit("batch", json!(fixture()));
        app.wait_for("网页阅读 · 标记仅本机").unwrap();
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
    fn cached_articles_are_not_login_consent() {
        let b = fixture();
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.sync_web(&b.user, &b.feeds, &b.entries).unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        let name = new_profile().unwrap();
        db.sync_reader(&name, &b.user, &b.feeds, &b.entries)
            .unwrap();
        assert!(
            db.sync_reader(&new_profile().unwrap(), "another", &b.feeds, &b.entries)
                .is_err()
        );
        assert_eq!(db.web_profile().unwrap().as_ref(), Some(&name));
        db.sync(&b.user, &b.feeds, &b.entries).unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        db.sync_reader(&name, &b.user, &b.feeds, &b.entries)
            .unwrap();
        db.forget().unwrap();
        assert_eq!(db.web_profile().unwrap(), None);
        assert!(
            db.sync_reader("../SignIn", &b.user, &b.feeds, &b.entries)
                .is_err()
        );
    }
}

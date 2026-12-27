// Exercise the native HTTP client against an in-memory transport. No sockets,
// real account data, external DNS, browser or alternate production endpoint.
use super::*;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use ureq::unversioned::{
    resolver::{ResolvedSocketAddrs, Resolver},
    transport::{Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport},
};
use ureq::{Error, config::Config, http::Uri};

#[derive(Debug)]
struct Loopback;
impl Resolver for Loopback {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        assert_eq!(uri.host(), Some("feedly.com"));
        let mut addresses = self.empty();
        addresses.push("127.0.0.1:443".parse().unwrap());
        Ok(addresses)
    }
}
type Requests = Arc<Mutex<Vec<String>>>;
#[derive(Debug)]
struct Server {
    responses: Mutex<VecDeque<String>>,
    requests: Requests,
}
impl Connector for Server {
    type Out = Exchange;
    fn connect(&self, d: &ConnectionDetails, _: Option<()>) -> Result<Option<Exchange>, Error> {
        assert_eq!(d.uri.scheme_str(), Some("https"));
        assert_eq!(d.uri.host(), Some("feedly.com"));
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request");
        Ok(Some(Exchange {
            response,
            requests: self.requests.clone(),
            output: vec![],
            buf: LazyBuffers::new(8192, 8192),
        }))
    }
}
#[derive(Debug)]
struct Exchange {
    response: String,
    requests: Requests,
    output: Vec<u8>,
    buf: LazyBuffers,
}
impl Transport for Exchange {
    fn is_tls(&self) -> bool {
        true
    }
    fn is_open(&mut self) -> bool {
        !self.response.is_empty()
    }
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buf
    }
    fn transmit_output(&mut self, n: usize, _: NextTimeout) -> Result<(), Error> {
        self.output.extend_from_slice(&self.buf.output()[..n]);
        Ok(())
    }
    fn await_input(&mut self, _: NextTimeout) -> Result<bool, Error> {
        if self.response.is_empty() {
            return Ok(false);
        }
        let request = String::from_utf8(std::mem::take(&mut self.output)).unwrap();
        self.requests.lock().unwrap().push(request);
        let n = self.response.len();
        self.buf.input_append_buf()[..n].copy_from_slice(self.response.as_bytes());
        self.buf.input_appended(n);
        self.response.clear();
        Ok(true)
    }
}
fn response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}
fn ok(data: Value) -> String {
    response(
        "200 OK",
        "Content-Type: application/json",
        &data.to_string(),
    )
}
fn client(replies: Vec<String>) -> (Session, Requests) {
    let requests = Requests::default();
    let server = Server {
        responses: Mutex::new(replies.into()),
        requests: requests.clone(),
    };
    let config = Session::fresh().0.config().clone();
    assert!(config.https_only());
    assert_eq!(config.max_redirects(), 0);
    let session = Session(ureq::Agent::with_parts(config, server, Loopback));
    assert!(session.accept("test_login", "synthetic", None));
    (session, requests)
}

#[test]
fn native_session_downloads_pages_without_a_webview() {
    let id = "demo";
    let key = "feed/https://example.test/rss";
    let (api, requests) = client(vec![
        ok(json!({"id":id})),
        ok(
            json!([{"label":"News","feeds":[{"id":key,"title":"Journal"}]},
            {"label":"Other","feeds":[{"id":key}]}]),
        ),
        ok(
            json!({"items":[{"id":"one","title":"Native","origin":{"streamId":key},
            "alternate":[{"href":"https://example.test/post"}],"unread":true,
            "content":{"content":"<p>Body</p><script>unsafe()</script>"},"published":4000,
            "tags":[{"id":"user/demo/tag/global.saved"}]}],"continuation":"a+b&x=1"}),
        ),
        ok(
            json!({"items":[{"id":"two","unread":false,"origin":{"streamId":key}},
            {"id":"three","origin":{"streamId":"feed/other"}}]}),
        ),
        ok(json!({"id":id})),
    ]);
    let account = profile(&api).unwrap();
    let snapshot = download(&api.clone(), &account).unwrap();
    assert_eq!(snapshot.feeds.len(), 1);
    assert_eq!(snapshot.feeds[0].folder, "News");
    assert_eq!(snapshot.entries.len(), 2);
    let first = &snapshot.entries[0].1;
    assert_eq!(first.date, 4);
    assert!(!first.read && first.star);
    assert!(!first.html.contains("unsafe"));
    assert!(snapshot.entries[1].1.read);
    let calls = requests.lock().unwrap();
    assert_eq!(calls.len(), 5);
    assert!(calls[0].starts_with("GET /v3/profile "));
    assert!(calls[2].contains("streamId=user%2Fdemo%2Fcategory%2Fglobal.all"));
    assert!(calls[3].contains("&continuation=a%2Bb%26x%3D1 "));
    for call in calls.iter() {
        assert!(
            call.to_lowercase()
                .contains("\r\ncookie: test_login=synthetic\r\n")
        );
    }
}

#[test]
fn unauthorized_and_redirects_stop_the_session() {
    for reply in [
        response("302 Found", "Location: https://example.test/", ""),
        response("401 Unauthorized", "Content-Type: application/json", "{}"),
        response("403 Forbidden", "Content-Type: application/json", "{}"),
        response("200 OK", "Content-Type: text/html", "<html>Log in</html>"),
        ok(json!({"errorCode":"401"})),
        ok(json!({"errorCode":403})),
        ok(json!({"id":"different"})),
    ] {
        let (api, calls) = client(vec![reply]);
        assert!(verify(&api, "demo").unwrap_err().is::<AuthRequired>());
        assert_eq!(calls.lock().unwrap().len(), 1);
    }
    for status in [429, 500, 503] {
        assert!(!check_status(status).unwrap_err().is::<AuthRequired>())
    }
}

#[test]
fn only_the_exact_origin_and_api_scope_are_accepted() {
    assert!(at_feedly("https://feedly.com/i/login"));
    for url in [
        "http://feedly.com/",
        "https://example.test@feedly.com/",
        "https://feedly.com.example.test/",
        "https://feedly.com:9443/",
        "https://accounts.google.com/",
        "https://cloud.feedly.com/",
    ] {
        assert!(!at_feedly(url));
    }
    assert!(in_api_scope("feedly.com", "/", true));
    assert!(in_api_scope(".feedly.com", "/v3", true));
    assert!(!in_api_scope("feedly.com", "/i/", true));
    assert!(!in_api_scope("feedly.com", "/", false));
    assert!(!in_api_scope("accounts.google.com", "/", true));
    assert!(!in_api_scope(".example.feedly.com", "/", true));
    let (api, _) = client(vec![]);
    assert!(!api.accept("expired", "test", Some(0)));
    assert!(!api.accept("bad\r\n", "test", None));
    assert!(!api.accept("name", "other; Path=/", None));
    let jar = api.0.cookie_jar_lock();
    assert!(jar.get("feedly.com", "/v3/", "test_login").is_some());
    assert!(jar.get("feedly.com", "/", "test_login").is_none());
    assert!(jar.get("example.test", "/v3/", "test_login").is_none());
    assert!(Session::fresh().0.cookie_jar_lock().iter().next().is_none());
    assert!(
        Request::Subscribe {
            folder: "..",
            key: "feed/invalid"
        }
        .url()
        .is_err()
    );
    let url = Request::Subscribe {
        folder: "//example.test/?x=1#frag",
        key: "feed/invalid",
    }
    .url()
    .unwrap();
    assert!(at_feedly(url.as_str()) && url.query().is_none() && url.fragment().is_none());
    assert_eq!(url.path().split('/').count(), 5);
}

#[test]
fn marks_and_subscriptions_are_native_writes() {
    let (api, requests) = client(vec![
        response("204 No Content", "Content-Type: application/json", ""),
        ok(json!({"success":true})),
        ok(json!({"success":true})),
        ok(json!({"success":false})),
    ]);
    let folder = "user/demo/category/news";
    let key = "feed/https://example.test/rss";
    let ids = ["one".into()];
    api.request(Request::Mark {
        action: "markAsRead",
        ids: &ids,
    })
    .unwrap();
    api.request(Request::Subscribe { folder, key }).unwrap();
    api.request(Request::Unsubscribe { folder, key }).unwrap();
    assert!(
        api.request(Request::Mark {
            action: "keepUnread",
            ids: &ids
        })
        .is_err()
    );
    let calls = requests.lock().unwrap();
    let body = |i: usize| {
        serde_json::from_str::<Value>(calls[i].split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    assert!(calls[0].starts_with("POST /v3/markers "));
    assert_eq!(
        body(0),
        json!({"type":"entries","entryIds":["one"],"action":"markAsRead"})
    );
    assert!(calls[1].starts_with("PUT /v3/collections/user%2Fdemo%2Fcategory%2Fnews/feeds "));
    assert_eq!(body(1), json!({"id":key}));
    assert!(
        calls[2]
            .starts_with("DELETE /v3/collections/user%2Fdemo%2Fcategory%2Fnews/feeds/.mdelete ")
    );
    assert_eq!(body(2), json!([{"id":key}]));
}

use nsh_core::{
    element::desktop::window,
    prelude::{IntoElement, component, px, size},
};

#[component]
fn ReaderWithSession() -> impl IntoElement {
    window().id("main").content(||{
        let key="feed/https://example.test/rss";
        let account=ok(json!({"id":"demo"}));
        let (api,_)=client(vec![
            account.clone(),ok(json!([{"label":"News","feeds":[{"id":key,"title":"Journal"}]}])),
            ok(json!({"items":[{"id":"one","title":"Offline copy","origin":{"streamId":key},"unread":true}]})),
            account,response("401 Unauthorized","Content-Type: application/json","{}"),
        ]);
        let db=Library::open(std::path::Path::new(":memory:")).unwrap();
        let state=crate::state::State::new(db);
        state.login.set(true);
        state.connect(api);
        crate::ui::layout(state)
    })
}

#[test]
fn expired_session_returns_to_native_controls_and_keeps_the_article() {
    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_engine::Root::of::<
            ReaderWithSession,
        >()))
        .unwrap();
    app.set_viewport(size(px(1260.), px(820.))).unwrap();
    app.wait_for("已连接 Feedly，已同步最近 1 篇文章").unwrap();
    app.press("Offline copy").unwrap();
    app.press("☆ 星标").unwrap();
    app.press("同步 Feedly").unwrap();
    app.wait_for("登录 Feedly").unwrap();
    app.wait_for("★ 已星标").unwrap();
    app.press("星标").unwrap();
    app.wait_for("Offline copy").unwrap();
}

#[test]
fn browser_markers_and_auxiliary_cookies_never_enter_the_client() {
    let mut check = LoginCheck::default();
    assert!(check.failure().contains("未返回"));
    for name in [
        "intercom-device-id-test",
        "cf_clearance",
        "__cf_bm",
        "g_state",
        "mp_synthetic_mixpanel",
        "_ga",
    ] {
        assert!(!check.consider(name, ".feedly.com", "/", true));
    }
    assert!(check.failure().contains("辅助数据"));
    for secure in [false, true] {
        assert!(!check.consider("feedly.authed", "feedly.com", "/", secure));
    }
    assert!(check.failure().contains("网页登录标记"));
    assert!(!check.candidate);
}

#[test]
fn bad_scope_and_unusable_values_have_different_messages() {
    let mut check = LoginCheck::default();
    assert!(!check.consider("test", "feedly.com", "/", false));
    assert!(!check.consider("test", "feedly.com", "/i", true));
    assert!(!check.consider("test", "example.test", "/", true));
    assert!(check.failure().contains("安全要求"));
    assert!(check.consider("test", "feedly.com", "/v3/", true));
    assert!(check.failure().contains("已过期"));
}

#[test]
fn token_required_reports_the_cause_without_echoing_response_fields() {
    let data = json!({"errorCode":"401","errorMessage":"must provide authorization token","details":"PRIVATE_TEST"});
    for reply in [
        response(
            "401 Unauthorized",
            "Content-Type: application/json",
            &data.to_string(),
        ),
        ok(data),
    ] {
        let (api, requests) = client(vec![reply]);
        let error = profile(&api).unwrap_err();
        assert!(error.is::<AuthRequired>());
        let display = error.to_string();
        assert!(display.contains("授权令牌") && display.contains("401"));
        assert!(!display.contains("PRIVATE_TEST"));
        assert_eq!(requests.lock().unwrap().len(), 1);
    }
    for text in [
        "<html>PRIVATE_TEST</html>",
        r#"{"errorMessage":"PRIVATE_TEST"}"#,
    ] {
        let (api, _) = client(vec![response(
            "401 Unauthorized",
            "Content-Type: application/json",
            text,
        )]);
        let error = profile(&api).unwrap_err().to_string();
        assert!(error.contains("401"));
        assert!(!error.contains("PRIVATE_TEST") && !error.contains("授权令牌"));
    }
}

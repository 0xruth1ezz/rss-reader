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
        assert!(matches!(
            uri.host(),
            Some("api.feedly.com" | "cloud.feedly.com")
        ));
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
        assert!(matches!(
            d.uri.host(),
            Some("api.feedly.com" | "cloud.feedly.com")
        ));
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
fn transport(replies: Vec<String>) -> (ureq::Agent, Requests) {
    let requests = Requests::default();
    let server = Server {
        responses: Mutex::new(replies.into()),
        requests: requests.clone(),
    };
    let config = Session::agent().config().clone();
    assert!(config.https_only());
    assert_eq!(config.max_redirects(), 0);
    (ureq::Agent::with_parts(config, server, Loopback), requests)
}
fn client(replies: Vec<String>) -> (Session, Requests) {
    let (agent, calls) = transport(replies);
    (
        Session::new(
            agent,
            None,
            oauth::Tokens::access_only("synthetic").unwrap(),
        ),
        calls,
    )
}

#[test]
fn api_initial_sync_only_accepts_the_requested_source() {
    let key = "feed/https://example.test/new?x=y&n=2";
    let (api, calls) = client(vec![
        who(),
        ok(json!({"id":key,"items":[
            {"id":"one","title":"New story","unread":true},
            {"id":"other","unread":true,"origin":{"streamId":"feed/other"}}
        ]})),
    ]);
    let entries = initial_articles(&api, "demo", key).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "New story");
    assert!(calls.lock().unwrap()[1].contains("streamId=feed%2Fhttps%3A%2F%2Fexample.test%2Fnew%3Fx%3Dy%26n%3D2&count=100&unreadOnly=false"));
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
        let headers = call.to_ascii_lowercase();
        assert!(headers.contains("\r\nauthorization: bearer synthetic\r\n"));
        assert!(headers.contains("\r\nhost: api.feedly.com\r\n"));
        assert!(!headers.contains("\r\ncookie:"));
    }
}

#[test]
fn unauthorized_and_redirects_stop_the_session() {
    for reply in [
        response("302 Found", "Location: https://example.test/", ""),
        response("401 Unauthorized", "Content-Type: application/json", "{}"),
        response("200 OK", "Content-Type: text/html", "<html>Log in</html>"),
        ok(json!({"errorCode":"401"})),
        ok(json!({"id":"different"})),
    ] {
        let (api, calls) = client(vec![reply]);
        assert!(verify(&api, "demo").unwrap_err().is::<AuthRequired>());
        assert_eq!(calls.lock().unwrap().len(), 1);
    }
    for status in [403, 429, 500, 503] {
        assert!(!check_status(status).unwrap_err().is::<AuthRequired>())
    }
}

#[test]
fn only_the_exact_origin_and_api_scope_are_accepted() {
    assert!(at_api(
        &Url::parse("https://api.feedly.com/v3/profile").unwrap()
    ));
    for url in [
        "http://api.feedly.com/v3/profile",
        "https://api.feedly.com:444/v3/profile",
        "https://other@api.feedly.com/v3/profile",
        "https://cloud.feedly.com/v3/profile",
        "https://api.feedly.com.other.test/v3/profile",
        "https://api.feedly.com/other",
    ] {
        assert!(!at_api(&Url::parse(url).unwrap()));
    }
    for bad in [
        "",
        "Bearer not-a-token",
        "header\r\nvalue",
        "x;cookie",
        "https://example.test",
    ] {
        assert!(Session::manual(bad).is_err());
    }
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
    assert!(at_api(&url) && url.query().is_none() && url.fragment().is_none());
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

use nsh_core::prelude::{px, size};

pub(crate) fn setup(name: &str, state: crate::state::State) {
    match name {
        "session" => session_fixture(state),
        "oauth" => oauth_fixture(state),
        _ => panic!("unknown fixture"),
    }
}

fn session_fixture(state: crate::state::State) {
    let key = "feed/https://example.test/rss";
    let account = ok(json!({"id":"demo"}));
    let (api, _) = client(vec![
        account.clone(),
        ok(json!([{"label":"News","feeds":[{"id":key,"title":"Journal"}]}])),
        ok(
            json!({"items":[{"id":"one","title":"Offline copy","origin":{"streamId":key},"unread":true}]}),
        ),
        account,
        response("401 Unauthorized", "Content-Type: application/json", "{}"),
    ]);

    state.login.set(true);
    state.connect(api);
}

#[test]
fn expired_session_returns_to_native_controls_and_keeps_the_article() {
    let mut app = nsh_testing::Headless::start(crate::ui::engine("session")).unwrap();
    app.set_viewport(size(px(1260.), px(820.))).unwrap();
    app.wait_for("Offline copy").unwrap();
    app.press("Offline copy").unwrap();
    app.press("☆ 星标").unwrap();
    app.wait_for("登录 Feedly").unwrap();
    app.wait_for("★ 已星标").unwrap();
    app.press("星标").unwrap();
    app.wait_for("Offline copy").unwrap();
}

use oauth::{Flow, Registration, Tokens};
use std::time::Instant;

const CALLBACK: &str = "https://reader.example.test/oauth/feedly";
fn registration() -> Registration {
    Registration::new(
        "reader-test".into(),
        CALLBACK.into(),
        Some("synthetic-app-secret".into()),
    )
    .unwrap()
}
fn flow_and_state() -> (Flow, String) {
    let flow = Flow::start(registration()).unwrap();
    let state = flow
        .url()
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    (flow, state)
}
fn payload(call: &str) -> Value {
    serde_json::from_str(call.split_once("\r\n\r\n").unwrap().1).unwrap()
}
fn who() -> String {
    ok(json!({"id":"demo"}))
}
fn denied() -> String {
    response("401 Unauthorized", "Content-Type: application/json", "{}")
}
fn expiring(replies: Vec<String>, due: bool) -> (Session, Requests) {
    let (http, calls) = transport(replies);
    let mut t = Tokens::access_only("access-initial").unwrap();
    t.refresh = Some(zeroize::Zeroizing::new("refresh-initial".into()));
    t.subject = Some("demo".into());
    if due {
        t.renew_at = Some(Instant::now());
    }
    (Session::new(http, Some(registration()), t), calls)
}
fn assert_exchange(call: &str, kind: &str) {
    let headers = call.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(headers.starts_with("post /v3/auth/token "));
    assert!(headers.contains("\r\nhost: cloud.feedly.com"));
    assert!(!headers.contains("authorization:") && !headers.contains("cookie:"));
    let data = payload(call);
    assert_eq!(data["grant_type"], kind);
    assert_eq!(data["client_id"], "reader-test");
    assert_eq!(data["client_secret"], "synthetic-app-secret");
}
fn assert_bearer(call: &str, expected: &str) {
    let headers = call.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(headers.contains("\r\nhost: api.feedly.com"));
    assert!(
        headers
            .lines()
            .any(|line| line == format!("authorization: bearer {expected}"))
    );
    assert!(!headers.contains("cookie:"));
    assert!(!call.contains("refresh-initial") && !call.contains("synthetic-app-secret"));
}

#[test]
fn authorization_code_exchange_binds_state_pkce_and_account() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let (flow, state) = flow_and_state();
    let auth = flow.url();
    assert_eq!(auth.host_str(), Some("cloud.feedly.com"));
    assert_eq!(auth.path(), "/v3/auth/auth");
    assert!(!auth.as_str().contains("secret"));
    let params = auth
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(params["code_challenge_method"], "S256");
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["redirect_uri"], CALLBACK);
    assert_ne!(state, flow_and_state().1);
    let redirect = Url::parse(&format!("{CALLBACK}?state={state}&code=one%2Buse")).unwrap();
    let grant = flow.finish(&redirect).unwrap();
    let (http, calls) = transport(vec![
        ok(
            json!({"access_token":"new-access","refresh_token":"new-refresh","id":"demo","expires_in":"3600","token_type":"Bearer"}),
        ),
        who(),
    ]);
    let api = grant.redeem(http).unwrap();
    assert!(api.renewable());
    assert_eq!(profile(&api).unwrap(), "demo");
    let calls = calls.lock().unwrap();
    assert_exchange(&calls[0], "authorization_code");
    let body = payload(&calls[0]);
    assert_eq!(body["code"], "one+use");
    assert_eq!(body["redirect_uri"], CALLBACK);
    let verifier = body["code_verifier"].as_str().unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        params["code_challenge"]
    );
    assert_bearer(&calls[1], "new-access");
}

#[test]
fn invalid_redirects_never_produce_a_grant() {
    for url in [
        "http://reader.example.test/callback",
        "https://foo@reader.example.test/callback",
        "javascript:alert(1)",
        "https://reader.example.test/oauth?code=bad",
        "https://reader.example.test/oauth#fragment",
    ] {
        assert!(Registration::new("test".into(), url.into(), None).is_err())
    }
    assert!(
        Registration::new(
            "test".into(),
            "http://127.0.0.1:19090/callback".into(),
            None
        )
        .is_ok()
    );
    for template in [
        "https://reader.example.test.evil.test/oauth/feedly?code=x&state=STATE",
        "https://reader.example.test/oauth/feedly/extra?code=x&state=STATE",
        "https://reader.example.test/oauth/feedly?code=x&state=wrong",
        "https://reader.example.test/oauth/feedly?code=x",
        "https://reader.example.test/oauth/feedly?code=x&state=STATE&state=STATE",
        "https://reader.example.test/oauth/feedly?code=x&code=y&state=STATE",
        "https://reader.example.test/oauth/feedly?code=x&state=STATE#access_token=bad",
        "https://reader.example.test/oauth/feedly?state=STATE&error=access_denied",
        "https://reader.example.test/oauth/feedly?state=STATE&access_token=bad",
    ] {
        let (flow, state) = flow_and_state();
        assert!(
            flow.finish(&Url::parse(&template.replace("STATE", &state)).unwrap())
                .is_err()
        )
    }
}

#[test]
fn refreshes_before_use_and_preserves_then_rotates_refresh_token() {
    let (api, calls) = expiring(
        vec![
            ok(json!({"access_token":"second","expires_in":300})),
            who(),
            denied(),
            ok(json!({"access_token":"third","refresh_token":"rotated","expires_in":200})),
            who(),
            ok(json!({"errorCode":"401"})),
            ok(json!({"access_token":"fourth","expires_in":"100"})),
            who(),
        ],
        true,
    );
    for _ in 0..3 {
        profile(&api).unwrap();
    }
    let calls = calls.lock().unwrap();
    for (index, expected) in [
        (0, "refresh-initial"),
        (3, "refresh-initial"),
        (6, "rotated"),
    ] {
        assert_exchange(&calls[index], "refresh_token");
        assert_eq!(payload(&calls[index])["refresh_token"], expected);
    }
    assert_bearer(&calls[1], "second");
    assert_bearer(&calls[4], "third");
    assert_bearer(&calls[7], "fourth");
}

#[test]
fn only_one_renewal_for_two_racing_jobs() {
    let (api, calls) = expiring(
        vec![
            ok(json!({"access_token":"fresh","refresh_token":"rotated","expires_in":300})),
            who(),
            who(),
        ],
        true,
    );
    let start = Arc::new(std::sync::Barrier::new(2));
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let api = api.clone();
            let start = start.clone();
            std::thread::spawn(move || {
                start.wait();
                profile(&api).unwrap()
            })
        })
        .collect();
    for r in runs {
        assert_eq!(r.join().unwrap(), "demo")
    }
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_exchange(&calls[0], "refresh_token");
    for call in &calls[1..] {
        assert_bearer(call, "fresh")
    }
}

#[test]
fn write_replay_requires_a_verified_account_and_an_explicit_401() {
    let (api, calls) = expiring(
        vec![
            denied(),
            ok(json!({"access_token":"fresh","expires_in":300})),
            who(),
            ok(json!({"success":true})),
        ],
        false,
    );
    api.request(Request::Mark {
        action: "markAsRead",
        ids: &["1".into()],
    })
    .unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    assert_bearer(&calls[0], "access-initial");
    assert_exchange(&calls[1], "refresh_token");
    assert!(calls[2].starts_with("GET /v3/profile "));
    assert_eq!(payload(&calls[0]), payload(&calls[3]));
    assert_bearer(&calls[3], "fresh");
}

#[test]
fn renewal_never_mixes_accounts_or_loops_on_invalid_grant() {
    for replies in [
        vec![denied(), ok(json!({"access_token":"next","id":"other"}))],
        vec![
            denied(),
            ok(json!({"access_token":"next"})),
            ok(json!({"id":"other"})),
        ],
        vec![denied(), ok(json!({"access_token":"next"})), denied()],
        vec![denied(), denied()],
        vec![
            denied(),
            response(
                "400 Bad Request",
                "Content-Type: application/json",
                r#"{"error":"invalid_grant","info":"sensitive-test"}"#,
            ),
        ],
    ] {
        let n = replies.len();
        let (api, calls) = expiring(replies, false);
        let err = api
            .request(Request::Mark {
                action: "markAsRead",
                ids: &["one".into()],
            })
            .unwrap_err();
        assert!(err.is::<AuthRequired>());
        assert!(!err.to_string().contains("sensitive-test"));
        assert!(profile(&api).is_err());
        assert_eq!(calls.lock().unwrap().len(), n);
    }
}

#[test]
fn retry_is_bounded_and_transient_errors_keep_the_session() {
    let (api, calls) = expiring(
        vec![denied(), ok(json!({"access_token":"fresh"})), denied()],
        false,
    );
    assert!(profile(&api).unwrap_err().is::<AuthRequired>());
    assert_eq!(calls.lock().unwrap().len(), 3);
    for error in [
        "403 Forbidden",
        "429 Too Many Requests",
        "503 Service Unavailable",
    ] {
        let (api, calls) = expiring(
            vec![
                response(error, "Content-Type: application/json", "{}"),
                who(),
            ],
            false,
        );
        let result = api.request(Request::Subscribe {
            folder: "test",
            key: "feed/test",
        });
        assert!(!result.unwrap_err().is::<AuthRequired>());
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(profile(&api).unwrap(), "demo");
    }
    let (api, calls) = expiring(
        vec![
            response(
                "503 Service Unavailable",
                "Content-Type: application/json",
                "{}",
            ),
            ok(json!({"access_token":"recovered"})),
            who(),
        ],
        true,
    );
    assert!(!profile(&api).unwrap_err().is::<AuthRequired>());
    assert_eq!(profile(&api).unwrap(), "demo");
    assert_eq!(calls.lock().unwrap().len(), 3);
}

#[test]
fn access_only_does_not_attempt_to_renew() {
    let (flow, state) = flow_and_state();
    let url = Url::parse(&format!("{CALLBACK}?code=example&state={state}")).unwrap();
    let (http, calls) = transport(vec![
        ok(json!({"access_token":"access-only","expires_in":1800})),
        denied(),
    ]);
    let api = flow.finish(&url).unwrap().redeem(http).unwrap();
    assert!(!api.renewable());
    assert!(profile(&api).unwrap_err().is::<AuthRequired>());
    assert_eq!(calls.lock().unwrap().len(), 2);

    let (http, calls) = transport(vec![]);
    let mut tokens = Tokens::access_only("expired").unwrap();
    tokens.expires = Some(Instant::now());
    let api = Session::new(http, None, tokens);
    assert!(profile(&api).unwrap_err().is::<AuthRequired>());
    assert!(calls.lock().unwrap().is_empty());
}

fn oauth_fixture(reader: crate::state::State) {
    let key = "feed/https://example.test/sample.xml";
    let folders = ok(json!([{"label":"Group","feeds":[{"id":key,"title":"Sample"}]}]));
    let stories = ok(
        json!({"items":[{"id":"one","title":"Native story","origin":{"streamId":key},"unread":true}]}),
    );
    let (http, _) = transport(vec![
        ok(
            json!({"access_token":"original","refresh_token":"first-refresh","expires_in":3600,"id":"demo"}),
        ),
        who(),
        folders.clone(),
        stories.clone(),
        who(),
        // Opening an article starts the upload. Renew, then verify before writing.
        denied(),
        ok(json!({"access_token":"replacement","expires_in":3600})),
        who(),
        ok(json!({"success":true})),
    ]);
    let (flow, state) = flow_and_state();
    let callback = Url::parse(&format!("{CALLBACK}?state={state}&code=synthetic")).unwrap();
    let grant = flow.finish(&callback).unwrap();

    reader.login.set(true);
    reader.authorize(async move { nsh_core::prelude::blocking(move || grant.redeem(http)).await? });
}

#[test]
fn oauth_sync_recovers_from_expiry_in_the_reader() {
    let mut app = nsh_testing::Headless::start(crate::ui::engine("oauth")).unwrap();
    app.set_viewport(size(px(1260.), px(820.))).unwrap();
    app.wait_for("Native story").unwrap();
    app.press("Native story").unwrap();
    app.wait_for("标为未读").unwrap();
    app.press("role:button[Feedly 选项]").unwrap();
    app.wait_for("同步 Feedly").unwrap();
    app.wait_for("标为未读").unwrap();
    app.press("断开").unwrap();
    app.wait_for("登录 Feedly").unwrap();
    app.wait_for("Native story").unwrap();
}

#[test]
fn invalid_token_responses_are_sanitized() {
    for reply in [
        ok(json!({"error":"invalid_grant","error_description":"private-test"})),
        ok(json!({"access_token":"private-test","expires_in":0})),
        ok(json!({"access_token":"private-test","expires_in":-1})),
        ok(json!({"access_token":"private-test","token_type":"not-bearer"})),
        ok(json!({"refresh_token":"private-test"})),
        response(
            "302 Found",
            "Location: https://example.test/",
            "private-test",
        ),
        response("200 OK", "Content-Type: text/html", "private-test"),
    ] {
        let (flow, state) = flow_and_state();
        let url = Url::parse(&format!("{CALLBACK}?code=x&state={state}")).unwrap();
        let (http, requests) = transport(vec![reply]);
        let error = flow.finish(&url).unwrap().redeem(http).err().unwrap();
        assert!(!format!("{error:#}").contains("private-test"));
        assert_eq!(requests.lock().unwrap().len(), 1);
    }
}

#[test]
fn saved_articles_use_the_personal_read_later_tag() {
    let (api, requests) = client(vec![
        ok(json!({"success":true})),
        response("204 No Content", "", ""),
    ]);
    for save in [true, false] {
        api.request(Request::Saved {
            user: "demo",
            ids: &["one/two+three".into()],
            save,
        })
        .unwrap();
    }
    let calls = requests.lock().unwrap();
    assert!(calls[0].starts_with("PUT /v3/tags/user%2Fdemo%2Ftag%2Fglobal.saved "));
    assert!(calls[0].ends_with(r#"{"entryIds":["one/two+three"]}"#));
    assert!(
        calls[1].starts_with("DELETE /v3/tags/user%2Fdemo%2Ftag%2Fglobal.saved/one%2Ftwo+three ")
    );
}

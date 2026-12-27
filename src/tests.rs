use crate::{db::*, local};
use nsh_core::prelude::{px, size};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::Path,
};
const RSS: &str = r#"<rss version="2.0"><channel><title>Example Journal</title><link>https://example.test/</link><description>News</description>
<item><title>Reading test</title><guid isPermaLink="false">entry-01</guid><link>https://example.test/a</link><description><![CDATA[<p>Alpha <b>Beta</b></p><script>alert(1)</script>]]></description></item></channel></rss>"#;
fn memory() -> Library {
    Library::open(Path::new(":memory:")).unwrap()
}

#[test]
fn feed_formats_and_safe_text() {
    let key = "https://example.test/feed";
    let (name, items) = local::parse(key, RSS.as_bytes()).unwrap();
    assert_eq!(name, "Example Journal");
    assert_eq!(items.len(), 1);
    assert!(items[0].body.contains("Alpha Beta"));
    assert!(!items[0].body.contains("alert"));
    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>A</title><id>https://example.test</id><entry><title>T</title><id>uuid:abc</id><link href="/path"/><content type="text">Test</content></entry></feed>"#;
    let json = r#"{"version":"https://jsonfeed.org/version/1","title":"Example","items":[{"id":"1","title":"T","content_text":"JSON body"}]}"#;
    assert_eq!(
        local::parse(key, atom.as_bytes()).unwrap().1[0].url,
        "https://example.test/path"
    );
    assert_eq!(
        local::parse(key, json.as_bytes()).unwrap().1[0].body,
        "JSON body"
    );
    for bad in [
        "file:///test",
        "javascript:alert()",
        "https://pwd@example.org",
        "data:application/json,abc",
    ] {
        assert!(local::web_url(bad).is_err())
    }
}

#[test]
fn persist_and_dedupe() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("db.sqlite");
    let db = Library::open(&path).unwrap();
    let f = Feed {
        key: "https://example.test/rss".into(),
        name: "Journal".into(),
        ..Default::default()
    };
    assert!(db.add(&f).unwrap());
    assert!(!db.add(&f).unwrap());
    let a = local::parse(&f.key, RSS.as_bytes()).unwrap().1;
    db.update(&f, &a).unwrap();
    let id = db.list(&Filter::Unread, "beta").unwrap()[0].id;
    db.mark(&[id], false, true).unwrap();
    db.mark(&[id], true, true).unwrap();
    db.update(&f, &a).unwrap();
    drop(db);
    let db = Library::open(&path).unwrap();
    assert_eq!(db.list(&Filter::All, "").unwrap().len(), 1);
    assert_eq!(db.list(&Filter::Starred, "").unwrap()[0].id, id);
    assert!(db.list(&Filter::Unread, "").unwrap().is_empty());
    assert!(db.pending(false, true).unwrap().is_empty());
    db.delete(&f.key).unwrap();
    assert!(db.list(&Filter::All, "").unwrap().is_empty());
}

#[test]
fn feedly_queue_is_account_bound() {
    let db = memory();
    let feeds = [Feed {
        key: "feed/https://example.test".into(),
        remote: true,
        ..Default::default()
    }];
    let items = [(
        feeds[0].key.clone(),
        Article {
            guid: "123".into(),
            ..Default::default()
        },
    )];
    db.sync("one", &feeds, &items).unwrap();
    let id = db.list(&Filter::Account(true), "").unwrap()[0].id;
    db.mark(&[id], true, true).unwrap();
    assert!(db.sync("two", &feeds, &items).is_err());
    db.sync("one", &feeds, &items).unwrap();
    assert!(db.article(id).unwrap().star);
    let dirty = db.pending(true, true).unwrap();
    assert_eq!(dirty, ["123"]);
    assert!(!db.remove_remote(&feeds[0].key, "").unwrap());
    assert_eq!(db.account().unwrap(), "one");
    db.mark(&[id], true, false).unwrap();
    db.ack(true, true, &dirty).unwrap();
    assert_eq!(db.pending(true, false).unwrap(), ["123"]);
    db.ack(true, false, &dirty).unwrap();
    assert!(db.pending(true, false).unwrap().is_empty());
    assert!(!db.remove_remote(&feeds[0].key, "different").unwrap());
    assert!(db.remove_remote(&feeds[0].key, "").unwrap());
    assert!(db.article(id).is_err());
    db.forget().unwrap();
    assert!(db.feeds().unwrap().is_empty());
    db.check_account("two").unwrap();
}

#[test]
fn opml_roundtrip() {
    let feeds = [
        Feed {
            key: "https://example.test/?x=3&y=1".into(),
            name: "鱼 & Chips".into(),
            folder: "a<b".into(),
            ..Default::default()
        },
        Feed {
            remote: true,
            key: "feed/private".into(),
            ..Default::default()
        },
    ];
    let result = local::opml(&local::export(&feeds)).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].folder, "a<b");
    assert_eq!(result[0].name, feeds[0].name);
    assert_eq!(result[0].key, feeds[0].key);
}

fn server(responses: Vec<(&'static str, &'static str)>) -> String {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", tcp.local_addr().unwrap());
    std::thread::spawn(move || {
        for (headers, body) in responses {
            let (mut s, _) = tcp.accept().unwrap();
            let mut buf = [0; 4096];
            let n = s.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            if headers.contains("304") {
                assert!(request.contains("if-none-match: \"abc\""))
            }
            write!(
                s,
                "HTTP/1.1 {headers}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    url
}
#[test]
fn discovers_then_revalidates() {
    let key = server(vec![
        (
            "200 OK",
            r#"<html><head><link rel="alternate" type="application/rss+xml" href="/feed"/></head></html>"#,
        ),
        ("200 OK\r\nETag: \"abc\"", RSS),
        ("304 Not Modified", ""),
    ]);
    let (feed, items) = local::fetch(
        Feed {
            key,
            ..Default::default()
        },
        true,
    )
    .unwrap();
    assert_eq!(items.len(), 1);
    assert!(feed.key.ends_with("/feed"));
    assert!(local::fetch(feed, false).unwrap().1.is_empty());
}

#[test]
fn desktop_reading_flow() {
    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_engine::Root::of::<
            crate::ui::App,
        >()))
        .unwrap();
    app.set_viewport(size(px(1260.), px(820.))).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.press("role:button[添加订阅]").unwrap();
    app.type_text("text:输入网站或订阅源网址", &server(vec![("200 OK", RSS)]))
        .unwrap();
    app.press("role:button[订阅]").unwrap();
    app.wait_for("Reading test").unwrap();
    app.press("Reading test").unwrap();
    app.wait_for("标为未读").unwrap();
    app.press("☆ 星标").unwrap();
    app.wait_for("★ 已星标").unwrap();
    app.press("标为未读").unwrap();
    app.wait_for("标为已读").unwrap();
    app.press("登录 Feedly").unwrap();
    if crate::feedly::registration_available() {
        app.press("使用访问令牌").unwrap();
    }
    app.wait_for("连接并同步").unwrap();
    app.press("连接并同步").unwrap();
    app.wait_for("请只输入 Feedly 签发的访问令牌，不要包含请求头或 Cookie")
        .unwrap();
    app.wait_for("导入 OPML 到本地").unwrap();
    app.press("取消").unwrap();
    app.wait_for("Reading test").unwrap();
}

#[test]
fn folder_filters_stay_separate() {
    let db = memory();
    let local = Feed {
        key: "https://example.test/".into(),
        name: "Local".into(),
        ..Default::default()
    };
    db.add(&local).unwrap();
    db.edit(&local.key, "New title", "News").unwrap();
    let item = Article {
        guid: "entry".into(),
        title: "Headline".into(),
        ..Default::default()
    };
    db.update(&local, std::slice::from_ref(&item)).unwrap();
    let remote = Feed {
        key: "feed/https://example.test/".into(),
        name: "Remote".into(),
        folder: "News".into(),
        remote: true,
        ..Default::default()
    };
    db.sync(
        "me",
        std::slice::from_ref(&remote),
        &[(remote.key.clone(), item)],
    )
    .unwrap();
    assert_eq!(
        db.list(&Filter::Folder(true, "News".into()), "").unwrap()[0].source,
        "Remote"
    );
    assert_eq!(
        db.list(&Filter::Folder(false, "News".into()), "").unwrap()[0].source,
        "New title"
    );
    assert!(db.edit(&remote.key, "Wrong", "").is_err());
    db.forget().unwrap();
    assert_eq!(db.list(&Filter::All, "").unwrap().len(), 1);
}

#[test]
fn native_document_only_keeps_safe_content() {
    let html = local::document(
        r#"<h2>Heading</h2><a href="/post?a=1&amp;b=2">story</a><img src="https://img.example.test" alt="image"><script>bad()</script><a href="file:///passwd">no</a>"#,
        "https://example.test/a",
    );
    assert_eq!(
        html,
        r#"<h2>Heading</h2><a href="https://example.test/post?a=1&amp;b=2">story</a>imageno"#
    );
}

#[test]
fn desktop_manage_subscription() {
    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_engine::Root::of::<
            crate::ui::App,
        >()))
        .unwrap();
    app.set_viewport(size(px(980.), px(580.))).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.press("role:button[添加订阅]").unwrap();
    app.type_text("text:输入网站或订阅源网址", &server(vec![("200 OK", RSS)]))
        .unwrap();
    app.press("role:button[订阅]").unwrap();
    app.wait_for("Reading test").unwrap();
    app.press("编辑").unwrap();
    app.wait_for("编辑本地订阅").unwrap();
    app.type_text("text:文件夹（可选）", "Weekly").unwrap();
    app.press("保存").unwrap();
    app.wait_for("Weekly").unwrap();
    app.type_text("text:搜索标题、来源和正文", "absent")
        .unwrap();
    app.wait_for("暂无文章").unwrap();
    app.clear("text:absent").unwrap();
    app.wait_for("Reading test").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("取消".into()));
    app.press("取消订阅").unwrap();
    app.wait_for("Reading test").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("移除".into()));
    app.press("取消订阅").unwrap();
    app.wait_for("开始阅读").unwrap();
}

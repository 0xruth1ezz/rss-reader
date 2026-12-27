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
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.set_viewport(size(px(1260.), px(820.))).unwrap();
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
    app.press("API 登录").unwrap();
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
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.set_viewport(size(px(980.), px(580.))).unwrap();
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

#[test]
fn pane_widths_survive_reopening_and_reject_invalid_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.sqlite");
    let db = Library::open(&path).unwrap();
    assert_eq!(db.widths(), [228, 338]);
    db.save_widths(288, 420).unwrap();
    assert!(db.save_widths(160, 420).is_err());
    assert!(db.save_widths(300, 761).is_err());
    drop(db);
    assert_eq!(Library::open(&path).unwrap().widths(), [288, 420]);
}

#[test]
fn readers_can_resize_each_pane_and_restore_the_defaults() {
    use nsh_core::prelude::point;
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.set_viewport(size(px(1440.), px(800.))).unwrap();
    let widths = |app: &nsh_testing::Headless| {
        ["id:sidebar", "id:stories", "id:reading"].map(|id| {
            app.screen()
                .layout(id)
                .unwrap()
                .unwrap()
                .bounds
                .size
                .width
                .0
                .round() as i32
        })
    };
    let initial = widths(&app);
    assert_eq!(initial, [228, 338, 872]);
    app.drag(
        "role:adjustable[调整栏宽] >> nth=0",
        point(px(36.), px(0.)),
        Default::default(),
    )
    .unwrap();
    let left = widths(&app);
    assert!(left[0] > initial[0] && left[1] < initial[1], "{left:?}");
    app.drag(
        "role:adjustable[调整栏宽] >> nth=1",
        point(px(140.), px(0.)),
        Default::default(),
    )
    .unwrap();
    let right = widths(&app);
    assert!(right[1] > left[1] && right[2] < left[2], "{right:?}");
    app.set_viewport(size(px(980.), px(580.))).unwrap();
    let small = widths(&app);
    assert!(
        small[0] >= 190 && small[1] >= 264 && small[2] >= 356,
        "{small:?}"
    );
    assert!(small.iter().sum::<i32>() <= 980);
    app.set_viewport(size(px(1440.), px(800.))).unwrap();
    app.press("恢复栏宽").unwrap();
    assert_eq!(widths(&app), initial);
}

#[test]
fn precise_pane_widths_from_the_keyboard() {
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.set_viewport(size(px(1280.), px(800.))).unwrap();
    for (label, id, w) in [
        ("订阅栏", "sidebar", 248),
        ("文章列表", "stories", 362),
        ("正文", "reading", 580),
    ] {
        app.press_key("ctrl+shift+l").unwrap();
        app.wait_for("应用栏宽").unwrap();
        app.press(&format!("role:button[{label}]")).unwrap();
        let input = "label:宽度";
        app.clear(input).unwrap();
        app.type_text(input, &w.to_string()).unwrap();
        app.press("应用栏宽").unwrap();
        let width = app
            .screen()
            .layout(&format!("id:{id}"))
            .unwrap()
            .unwrap()
            .bounds
            .size
            .width;
        assert_eq!(width, px(w as f32));
    }
}

#[test]
fn desktop_focus_and_width_validation() {
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    app.set_viewport(size(px(980.), px(580.))).unwrap();
    app.press_key("tab").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("添加本地订阅").unwrap();
    app.press("取消").unwrap();
    app.press("设置栏宽").unwrap();
    app.wait_for("应用栏宽").unwrap();
    app.clear("label:宽度").unwrap();
    app.type_text("label:宽度", "800").unwrap();
    assert!(!app.screen().enabled("role:button[应用栏宽]").unwrap());
    app.press("取消").unwrap();
    let width = app
        .screen()
        .layout("id:sidebar")
        .unwrap()
        .unwrap()
        .bounds
        .size
        .width;
    assert_eq!(width, px(228.));
}

#[test]
fn close_to_tray_restore_and_explicit_quit() {
    use nsh_core::{
        Command, EventKind, EventPayload, PayloadValue, ROOT_ID,
        desktop::{DesktopCommand, MenuItem},
    };
    let mut app = nsh_testing::Headless::start(crate::ui::engine("")).unwrap();
    app.wait_for("开始阅读").unwrap();
    let tray = app
        .screen()
        .commands()
        .iter()
        .find_map(|(_, c)| {
            if let Command::Desktop(cmd) = c
                && let DesktopCommand::SetTray(Some(tray)) = &**cmd
            {
                Some(tray.clone())
            } else {
                None
            }
        })
        .expect("tray installed");
    let menu = |label: &str| {
        tray.menu
            .iter()
            .find_map(|item| match item {
                MenuItem::Action(a) if a.label == label && a.enabled => Some(a.id),
                _ => None,
            })
            .unwrap()
    };
    let host = app.engine().control();
    let click = |id: u32| {
        host.dispatch_event(
            ROOT_ID,
            EventKind::Menu,
            EventPayload::Map(vec![("id", PayloadValue::Number(id.into()))]),
        )
    };
    app.press("登录 Feedly").unwrap();
    app.wait_for("登录 Feedly 账户").unwrap();
    let original = app.screen().id("id:feedly-web").unwrap();
    for action in [tray.click, menu("打开 NetNewsWire")] {
        assert_ne!(action, 0);
        app.press_window_close("main").unwrap();
        assert!(!app.quit());
        assert!(!app.window_state("main").unwrap().unwrap().visible);
        click(action);
        app.wait_for("登录 Feedly 账户").unwrap();
        assert!(app.window_state("main").unwrap().unwrap().visible);
        assert_eq!(app.screen().id("id:feedly-web").unwrap(), original);
    }
    app.press_window_close("main").unwrap();
    click(menu("退出 NetNewsWire"));
    app.settle();
    assert!(app.quit());
}

#[test]
fn folders_toggle_independently_and_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("folders.sqlite");
    let db = Library::open(&path).unwrap();
    let local = Feed {
        key: "https://example.test/feed".into(),
        name: "Local Journal".into(),
        folder: "News".into(),
        ..Default::default()
    };
    let remote = Feed {
        key: "feed/https://example.test/feed".into(),
        name: "Remote Journal".into(),
        folder: local.folder.clone(),
        remote: true,
        ..Default::default()
    };
    db.add(&local).unwrap();
    db.sync("demo", &[remote], &[]).unwrap();
    db.toggle_folder(false, "News").unwrap();
    drop(db);
    let db = Library::open(&path).unwrap();
    let feeds = db.feeds().unwrap();
    assert!(feeds[0].collapsed && !feeds[1].collapsed);
    db.toggle_folder(true, "News").unwrap();
    db.forget().unwrap();
    assert!(db.feeds().unwrap()[0].collapsed);
    db.toggle_folder(false, "News").unwrap();
    assert!(!db.feeds().unwrap()[0].collapsed);
}

#[test]
fn desktop_scope_and_folder_disclosure_keep_the_current_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scope.sqlite");
    let db = Library::open(&path).unwrap();
    let source = "feed/https://example.test/feed";
    let feed = Feed {
        key: source.into(),
        name: "Journal".into(),
        folder: "Science".into(),
        remote: true,
        ..Default::default()
    };
    let stories = ["Unread one", "Read two", "Unread three"]
        .iter()
        .enumerate()
        .map(|(i, title)| {
            (
                source.to_string(),
                Article {
                    guid: i.to_string(),
                    title: title.to_string(),
                    read: i == 1,
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    db.sync("demo", &[feed], &stories).unwrap();
    let mut app =
        nsh_testing::Headless::start(crate::ui::engine(&format!("database:{}", path.display())))
            .unwrap();
    app.set_viewport(size(px(980.), px(580.))).unwrap();
    let journal = "role:button[Journal]";
    app.wait_for(journal).unwrap();
    app.press(journal).unwrap();
    app.press("role:button[收起Science]").unwrap();
    app.wait_for("role:button[展开Science]").unwrap();
    assert!(!app.screen().matches(journal).unwrap());
    assert!(db.feeds().unwrap()[0].collapsed);
    app.wait_for("Unread one").unwrap();
    app.press("role:button[展开Science]").unwrap();
    app.wait_for(journal).unwrap();
    app.press("role:button[Science]").unwrap();
    app.press("仅未读").unwrap();
    app.wait_for("Unread three").unwrap();
    assert!(!app.screen().matches("Read two").unwrap());
    app.press("role:button[已读]").unwrap();
    app.wait_for("Read two").unwrap();
    assert!(!app.screen().matches("Unread one").unwrap());
    app.press("role:button[全部]").unwrap();
    app.wait_for("Unread one").unwrap();
    app.type_text("text:搜索标题、来源和正文", "one").unwrap();
    app.press("仅未读").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("全部已读".into()));
    app.press("全部已读").unwrap();
    app.wait_for("暂无文章").unwrap();
    assert_eq!(db.pending(false, true).unwrap(), ["0"]);
    app.press("role:button[已读]").unwrap();
    app.wait_for("Unread one").unwrap();
    assert!(!app.screen().matches("Read two").unwrap());
}

#[test]
fn initial_feed_queue_survives_restart_and_drops_removed_sources() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("initial.sqlite");
    let db = Library::open(&path).unwrap();
    let sources = ["a", "b", "c"].map(|s| Feed {
        remote: true,
        key: format!("feed/https://example.test/{s}"),
        ..Default::default()
    });
    db.sync("demo", &sources, &[]).unwrap();
    let a = db.next_stream().unwrap().unwrap();
    assert_eq!(a, sources[0].key);
    // A failed request must not block the next feed, even after restarting.
    drop(db);
    let db = Library::open(&path).unwrap();
    db.sync("demo", &sources[..2], &[]).unwrap();
    let b = db.next_stream().unwrap().unwrap();
    assert_eq!(b, sources[1].key);
    db.save_initial_articles("demo", &b, &[]).unwrap();
    db.sync("demo", &sources[..2], &[]).unwrap();
    assert!(db.next_stream().unwrap().is_none());
    db.0.execute(
        "UPDATE initial_streams SET retry_at=0 WHERE source=?1",
        [&a],
    )
    .unwrap();
    assert_eq!(db.next_stream().unwrap().unwrap(), a);
    db.finish_stream(&a).unwrap();
    db.sync("demo", &sources, &[]).unwrap();
    assert_eq!(db.next_stream().unwrap().unwrap(), sources[2].key);
    db.forget().unwrap();
    assert!(db.next_stream().unwrap().is_none());
}

#[test]
fn opened_unread_stories_stay_until_switching_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("navigation.sqlite");
    let db = Library::open(&path).unwrap();
    let feed = Feed {
        key: "feed/https://example.test".into(),
        name: "Journal".into(),
        remote: true,
        ..Default::default()
    };
    let items = (1..=3)
        .map(|n| {
            (
                feed.key.clone(),
                Article {
                    guid: n.to_string(),
                    title: format!("Story {n}"),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    db.sync("demo", &[feed], &items).unwrap();
    let mut app =
        nsh_testing::Headless::start(crate::ui::engine(&format!("database:{}", path.display())))
            .unwrap();
    app.wait_for("Story 2").unwrap();
    app.press("仅未读").unwrap();
    let second = "id:stories >> role:button[Story 2]";
    let first = "id:stories >> role:button[Story 1]";
    let before = app.screen().layout(second).unwrap().unwrap().bounds;
    app.press("Story 2").unwrap();
    app.wait_for("标为未读").unwrap();
    assert_eq!(app.screen().layout(second).unwrap().unwrap().bounds, before);
    app.press_key("alt+down").unwrap();
    app.settle();
    assert_eq!(db.pending(false, true).unwrap(), ["1", "2"]);
    assert_eq!(db.list(&Filter::Unread, "").unwrap()[0].title, "Story 3");
    assert!(app.screen().matches(second).unwrap());
    assert!(app.screen().matches(first).unwrap());
    app.press("role:button[已读]").unwrap();
    app.press("role:button[仅未读]").unwrap();
    assert!(!app.screen().matches(second).unwrap());
    assert!(!app.screen().matches(first).unwrap());
    app.press("role:button[未读]").unwrap();
    let third = "id:stories >> role:button[Story 3]";
    app.press(third).unwrap();
    app.wait_for("标为未读").unwrap();
    assert!(db.list(&Filter::Unread, "").unwrap().is_empty());
    app.press("☆ 星标").unwrap();
    app.wait_for("★ 已星标").unwrap();
    assert!(app.screen().matches(third).unwrap());
    app.press("role:button[Journal]").unwrap();
    app.wait_for("暂无文章").unwrap();
    app.press("role:button[未读]").unwrap();
    app.wait_for("暂无文章").unwrap();
    assert!(!app.screen().matches(third).unwrap());
}

#[test]
fn sidebar_unread_only_is_independent_persistent_and_hides_empty_groups() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("only.sqlite");
    let db = Library::open(&path).unwrap();
    let mut rows = vec![];
    let mut feeds = vec![];
    for (title, folder, read) in [
        ("First", "One", false),
        ("Second", "One", true),
        ("Third", "Two", true),
    ] {
        let key = format!("feed/https://example.test/{title}");
        feeds.push(Feed {
            key: key.clone(),
            name: title.into(),
            remote: true,
            folder: folder.into(),
            ..Default::default()
        });
        rows.push((
            key,
            Article {
                guid: title.into(),
                title: format!("Story {title}"),
                read,
                ..Default::default()
            },
        ));
    }
    db.sync("demo", &feeds, &rows).unwrap();
    let open = || {
        nsh_testing::Headless::start(crate::ui::engine(&format!("database:{}", path.display())))
            .unwrap()
    };
    let mut app = open();
    app.wait_for("role:button[Second]").unwrap();
    app.press("role:button[仅显示未读订阅源]").unwrap();
    assert!(db.unread_sources());
    drop(app);
    let mut app = open();
    app.wait_for("role:button[First]").unwrap();
    for item in [
        "role:button[Second]",
        "role:button[Third]",
        "role:button[Two]",
    ] {
        assert!(!app.screen().matches(item).unwrap());
    }
    app.wait_for("Story Second").unwrap();
    app.press("Story First").unwrap();
    app.wait_for("标为未读").unwrap();
    assert!(!app.screen().matches("role:button[One]").unwrap());
    app.press("全部订阅源").unwrap();
    app.wait_for("role:button[Second]").unwrap();
    app.wait_for("role:button[Two]").unwrap();
    assert!(!db.unread_sources());
}

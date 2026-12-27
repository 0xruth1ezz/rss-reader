use crate::{
    db::{Filter, Library},
    feedly, local,
    state::State,
};
use nsh_base::{button, input};
use nsh_core::{
    desktop::WindowAttributes,
    element::{Position, desktop::window},
    prelude::*,
};

const BG: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x1d2026);
const PANEL: AdaptiveColor = AdaptiveColor::rgb(0xf2f5f9, 0x171a20);
const EDGE: AdaptiveColor = AdaptiveColor::rgb(0xdde3ea, 0x383d46);
const INK: AdaptiveColor = AdaptiveColor::rgb(0x182336, 0xeceff6);
const DIM: AdaptiveColor = AdaptiveColor::rgb(0x526477, 0xb0bbca);
const BLUE: AdaptiveColor = AdaptiveColor::rgb(0x175cc1, 0x8dbdff);
const SELECT: AdaptiveColor = AdaptiveColor::rgb(0xdceaff, 0x283e60);
const ACCENT: AdaptiveColor = AdaptiveColor::rgb(0x135ec8, 0x245eb9);
const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
const GOLD: AdaptiveColor = AdaptiveColor::rgb(0xad6200, 0xffc353);
const GREEN: AdaptiveColor = AdaptiveColor::rgb(0x177640, 0x74d9a7);

#[component]
pub fn App() -> impl IntoElement {
    let mut attrs = WindowAttributes::default();
    attrs.min_size = Some(Some(size(px(980.), px(580.))));
    window()
        .id("main")
        .title("NetNewsWire · Windows")
        .restore_bounds(true)
        .default_size(size(px(1260.), px(820.)))
        .attributes(attrs)
        .content(root)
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
    Library::open(std::path::Path::new(":memory:"))
}

fn root() -> AnyElement {
    let db = match library() {
        Ok(db) => db,
        Err(e) => return text(format!("无法打开本地资料库：{e}")).into_element(),
    };
    layout(State::new(db))
}

pub(crate) fn layout(a: State) -> AnyElement {
    on_key("ctrl+r", move |_| {
        if !a.login.get_untracked() {
            a.refresh()
        }
    });
    on_key("ctrl+n", move |_| {
        if !a.login.get_untracked() {
            a.begin(true)
        }
    });
    for (key, step) in [("alt+down", 1), ("alt+up", -1)] {
        on_key(key, move |_| {
            if !a.login.get_untracked() {
                a.move_by(step)
            }
        });
    }
    view()
        .flex_1()
        .bg(BG)
        .child(when(
            move || a.adding.get(),
            move || dynamic(move || add_bar(a)),
        ))
        .child(
            view()
                .flex_row()
                .flex_1()
                .child(sidebar(a))
                .child(middle(a))
                .child(reader(a)),
        )
        .child(when(
            move || a.login.get() && !a.web.get(),
            move || login_dialog(a),
        ))
        .child(when(move || a.web.get(), move || web_reader(a)))
        .child(
            view()
                .h(px(30.))
                .bg(PANEL)
                .px_4()
                .border_t_1()
                .border_color(EDGE)
                .items_center()
                .flex_row()
                .child(
                    text(move || a.status.get())
                        .number_of_lines(1)
                        .text_color(DIM)
                        .text_size(px(12.))
                        .flex_1(),
                )
                .child(
                    text(move || {
                        if a.busy.get() {
                            "正在处理…"
                        } else {
                            "NetNewsWire  /  Windows"
                        }
                    })
                    .text_color(DIM)
                    .text_size(px(11.)),
                ),
        )
        .into_element()
}

fn action(label: &'static str, primary: bool, go: impl Fn() + 'static) -> AnyElement {
    button()
        .on_press(go)
        .h(px(32.))
        .px_3()
        .rounded(px(6.))
        .justify_center()
        .items_center()
        .bg(if primary { ACCENT } else { PANEL })
        .hover(move |s| {
            s.bg(if primary {
                AdaptiveColor::rgb(0x094999, 0x3673d3)
            } else {
                EDGE
            })
        })
        .active(|s| s.opacity(0.65))
        .child(
            text(label)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.))
                .text_color(if primary { WHITE } else { INK }),
        )
        .into_element()
}
fn line_input(draft: Signal<String>, placeholder: &'static str, a: State) -> AnyElement {
    input()
        .value(move || draft.get())
        .placeholder(placeholder)
        .on_change(move |v: &str| draft.set(v.to_owned()))
        .on_submit(move |_: &str| a.add())
        .h(px(34.))
        .flex_1()
        .border_1()
        .border_color(EDGE)
        .bg(BG)
        .text_color(INK)
        .rounded(px(6.))
        .px_3()
        .into_element()
}
fn add_bar(a: State) -> AnyElement {
    let edit = a.editing.get().is_some();
    let remote = a.remote_add.get();
    view()
        .flex_row()
        .items_center()
        .h(px(60.))
        .px_4()
        .gap_2()
        .border_b_1()
        .border_color(EDGE)
        .child(
            text(if edit {
                "编辑本地订阅"
            } else if remote {
                "添加 Feedly 订阅"
            } else {
                "添加本地订阅"
            })
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(INK),
        )
        .child(line_input(
            a.draft,
            if edit {
                "订阅名称"
            } else if remote {
                "输入 RSS 或 Atom 订阅源网址"
            } else {
                "输入网站或订阅源网址"
            },
            a,
        ))
        .child(view().w(px(178.)).flex_row().child(line_input(
            a.folder,
            if remote {
                "Feedly 文件夹（必填）"
            } else {
                "文件夹（可选）"
            },
            a,
        )))
        .child(action(
            if edit { "保存" } else { "订阅" },
            true,
            move || a.add(),
        ))
        .child(action("取消", false, move || a.begin(false)))
        .into_element()
}
fn nav(
    a: State,
    f: Filter,
    label: String,
    icon: &'static str,
    count: usize,
    color: AdaptiveColor,
) -> AnyElement {
    let target = f.clone();
    let active = move || a.filter.with(|v| *v == f);
    button()
        .h(px(35.))
        .px_2()
        .flex_row()
        .gap_2()
        .items_center()
        .rounded(px(6.))
        .bg(move || if active() { SELECT } else { PANEL })
        .hover(|s| s.bg(EDGE))
        .on_press(move || a.choose(target.clone()))
        .child(
            text(icon)
                .font_family("Segoe MDL2 Assets")
                .text_size(px(15.))
                .text_color(color),
        )
        .child(
            text(label)
                .number_of_lines(1)
                .flex_1()
                .text_size(px(14.))
                .text_color(INK),
        )
        .child(
            text(if count > 0 {
                count.to_string()
            } else {
                String::new()
            })
            .text_size(px(12.))
            .text_color(DIM),
        )
        .into_element()
}
fn sidebar(a: State) -> AnyElement {
    view()
        .w(px(222.))
        .bg(PANEL)
        .border_r_1()
        .border_color(EDGE)
        .child(
            view()
                .h(px(62.))
                .flex_row()
                .items_center()
                .gap_2()
                .px_4()
                .child(
                    image(nsh_core::element::ImageSrc::rgba(
                        64,
                        64,
                        include_bytes!(concat!(env!("OUT_DIR"), "/logo.rgba")),
                    ))
                    .size(px(30.)),
                )
                .child(
                    text("NetNewsWire")
                        .text_size(px(17.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(INK),
                ),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .px_3()
                .pb_3()
                .child(action("＋ 添加订阅", true, move || a.begin(true)))
                .child(action("刷新", false, move || a.refresh())),
        )
        .child(scroll().flex_1().child(dynamic(move || {
            let feeds = a.feeds.get();
            let count = feeds.iter().map(|f| f.unread).sum();
            let mut items = vec![
                nav(a, Filter::All, "全部文章".into(), "\u{e8a5}", 0, BLUE),
                nav(a, Filter::Today, "今天".into(), "\u{e787}", 0, BLUE),
                nav(a, Filter::Unread, "未读".into(), "\u{e91f}", count, BLUE),
                nav(a, Filter::Starred, "星标".into(), "\u{e735}", 0, GOLD),
            ];
            for remote in [false, true] {
                let color = if remote { GREEN } else { BLUE };
                let section = if remote { "Feedly" } else { "本地订阅" };
                items.push(view().h(px(12.)).into_element());
                items.push(nav(
                    a,
                    Filter::Account(remote),
                    section.into(),
                    if remote { "\u{e753}" } else { "\u{e7f8}" },
                    0,
                    color,
                ));
                if remote {
                    let connected = a.connected();
                    let mut actions = view().pl_2().pt_1();
                    if a.web.get() {
                        actions = actions
                            .child(
                                text(if a.web_ready.get() {
                                    "网页阅读 · 标记仅本机"
                                } else {
                                    "网页需要登录"
                                })
                                .text_size(px(12.))
                                .text_color(DIM)
                                .px_2()
                                .py_1(),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .gap_1()
                                    .child(action("打开网页", false, move || a.open_web()))
                                    .child(action("断开", false, move || a.disconnect())),
                            );
                    } else if connected {
                        let status = if a.renewable() {
                            "已连接 · 自动续期"
                        } else {
                            "已连接 · 到期需重新授权"
                        };
                        actions = actions
                            .child(
                                text(status)
                                    .text_size(px(12.))
                                    .text_color(DIM)
                                    .px_2()
                                    .py_1(),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .gap_1()
                                    .child(action("同步 Feedly", false, move || a.sync()))
                                    .child(action("断开", false, move || a.disconnect())),
                            )
                            .child(action("添加 Feedly 订阅", false, move || {
                                if !a.busy.get_untracked() {
                                    a.begin(true);
                                    a.remote_add.set(true)
                                }
                            }));
                    } else {
                        actions = actions
                            .child(action("登录 Feedly", true, move || a.open_web()))
                            .child(action("API 登录", false, move || {
                                if !a.busy.get_untracked() {
                                    a.begin(false);
                                    a.login.set(true);
                                } else {
                                    a.status.set("请等待当前操作完成后再登录".into())
                                }
                            }));
                    }
                    if a.cached() {
                        actions = actions.child(action("清除 Feedly 缓存", false, move || {
                            a.remove(None)
                        }))
                    }
                    items.push(actions.into_element());
                }
                let mut group = String::new();
                for feed in feeds.iter().filter(|f| f.remote == remote) {
                    if group != feed.folder {
                        group.clone_from(&feed.folder);
                        let unread = feeds
                            .iter()
                            .filter(|f| f.remote == remote && f.folder == group)
                            .map(|f| f.unread)
                            .sum();
                        items.push(nav(
                            a,
                            Filter::Folder(remote, group.clone()),
                            group.clone(),
                            "\u{e8b7}",
                            unread,
                            DIM,
                        ));
                    }
                    items.push(
                        view()
                            .pl_2()
                            .child(nav(
                                a,
                                Filter::Feed(feed.key.clone()),
                                feed.name.clone(),
                                if feed.error.is_empty() {
                                    "\u{e8a1}"
                                } else {
                                    "\u{e7ba}"
                                },
                                feed.unread,
                                if feed.error.is_empty() { color } else { GOLD },
                            ))
                            .into_element(),
                    );
                }
            }
            view().px_2().children(items)
        })))
        .child(
            view()
                .flex_row()
                .px_2()
                .py_2()
                .justify_between()
                .border_t_1()
                .border_color(EDGE)
                .child(action("导入 OPML", false, move || a.opml(true)))
                .child(action("导出", false, move || a.opml(false))),
        )
        .into_element()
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
fn row(a: State, pos: Position) -> AnyElement {
    dynamic(move || {
        let Some(item) = a.rows.with(|rows| rows.get(pos.index()).cloned()) else {
            return view().into_element();
        };
        let id = item.id;
        let selected = move || a.selection.with(|s| s.as_ref().is_some_and(|x| x.id == id));
        button()
            .h(px(114.))
            .px_4()
            .py_3()
            .gap_1()
            .border_b_1()
            .border_color(EDGE)
            .bg(move || if selected() { SELECT } else { BG })
            .hover(|s| s.bg(PANEL))
            .on_press(move || a.select(id))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(view().size(px(7.)).rounded(px(4.)).bg(if item.read {
                        EDGE
                    } else {
                        BLUE
                    }))
                    .child(
                        text(item.source)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if item.read { DIM } else { BLUE })
                            .number_of_lines(1)
                            .flex_1(),
                    )
                    .child(text(if item.star { "★" } else { "" }).text_color(GOLD))
                    .child(
                        text(stamp(item.date, false))
                            .text_size(px(12.))
                            .text_color(DIM),
                    ),
            )
            .child(
                text(item.title)
                    .number_of_lines(2)
                    .line_height(px(20.))
                    .text_size(px(15.))
                    .text_color(INK)
                    .font_weight(if item.read {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::BOLD
                    }),
            )
            .child(
                text(item.body.split_whitespace().collect::<Vec<_>>().join(" "))
                    .number_of_lines(1)
                    .text_size(px(13.))
                    .text_color(DIM),
            )
            .into_element()
    })
}
fn middle(a: State) -> AnyElement {
    view()
        .w(px(328.))
        .border_r_1()
        .border_color(EDGE)
        .child(
            view()
                .px_3()
                .py_3()
                .gap_2()
                .border_b_1()
                .border_color(EDGE)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            text(move || format!("{} 篇文章", a.rows.with(Vec::len)))
                                .flex_1()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                        )
                        .child(action("全部已读", false, move || {
                            let ids = a.rows.with_untracked(|rows| {
                                rows.iter()
                                    .filter(|r| !r.read)
                                    .map(|r| r.id)
                                    .collect::<Vec<_>>()
                            });
                            if ids.is_empty() {
                                return;
                            }
                            let answer = nsh_base::alert_dialog()
                                .title(format!("将当前列表的 {} 篇文章标为已读？", ids.len()))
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
                            });
                        })),
                )
                .child(
                    input()
                        .value(move || a.query.get())
                        .placeholder("搜索标题、来源和正文")
                        .h(px(34.))
                        .px_3()
                        .rounded(px(7.))
                        .bg(PANEL)
                        .text_color(INK)
                        .on_change(move |value: &str| {
                            a.query.set(value.to_owned());
                            a.search();
                            a.list.scroll_to_offset(px(0.), false)
                        }),
                )
                .child(dynamic(move || {
                    let mut controls = vec![];
                    if let Filter::Feed(key) = a.filter.get()
                        && let Some(f) =
                            a.feeds.with(|fs| fs.iter().find(|f| f.key == key).cloned())
                    {
                        if !f.error.is_empty() {
                            controls.push(
                                text(f.error.clone())
                                    .text_color(GOLD)
                                    .text_size(px(12.))
                                    .number_of_lines(3)
                                    .into_element(),
                            )
                        }
                        if !f.remote {
                            controls.push(
                                view()
                                    .flex_row()
                                    .gap_2()
                                    .self_start()
                                    .child(action("编辑", false, move || a.edit(f.clone())))
                                    .child(action("取消订阅", false, move || {
                                        a.remove(Some(key.clone()))
                                    }))
                                    .into_element(),
                            )
                        } else if a.connected() {
                            controls.push(action("从 Feedly 文件夹移除", false, move || {
                                a.remove_remote(f.clone())
                            }));
                        }
                    }
                    controls
                })),
        )
        .child(when(
            move || a.rows.with(Vec::is_empty),
            || {
                text("暂无文章")
                    .text_size(px(14.))
                    .text_color(DIM)
                    .self_center()
                    .pt_4()
            },
        ))
        .child(
            list(move || a.rows.with(Vec::len), move |pos| row(a, pos))
                .element_ref(&a.list)
                .key_at(move |i| a.rows.with(|r| r[i].id))
                .estimated_item_size(px(114.))
                .flex_1(),
        )
        .into_element()
}
fn reader(a: State) -> AnyElement {
    view()
        .flex_1()
        .child(dynamic(move || {
            let Some(article) = a.selection.get() else {
                let empty = a.feeds.with(Vec::is_empty);
                return view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        text(if empty {
                            "开始阅读"
                        } else {
                            "选择一篇文章"
                        })
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(25.))
                        .text_color(INK),
                    )
                    .child(
                        text(if empty {
                            "添加网站、导入 OPML，或连接 Feedly。"
                        } else {
                            "使用 Alt + ↑ / ↓ 切换文章"
                        })
                        .text_color(DIM)
                        .text_size(px(14.)),
                    )
                    .child(when(empty, move || {
                        view()
                            .flex_row()
                            .gap_2()
                            .pt_2()
                            .child(action("添加订阅", true, move || a.begin(true)))
                            .child(action("导入订阅", false, move || a.opml(true)))
                    }))
                    .into_element();
            };
            let id = article.id;
            let byline = if article.byline.is_empty() {
                stamp(article.date, true)
            } else {
                format!("{}    ·    {}", article.byline, stamp(article.date, true))
            };
            let url = article.url;
            view()
                .flex_1()
                .child(
                    view()
                        .flex_row()
                        .gap_1()
                        .h(px(57.))
                        .items_center()
                        .px_3()
                        .border_b_1()
                        .border_color(EDGE)
                        .child(action(
                            if article.star {
                                "★ 已星标"
                            } else {
                                "☆ 星标"
                            },
                            false,
                            move || a.mark(&[id], true, !article.star),
                        ))
                        .child(action(
                            if article.read {
                                "标为未读"
                            } else {
                                "标为已读"
                            },
                            false,
                            move || a.mark(&[id], false, !article.read),
                        ))
                        .child(view().flex_1())
                        .child(action("A−", false, move || {
                            a.zoom.update(|v| *v = (*v - 1).max(13))
                        }))
                        .child(action("A＋", false, move || {
                            a.zoom.update(|v| *v = (*v + 1).min(30))
                        }))
                        .child(when(!url.is_empty(), move || {
                            let url = url.clone();
                            action("原文 ↗", false, move || {
                                if let Ok(link) = local::web_url(&url) {
                                    let answer = open_url(link.to_string());
                                    a.run(async move {
                                        anyhow::ensure!(answer.await, "无法打开浏览器");
                                        Ok(())
                                    });
                                }
                            })
                        })),
                )
                .child(
                    scroll().flex_1().element_ref(&a.page).child(
                        view()
                            .p(px(34.))
                            .gap_4()
                            .selectable(true)
                            .child(
                                text(article.source)
                                    .text_color(BLUE)
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                text(article.title)
                                    .text_size(px(28.))
                                    .line_height(px(38.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(INK),
                            )
                            .child(text(byline).text_size(px(13.)).text_color(DIM))
                            .child(view().h(px(1.)).bg(EDGE))
                            .child(if !article.html.is_empty() {
                                nsh_base::text_view()
                                    .html(Some(SharedString::from(article.html)))
                                    .selectable(true)
                                    .gap_3()
                                    .on_link_press(move |e: &nsh_base::TextViewLinkPressEvent| {
                                        if local::web_url(&e.url).is_ok() {
                                            drop(open_url(e.url.to_string()))
                                        }
                                    })
                                    .text_color(INK)
                                    .text_size(move || px(a.zoom.get() as f32))
                                    .line_height(move || px(a.zoom.get() as f32 * 1.7))
                                    .into_element()
                            } else {
                                text(if article.body.is_empty() {
                                    "订阅源未提供正文。".into()
                                } else {
                                    article.body
                                })
                                .text_color(INK)
                                .text_size(move || px(a.zoom.get() as f32))
                                .line_height(move || px(a.zoom.get() as f32 * 1.7))
                                .into_element()
                            }),
                    ),
                )
                .into_element()
        }))
        .into_element()
}

// Keep the native node mounted. Hiding its overlay makes nsh clip the HWND
// and call SetIsVisible(false) without disposing the private browser session.
fn web_reader(a: State) -> AnyElement {
    let site = signal("正在连接 Feedly…".to_string());
    view()
        .absolute().inset_0().z_index(10)
        .style_when(move || !a.login.get(), |s| s.invisible().pointer_events(PointerEvents::None))
        .items_center().justify_center().bg(rgba(0x10172688))
        .child(view().w(percentage(0.86)).h(percentage(0.93))
            .rounded(px(10.)).p_4().bg(BG).gap_2()
            .child(view().flex_row().items_center().gap_2()
                .child(text("Feedly 网页阅读 · 实验功能").font_weight(FontWeight::SEMIBOLD).text_color(INK))
                .child(text(move || site.get()).text_size(px(13.)).text_color(DIM).flex_1().number_of_lines(1))
                .child(when(move || a.web_ready.get(), move || {
                    action("返回阅读器", true, move || a.login.set(false))
                }))
                .child(action("重新载入", false, move || {
                    a.web_notice.set("正在重新载入 Feedly…".into());
                    a.web_ref.command("home", serde_json::Value::Null);
                }))
                .child(action("断开连接", false, move || a.disconnect())))
            .child(native(feedly::WEB_COMPONENT)
                .test_id("feedly-web")
                .element_ref(&a.web_ref)
                .flex_1().focusable(move || a.login.get())
                .on_native_event(move |event: &NativeEvent| {
                    if &*event.name == "origin" {
                        site.set(event.data.as_str().unwrap_or_default().to_owned());
                    } else {
                        a.web_event(event);
                    }
                }))
            .child(text(move || a.web_notice.get()).text_size(px(13.)).text_color(BLUE).number_of_lines(2))
            .child(text("网页在本次运行期间保持登录。仅导入网页加载的订阅和文章，原生阅读标记不会回写。")
                .text_size(px(12.)).text_color(DIM).number_of_lines(2)))
        .into_element()
}

fn login_dialog(a: State) -> AnyElement {
    let oauth = feedly::registration_available();
    let manual = signal(!oauth);
    let message = signal(String::new());
    let site = signal("正在连接授权服务…".to_owned());
    let header = view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            text("登录 Feedly")
                .font_weight(FontWeight::BOLD)
                .text_size(px(17.))
                .text_color(INK),
        )
        .child(
            text(move || {
                if manual.get() {
                    String::new()
                } else {
                    site.get()
                }
            })
            .number_of_lines(1)
            .text_color(DIM)
            .text_size(px(13.))
            .flex_1(),
        )
        .child(when(oauth, move || {
            dynamic(move || {
                let label = if manual.get() {
                    "使用网页登录"
                } else {
                    "使用访问令牌"
                };
                action(label, false, move || {
                    message.set(String::new());
                    manual.update(|v| *v = !*v);
                })
            })
        }))
        .child(action("取消", false, move || a.login.set(false)));
    let notice = move || {
        if manual.get() {
            "令牌只在本次运行期间使用。到期后请重新授权。"
        } else {
            "授权完成后会自动关闭窗口，并同步订阅、文章、已读和星标。"
        }
    };
    let panel = view()
        .w(percentage(0.78))
        .h(move || {
            if manual.get() {
                percentage(0.65)
            } else {
                percentage(0.92)
            }
        })
        .bg(BG)
        .rounded(px(10.))
        .p_4()
        .gap_2()
        .child(header)
        .child(when(
            move || !manual.get(),
            move || {
                native(feedly::LOGIN_COMPONENT)
                    .flex_1()
                    .focusable(true)
                    .on_native_event(move |event: &NativeEvent| match &*event.name {
                        "origin" => {
                            site.set(event.data.as_str().unwrap_or_default().to_owned());
                        }
                        "failure" => {
                            message.set(event.data.as_str().unwrap_or("无法登录").to_owned())
                        }
                        "authorized" => {
                            #[cfg(windows)]
                            if let Some(grant) = event.data.as_u64().and_then(feedly::login::take) {
                                a.authorize(async move {
                                    blocking(move || feedly::redeem(grant)).await?
                                });
                            }
                        }
                        _ => {}
                    })
            },
        ))
        .child(when(
            move || manual.get(),
            move || token_entry(a, message, oauth),
        ))
        .child(text(notice).text_color(DIM).text_size(px(13.)))
        .child(
            text(move || message.get())
                .text_color(GOLD)
                .text_size(px(13.)),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .items_center()
                .child(action("导入 OPML 到本地", false, move || {
                    a.login.set(false);
                    a.opml(true);
                }))
                .child(
                    text("仅导入订阅，不会与 Feedly 同步。")
                        .text_size(px(12.))
                        .text_color(DIM),
                ),
        );
    nsh_base::dialog()
        .auto_focus(false)
        .on_cancel(move || a.login.set(false))
        .child(
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .bg(rgba(0x10172688))
                .child(panel),
        )
        .into_element()
}

fn token_entry(a: State, message: Signal<String>, oauth: bool) -> AnyElement {
    let token = signal_with(zeroize::Zeroizing::new(String::new()), SignalEquals::Never);
    let submit = move || match token.with_untracked(|s| feedly::Session::manual(s)) {
        Ok(session) => {
            token.set(zeroize::Zeroizing::new(String::new()));
            a.connect(session);
        }
        Err(error) => message.set(error.to_string()),
    };
    let help = if oauth {
        "使用 Feedly 为你签发的 API 访问令牌。"
    } else {
        "此安装尚未配置 Feedly OAuth。可使用已有的 Feedly API 访问令牌，或导入 OPML。"
    };
    view()
        .flex_1()
        .justify_center()
        .gap_3()
        .child(text(help).text_color(INK).text_size(px(14.)))
        .child(
            view()
                .flex_row()
                .gap_2()
                .items_center()
                .child(
                    input()
                        .masked(true)
                        .placeholder("Feedly API 访问令牌")
                        .on_change(move |value: &str| {
                            token.set(zeroize::Zeroizing::new(value.to_string()))
                        })
                        .on_submit(move |_: &str| submit())
                        .h(px(36.))
                        .flex_1()
                        .border_1()
                        .border_color(EDGE)
                        .rounded(px(6.))
                        .px_3()
                        .text_color(INK)
                        .bg(BG),
                )
                .child(action("连接并同步", true, submit)),
        )
        .into_element()
}

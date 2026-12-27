use crate::{
    db::{Article, Feed, Filter, Library},
    feedly, local,
};
use anyhow::{Context, Result};
use nsh_core::prelude::*;
use std::{rc::Rc, time::Duration};

#[derive(Copy, Clone)]
pub struct State {
    owner: Owner,
    db: Signal<Rc<Library>>,
    pub feeds: Signal<Vec<Feed>>,
    pub rows: Signal<Vec<Article>>,
    pub selection: Signal<Option<Article>>,
    pub filter: Signal<Filter>,
    pub query: Signal<String>,
    pub status: Signal<String>,
    pub adding: Signal<bool>,
    pub editing: Signal<Option<String>>,
    pub draft: Signal<String>,
    pub folder: Signal<String>,
    pub busy: Signal<bool>,
    pub online: Signal<bool>,
    pub web: ElementRef,
    pub list: ElementRef,
    pub page: ElementRef,
    pub zoom: Signal<i32>,
}
impl State {
    pub fn new(db: Library) -> Self {
        let a = Self {
            owner: Owner::current(),
            db: signal_with(Rc::new(db), SignalEquals::Never),
            feeds: signal_with(vec![], SignalEquals::Never),
            rows: signal_with(vec![], SignalEquals::Never),
            selection: signal_with(None, SignalEquals::Never),
            filter: signal(Filter::All),
            query: signal(String::new()),
            status: signal("就绪".into()),
            adding: signal(false),
            editing: signal(None),
            draft: signal(String::new()),
            folder: signal(String::new()),
            busy: signal(false),
            online: signal(false),
            web: element_ref(),
            list: element_ref(),
            page: element_ref(),
            zoom: signal(17),
        };
        a.reload();
        set_interval(Duration::from_secs(900), move || {
            if !a.online.get_untracked() {
                a.refresh()
            }
        });
        if !a.feeds.with_untracked(Vec::is_empty) {
            a.refresh()
        }
        a
    }
    fn db(self) -> Rc<Library> {
        self.db.get_untracked()
    }
    pub fn run(self, task: impl Future<Output = Result<()>> + 'static) {
        self.owner.run(move || {
            spawn(async move {
                if let Err(e) = task.await {
                    self.status.set(format!("{e:#}"))
                }
            });
        });
    }
    pub fn reload(self) {
        match self.db().feeds() {
            Ok(feeds) => self.feeds.set(feeds),
            Err(e) => self.status.set(e.to_string()),
        }
        self.search();
        if let Some(id) = self.selection.with_untracked(|a| a.as_ref().map(|i| i.id)) {
            self.selection.set(self.db().article(id).ok())
        }
    }
    pub fn search(self) {
        match self
            .db()
            .list(&self.filter.get_untracked(), &self.query.get_untracked())
        {
            Ok(rows) => self.rows.set(rows),
            Err(e) => self.status.set(e.to_string()),
        }
    }
    pub fn choose(self, filter: Filter) {
        if self.online.get_untracked() && self.busy.get_untracked() {
            return;
        }
        self.online.set(false);
        self.filter.set(filter);
        self.selection.set(None);
        self.query.set(String::new());
        self.search();
        self.list.scroll_to_offset(px(0.), false);
    }
    pub fn mark(self, ids: &[i64], star: bool, value: bool) {
        if let Err(e) = self.db().mark(ids, star, value) {
            self.status.set(e.to_string());
            return;
        }
        self.reload();
    }
    pub fn select(self, id: i64) {
        if let Ok(a) = self.db().article(id) {
            let read = a.read;
            self.selection.set(Some(a));
            if !read {
                self.mark(&[id], false, true)
            }
            self.page.scroll_to_offset(px(0.), false);
        }
    }
    pub fn move_by(self, step: isize) {
        let current = self.selection.with_untracked(|a| a.as_ref().map(|i| i.id));
        let target = self.rows.with_untracked(|rows| {
            let i = rows
                .iter()
                .position(|a| Some(a.id) == current)
                .map(|i| i.saturating_add_signed(step))
                .unwrap_or(0);
            rows.get(i).map(|a| (i, a.id))
        });
        if let Some((i, id)) = target {
            self.select(id);
            self.list
                .scroll_to_index(i as u32, percentage(0.5), px(0.), false)
        }
    }
    pub fn begin(self, enabled: bool) {
        self.editing.set(None);
        self.draft.set(String::new());
        self.folder.set(String::new());
        self.adding.set(enabled);
    }
    pub fn edit(self, feed: Feed) {
        self.editing.set(Some(feed.key));
        self.draft.set(feed.name);
        self.folder.set(feed.folder);
        self.adding.set(true);
    }
    pub fn add(self) {
        if let Some(key) = self.editing.get_untracked() {
            match self.db().edit(
                &key,
                &self.draft.get_untracked(),
                &self.folder.get_untracked(),
            ) {
                Ok(()) => {
                    self.begin(false);
                    self.reload();
                    self.status.set("已保存".into())
                }
                Err(e) => self.status.set(e.to_string()),
            }
            return;
        }
        if self.busy.get_untracked() {
            return;
        }
        let mut key = self.draft.get_untracked().trim().to_owned();
        if !key.contains("://") {
            key = format!("https://{key}")
        }
        let folder = self.folder.get_untracked().trim().to_owned();
        self.start("正在查找订阅源…", async move {
            let (feed, items) = blocking(move || {
                local::fetch(
                    Feed {
                        key,
                        folder,
                        ..Default::default()
                    },
                    true,
                )
            })
            .await??;
            let added = self.db().add(&feed)?;
            self.db().update(&feed, &items)?;
            self.adding.set(false);
            self.draft.set(String::new());
            self.folder.set(String::new());
            self.choose(Filter::Feed(feed.key));
            Ok(if added {
                "订阅成功"
            } else {
                "已订阅，内容已更新"
            }
            .into())
        })
    }
    fn start(self, label: &str, task: impl Future<Output = Result<String>> + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.status.set(label.to_owned());
        self.run(async move {
            let result = task.await;
            self.busy.set(false);
            self.reload();
            self.status.set(result?);
            Ok(())
        })
    }
    pub fn refresh(self) {
        let feeds = self
            .feeds
            .with_untracked(|fs| fs.iter().filter(|f| !f.remote).cloned().collect::<Vec<_>>());
        if feeds.is_empty() {
            return;
        }
        self.start("正在刷新本地订阅…", async move {
            let mut failed = 0;
            for chunk in feeds.chunks(4) {
                let handles = chunk
                    .iter()
                    .cloned()
                    .map(|f| blocking(move || local::fetch(f, false)))
                    .collect::<Vec<_>>();
                for (f, handle) in chunk.iter().zip(handles) {
                    match handle.await? {
                        Ok((feed, items)) => self.db().update(&feed, &items)?,
                        Err(e) => {
                            failed += 1;
                            self.db().failed(&f.key, &format!("{e:#}"))?;
                        }
                    }
                }
                self.reload()
            }
            Ok(format!(
                "{}  已刷新 {} 个本地订阅，{} 个失败",
                chrono::Local::now().format("%H:%M"),
                feeds.len() - failed,
                failed
            ))
        });
    }
    pub fn sync(self) {
        self.start("正在通过 Feedly 网页会话同步…", async move {
            let n = feedly::sync(self.db(), self.web).await?;
            self.online.set(false);
            self.choose(Filter::Account(true));
            Ok(format!("已同步 Feedly 最近 {n} 篇文章"))
        })
    }
    pub fn remove(self, key: Option<String>) {
        if self.busy.get_untracked() {
            return;
        }
        let title = if key.is_some() {
            "取消订阅并移除此源的本地文章？"
        } else {
            "清除 Feedly 缓存与待同步更改？网页账户请在 Feedly 内退出。"
        };
        let answer = nsh_base::alert_dialog()
            .title(title)
            .cancel("no", "取消")
            .destructive("yes", "移除")
            .show();
        self.run(async move {
            if answer
                .await
                .is_ok_and(|a| a.action.as_deref() == Some("yes"))
                && !self.busy.get_untracked()
            {
                if let Some(k) = key {
                    self.db().delete(&k)?
                } else {
                    self.db().forget()?
                }
                self.choose(Filter::All);
                self.reload();
                self.status.set("已移除".into());
            }
            Ok(())
        })
    }
    pub fn opml(self, import: bool) {
        if self.busy.get_untracked() {
            return;
        }
        let dialog = file_dialog()
            .filter(FileFilter::new("OPML", ["opml", "xml"]))
            .file_name("subscriptions.opml");
        let answer = if import {
            dialog.open_file()
        } else {
            dialog.save_file()
        };
        self.run(async move {
            let Some(path) = answer.await.map_err(anyhow::Error::msg)? else {
                return Ok(());
            };
            if import {
                let feeds = blocking(move || {
                    local::opml(&std::fs::read_to_string(path).context("无法打开 OPML")?)
                })
                .await??;
                let db = self.db();
                let tx = db.0.unchecked_transaction()?;
                let mut count = 0;
                for f in &feeds {
                    if db.add(f)? {
                        count += 1
                    }
                }
                tx.commit()?;
                self.reload();
                self.status.set(format!("已导入 {count} 个本地订阅"));
                self.refresh()
            } else {
                let xml = local::export(&self.feeds.get_untracked());
                std::fs::write(path, xml)?;
                self.status.set("本地订阅已导出".into())
            }
            Ok(())
        })
    }
}

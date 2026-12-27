mod streams;
mod writes;
use crate::{
    db::{Article, Feed, Filter, Library, ReadScope},
    feedly, local,
};
use anyhow::{Context, Result};
use nsh_core::prelude::*;
use std::{collections::HashSet, rc::Rc, time::Duration};

#[derive(Copy, Clone)]
pub struct State {
    owner: Owner,
    db: Signal<Rc<Library>>,
    pub feeds: Signal<Vec<Feed>>,
    pub catalog: Signal<feedly::sources::Catalog>,
    pub tool_result: Signal<Option<feedly::sources::ToolResult>>,
    pub hits: Signal<Option<Vec<feedly::sources::Hit>>>,
    pub unread_sources: Signal<bool>,
    pub rows: Signal<Vec<Article>>,
    pub selection: Signal<Option<Article>>,
    pub filter: Signal<Filter>,
    pub scope: Signal<ReadScope>,
    // Only the rows opened in this unread view survive its read filter.
    opened: Signal<HashSet<i64>>,
    pub query: Signal<String>,
    pub status: Signal<String>,
    pub adding: Signal<bool>,
    pub editing: Signal<Option<String>>,
    pub draft: Signal<String>,
    pub folder: Signal<String>,
    pub busy: Signal<bool>,
    pub login: Signal<bool>,
    pub web_profile: Signal<Option<String>>,
    pub restoring: Signal<bool>,
    pub web_load: Signal<(u64, String)>,
    pub web_ready: Signal<bool>,
    verified: Signal<bool>,
    ticket: Signal<u64>,
    pub write: Signal<Option<feedly::web::Write>>,
    pub stream: Signal<Option<feedly::web::Write>>,
    api_downloading: Signal<bool>,
    pub stream_error: Signal<Option<(String, String)>>,
    pub write_error: Signal<String>,
    pub web_notice: Signal<String>,
    web_generation: Signal<u64>,
    web_attempt: Signal<u64>,
    pub remote_add: Signal<bool>,
    session: Signal<Option<feedly::Session>>,
}
impl State {
    pub fn new(db: Library) -> Self {
        let profile = db.web_profile();
        let unread_sources = db.unread_sources();
        let status = match &profile {
            Ok(_) => String::new(),
            Err(error) => format!("无法恢复 Feedly 登录。{error}"),
        };
        let profile = profile.unwrap_or_default();
        let restoring = profile.is_some();
        let a = Self {
            owner: Owner::current(),
            db: signal_with(Rc::new(db), SignalEquals::Never),
            feeds: signal_with(vec![], SignalEquals::Never),
            catalog: signal(Default::default()),
            tool_result: signal(None),
            hits: signal(None),
            unread_sources: signal(unread_sources),
            rows: signal_with(vec![], SignalEquals::Never),
            selection: signal_with(None, SignalEquals::Never),
            filter: signal(Filter::All),
            scope: signal(ReadScope::All),
            opened: signal(HashSet::new()),
            query: signal(String::new()),
            status: signal(status.clone()),
            adding: signal(false),
            editing: signal(None),
            draft: signal(String::new()),
            folder: signal(String::new()),
            busy: signal(false),
            login: signal(false),
            web_profile: signal(profile),
            restoring: signal(restoring),
            web_load: signal((0, String::new())),
            web_ready: signal(false),
            verified: signal(false),
            ticket: signal(0),
            write: signal(None),
            stream: signal(None),
            api_downloading: signal(false),
            stream_error: signal(None),
            write_error: signal(String::new()),
            web_notice: signal(status),
            web_generation: signal(0),
            web_attempt: signal(0),
            remote_add: signal(false),
            session: signal_with(None, SignalEquals::Never),
        };
        a.reload();
        if restoring {
            set_timeout(Duration::from_secs(30), move || {
                if a.restoring.get_untracked() {
                    a.restoring.set(false);
                    a.web_message("未能确认 Feedly 登录。请检查连接或重新登录。");
                }
            });
        }
        set_interval(Duration::from_secs(1), move || {
            if let Err(error) = a.prefetch_next() {
                a.status.set(error.to_string());
            }
        });
        set_interval(Duration::from_secs(900), move || {
            if !a.login.get_untracked() {
                a.refresh()
            }
        });
        if !a.feeds.with_untracked(Vec::is_empty) {
            a.refresh()
        }
        a
    }
    pub(crate) fn db(self) -> Rc<Library> {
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
        match self.db().catalog() {
            Ok(catalog) => self.catalog.set(catalog),
            Err(e) => self.status.set(e.to_string()),
        }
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
        let rows = self.opened.with_untracked(|opened| {
            self.db().list_view(
                &self.filter.get_untracked(),
                &self.query.get_untracked(),
                opened,
            )
        });
        match rows {
            Ok(mut rows) => {
                match self.scope.get_untracked() {
                    ReadScope::All => (),
                    ReadScope::Unread => self.opened.with_untracked(|opened| {
                        rows.retain(|r| !r.read || opened.contains(&r.id))
                    }),
                    ReadScope::Read => rows.retain(|r| r.read),
                }
                self.rows.set(rows);
            }
            Err(e) => self.status.set(e.to_string()),
        }
    }
    pub fn set_scope(self, scope: ReadScope) {
        if scope != self.scope.get_untracked() {
            self.opened.update(HashSet::clear);
        }
        if self.filter.get_untracked() == Filter::Unread && scope != ReadScope::Unread {
            self.filter.set(Filter::All);
        }
        self.scope.set(scope);
        self.search();
        self.load_selected();
    }
    pub fn choose(self, filter: Filter) {
        let scope = match filter {
            Filter::Unread => ReadScope::Unread,
            Filter::All | Filter::Today | Filter::Starred => ReadScope::All,
            _ => self.scope.get_untracked(),
        };
        if self.filter.get_untracked() != filter || self.scope.get_untracked() != scope {
            self.opened.update(HashSet::clear);
        }
        self.scope.set(scope);
        self.filter.set(filter);
        self.selection.set(None);
        self.query.set(String::new());
        self.search();
        self.load_selected();
    }
    pub fn mark(self, ids: &[i64], star: bool, value: bool) {
        if let Err(e) = self.db().mark(ids, star, value) {
            self.status.set(e.to_string());
            return;
        }
        self.reload();
        self.flush();
    }
    pub fn select(self, id: i64) {
        if let Ok(a) = self.db().article(id) {
            let read = a.read;
            self.selection.set(Some(a));
            if !read {
                if self.scope.get_untracked() == ReadScope::Unread {
                    self.opened.update(|opened| {
                        opened.insert(id);
                    });
                }
                self.mark(&[id], false, true)
            }
        }
    }
    pub fn close_add(self) {
        self.remote_add.set(false);
        self.editing.set(None);
        self.draft.set(String::new());
        self.folder.set(String::new());
        self.adding.set(false);
    }
    pub fn edit(self, feed: Feed) {
        self.remote_add.set(false);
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
                    self.close_add();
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
        let folder = self.folder.get_untracked().trim().to_owned();
        if self.remote_add.get_untracked() {
            if folder.is_empty() {
                self.status.set("请填写 Feedly 文件夹名称".into());
                return;
            }
            let keys = match feedly::sources::feed_keys(&self.draft.get_untracked()) {
                Ok(keys) => keys,
                Err(e) => {
                    self.status.set(e.to_string());
                    return;
                }
            };
            if self.web_open() {
                let result = if keys.len() == 1 {
                    self.web_subscription(true, keys[0].clone(), folder)
                } else {
                    self.manage(feedly::sources::Operation::Subscribe {
                        label: folder,
                        keys,
                    })
                };
                if let Err(e) = result {
                    self.status.set(e.to_string())
                }
                return;
            }
            self.start("正在添加 Feedly 订阅…", async move {
                let session = self.session.get_untracked().context("请先登录 Feedly")?;
                let account = self.db().account()?;
                for (i, key) in keys.into_iter().enumerate() {
                    if let Err(error) = feedly::subscription(
                        session.clone(),
                        account.clone(),
                        key,
                        folder.clone(),
                        true,
                    )
                    .await
                    {
                        if i > 0 {
                            let _ = feedly::sync(self.db(), session).await;
                        }
                        return Err(error.context(format!("已提交 {i} 个订阅源，请刷新后核对")));
                    }
                }
                self.close_add();
                feedly::sync(self.db(), session)
                    .await
                    .context("订阅请求已提交，刷新失败")?;
                self.choose(Filter::Account(true));
                Ok("已提交 Feedly 订阅".into())
            });
            return;
        }
        let mut key = self.draft.get_untracked().trim().to_owned();
        if key.contains(['\r', '\n']) {
            self.status.set("本地订阅请每次添加一个地址".into());
            return;
        }
        if !key.contains("://") {
            key = format!("https://{key}")
        }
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
            if result
                .as_ref()
                .is_err_and(|e| e.is::<feedly::AuthRequired>())
            {
                self.session.set(None);
            }
            self.busy.set(false);
            self.reload();
            self.status.set(result?);
            // A mark may have arrived after the sync passed that field.
            if self.connected() {
                self.flush();
            }
            Ok(())
        })
    }
    pub fn refresh(self) {
        if self.busy.get_untracked() || self.login.get_untracked() {
            return;
        }
        if self.web_open() {
            self.refresh_web();
        }
        let feeds = self
            .feeds
            .with_untracked(|fs| fs.iter().filter(|f| !f.remote).cloned().collect::<Vec<_>>());
        let session = self.session.get_untracked();
        if feeds.is_empty() && session.is_none() {
            return;
        }
        self.start("正在刷新订阅…", async move {
            let remote = if let Some(session) = session {
                Some(feedly::sync(self.db(), session).await)
            } else {
                None
            };
            let local = self.refresh_local(feeds).await?;
            if let Some(result) = remote {
                result?;
            }
            Ok(local)
        });
    }
    async fn refresh_local(self, feeds: Vec<Feed>) -> Result<String> {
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
        Ok(if failed == 0 {
            String::new()
        } else {
            format!("{failed} 个订阅刷新失败")
        })
    }
    pub fn web_open(self) -> bool {
        self.web_profile.with_untracked(Option::is_some)
    }
    pub fn open_web(self) -> Result<()> {
        if self.web_ready.get_untracked() {
            return Ok(());
        }
        if self.busy.get_untracked() || self.session.with_untracked(Option::is_some) {
            return Ok(());
        }
        if !self.web_open() {
            self.close_add();
            self.web_generation.set(0);
            self.web_notice
                .set("请登录 Feedly。确认账户和订阅后，网页将自动转入后台。".into());
            self.web_profile.set(Some(feedly::web::new_profile()?));
        }
        self.login.set(true);
        Ok(())
    }

    fn web_message(self, message: &str) {
        self.web_notice.set(message.into());
        self.status.set(message.into());
    }

    pub fn refresh_web(self) {
        if !self.web_open()
            || !self.web_ready.get_untracked()
            || self.write.with_untracked(Option::is_some)
        {
            return;
        }
        let Ok(account) = self.db().account() else {
            return;
        };
        if feedly::web::all_page(&account).is_none() {
            return;
        }
        self.verified.set(false);
        self.stream.set(None);
        self.web_message("");
        self.web_load.update(|(id, user)| {
            *id += 1;
            *user = account;
        });
        self.web_attempt.update(|n| *n += 1);
        let attempt = self.web_attempt.get_untracked();
        self.owner.run(move || {
            set_timeout(Duration::from_secs(30), move || {
                if self.web_open() && self.web_attempt.get_untracked() == attempt {
                    self.web_message("Feedly 未返回文章，请刷新或检查登录");
                }
            });
        });
    }

    pub fn web_event(self, event: &NativeEvent) {
        let Some(profile) = self.web_profile.get_untracked() else {
            return;
        };
        match &*event.name {
            "generation" => {
                if let Some(id) = event.data.as_u64() {
                    if self.web_generation.get_untracked() != id {
                        self.invalidate_page();
                    }
                    self.web_generation.set(id);
                }
            }
            "toolResult"=>{
                if let Ok((ticket,reply))=serde_json::from_value::<(u64,feedly::sources::ToolResult)>(event.data.clone())
                    && self.verified.get_untracked()
                    && self.write.with_untracked(|job| job.as_ref().is_some_and(|job|
                      job.ticket==ticket && job.generation==self.web_generation.get_untracked()
                      && matches!(&job.change,feedly::web::Change::Manage{action} if reply.matches(action)))) {
                    self.tool_result.set(Some(reply));
                    self.written(ticket,1);
                }
            }
            "results" => {
                if let Ok((ticket, hits)) =
                    serde_json::from_value::<(u64, Vec<feedly::sources::Hit>)>(event.data.clone())
                    && self.write.with_untracked(|job| {
                        job.as_ref().is_some_and(|job| {
                            job.ticket == ticket
                                && matches!(
                                    job.change,
                                    feedly::web::Change::Manage {
                                        action: feedly::sources::Operation::Search { .. }
                                            | feedly::sources::Operation::Similar { .. } | feedly::sources::Operation::Keyword{..}
                                    }
                                )
                        })
                    })
                    && hits.len() <= 40
                    && hits.iter().all(feedly::sources::Hit::valid)
                {
                    self.hits.set(Some(hits));
                    self.written(ticket, 1);
                }
            }
            "written" => {
                if let Ok((ticket, code)) = serde_json::from_value::<(u64, u8)>(event.data.clone())
                {
                    if self.stream.with_untracked(|s| s.as_ref().is_some_and(|j| j.ticket == ticket)) {
                        if code != 1 {
                            self.stream_failed(ticket, code);
                        }
                    } else {
                        self.written(ticket, code);
                    }
                }
            }
            "expired" => {
                self.invalidate_page();
                self.restoring.set(false);
                self.web_ready.set(false);
                self.web_attempt.update(|n| *n += 1);
                self.web_message("请重新登录 Feedly");
            }
            "failure" => {
                self.restoring.set(false);
                self.web_message(event.data.as_str().unwrap_or("网页加载失败"));
            }
            "need-profile" if event.data.as_u64() == Some(self.web_generation.get_untracked()) => {
                self.web_notice.set("正在验证账户…".to_owned())
            }
            "need-folders" if event.data.as_u64() == Some(self.web_generation.get_untracked()) => {
                self.web_notice.set("正在载入订阅…".to_owned())
            }
            "unavailable" if event.data.as_u64() == Some(self.web_generation.get_untracked()) => {
                self.web_message("未收到有效的 Feedly 数据，请刷新。")
            }
            "batch" => {
                let Ok(batch) = serde_json::from_value::<feedly::web::Batch>(event.data.clone())
                else {
                    return;
                };
                if batch.generation != self.web_generation.get_untracked() {
                    return;
                }
                self.restoring.set(false);
                let new_page = !self.verified.get_untracked();
                if let Err(error) = self.db().sync_reader(
                    &profile,
                    batch.catalog.as_ref(),
                    &batch.user,
                    &batch.feeds,
                    &batch.entries,
                ) {
                    self.web_ready.set(false);
                    if let Err(e) = self.disconnect() {
                        self.web_message(&format!("无法断开 Feedly。{e}"));
                    } else {
                        self.status.set(format!("已停止网页读取。{error}"));
                    }
                    return;
                }
                if let Some(counts)=&batch.counts && let Err(err)=self.db().receive_counts(counts){
                    self.status.set(err.to_string());
                }
                self.verified.set(true);
                self.reload();
                if let Some((id, unread_only)) = &batch.stream_page {
                    self.received_stream(id, *unread_only, batch.entries.iter().any(|(_, a)| !a.read));
                }
                // If Feedly removed the selected feed or folder, don't leave its
                // article open under a title that no longer exists.
                if let Some(catalog) = &batch.catalog {
                    let removed = match self.filter.get_untracked() {
                        Filter::Feed(key) if key.starts_with("feed/") => {
                            !catalog.details.contains_key(&key)
                        }
                        Filter::Collection(id) => !catalog.groups.iter().any(|g| g.id == id),
                        _ => false,
                    };
                    if removed {
                        self.choose(Filter::Account(true));
                    }
                }
                let first = !self.web_ready.get_untracked();
                let just_signed_in = first && self.login.get_untracked();
                if first {
                    self.web_ready.set(true);
                }
                if just_signed_in {
                    self.login.set(false);
                    self.choose(Filter::Account(true));
                }
                if batch.stream_received || batch.feeds.is_empty() {
                    self.web_attempt.update(|v| *v += 1);
                }
                if new_page {
                    self.web_message("");
                    self.write_error.set(String::new());
                }
                if first
                    && !batch.feeds.is_empty()
                    && !batch.stream_received
                    && !self.db().has_pending().unwrap_or(false)
                {
                    self.refresh_web();
                } else if new_page {
                    self.flush();
                    self.load_selected();
                }
            }
            _ => {}
        }
    }

    pub fn connected(self) -> bool {
        self.session.with(Option::is_some)
    }
    pub fn cached(self) -> bool {
        self.db().account().is_ok()
    }
    pub fn renewable(self) -> bool {
        self.session
            .with(|session| session.as_ref().is_some_and(feedly::Session::renewable))
    }
    pub fn connect(self, session: feedly::Session) {
        self.authorize(async move { Ok(session) })
    }
    pub fn authorize(self, grant: impl Future<Output = Result<feedly::Session>> + 'static) {
        if !self.login.get_untracked() || self.web_open() {
            return;
        }
        self.login.set(false);
        self.start("正在验证 Feedly 账户并同步…", async move {
            let session = grant.await?;
            feedly::sync(self.db(), session.clone()).await?;
            self.session.set(Some(session));
            self.choose(Filter::Account(true));
            Ok(String::new())
        })
    }
    pub fn disconnect(self) -> Result<()> {
        if let Some(_profile) = self.web_profile.get_untracked() {
            self.db().forget_profile()?;
            self.tool_result.set(None);
            self.hits.set(None);
            self.invalidate_page();
            self.write_error.set(String::new());
            if self.remote_add.get_untracked() {
                self.close_add();
            }
            #[cfg(windows)]
            feedly::login::discard_on_close(_profile);
            self.login.set(false);
            self.web_profile.set(None);
            self.restoring.set(false);
            self.web_ready.set(false);
            self.web_attempt.update(|n| *n += 1);
            self.status.set(String::new());
            return Ok(());
        }
        if self.busy.get_untracked() {
            return Ok(());
        }
        self.session.set(None);
        if self.remote_add.get_untracked() {
            self.close_add()
        }
        self.status.set(String::new());
        Ok(())
    }
    pub fn sync(self) {
        if self.web_open() {
            self.refresh_web();
            return;
        }
        if let Some(session) = self.session.get_untracked() {
            self.start("正在同步 Feedly…", async move {
                feedly::sync(self.db(), session).await?;
                Ok(String::new())
            })
        }
    }
    pub fn remove_remote(self, feed: Feed) {
        if self.busy.get_untracked() {
            return;
        }
        let answer = nsh_base::alert_dialog()
            .title(format!(
                "从 Feedly 文件夹「{}」移除「{}」并清除该源的本地文章？",
                feed.folder, feed.name
            ))
            .cancel("no", "取消")
            .destructive("yes", "移除")
            .show();
        self.run(async move {
            if answer
                .await
                .is_ok_and(|a| a.action.as_deref() == Some("yes"))
            {
                if self.web_open() {
                    return self.web_subscription(false, feed.key, feed.folder);
                }
                self.start("正在移除 Feedly 订阅…", async move {
                    let session = self.session.get_untracked().context("请先登录 Feedly")?;
                    let db = self.db();
                    let user = db.account()?;
                    feedly::sync(db.clone(), session.clone()).await?;
                    feedly::subscription(
                        session.clone(),
                        user,
                        feed.key.clone(),
                        feed.folder.clone(),
                        false,
                    )
                    .await?;
                    let removed = db.remove_remote(&feed.key, &feed.folder)?;
                    self.choose(Filter::Account(true));
                    feedly::sync(db, session)
                        .await
                        .context("移除请求已提交，刷新失败")?;
                    Ok(if removed {
                        "已从 Feedly 文件夹移除"
                    } else {
                        "已提交移除请求，本地仍有变更，已保留缓存"
                    }
                    .into())
                });
            }
            Ok(())
        })
    }
    pub fn remove(self, key: Option<String>) {
        if self.busy.get_untracked() {
            return;
        }
        let title = if key.is_some() {
            "取消订阅并移除此源的本地文章？"
        } else {
            "断开 Feedly 并清除本地 Feedly 文章与待同步更改？"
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
                    self.db().forget()?;
                    self.disconnect()?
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

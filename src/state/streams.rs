// Reading a stream must not block or replace queued read/star changes.
use super::*;
use feedly::{
    sources::Operation,
    web::{Change, Write},
};

impl State {
    // Start at most one initial page per second. A selected feed can take over
    // the WebView stream slot without touching the read/star write slot.
    pub(super) fn prefetch_next(self) -> Result<()> {
        if self.login.get_untracked()
            || self.busy.get_untracked()
            || self.api_downloading.get_untracked()
            || self.stream.with_untracked(Option::is_some)
            || self.write.with_untracked(Option::is_some)
        {
            return Ok(());
        }
        if self.web_ready.get_untracked() && self.verified.get_untracked() {
            if let Some(id) = self.db().next_stream()? {
                self.request_stream(id, false, true)?;
            }
        } else if let Some(session) = self.session.get_untracked()
            && let Some(key) = self.db().next_stream()?
        {
            let account = self.db().account()?;
            self.api_downloading.set(true);
            self.run(async move {
                let agent = session.clone();
                let (user, source) = (account.clone(), key.clone());
                let result =
                    blocking(move || feedly::initial_articles(&agent, &user, &source)).await;
                self.api_downloading.set(false);
                if !self
                    .session
                    .with_untracked(|s| s.as_ref().is_some_and(|s| s.same_session(&session)))
                {
                    return Ok(());
                }
                match result? {
                    Ok(articles) => {
                        self.db().save_initial_articles(&account, &key, &articles)?;
                        self.reload();
                    }
                    Err(error) if error.is::<feedly::AuthRequired>() => {
                        self.session.set(None);
                        return Err(error);
                    }
                    Err(_) => (), // The lease will expire and let this feed retry.
                }
                Ok(())
            });
        }
        Ok(())
    }

    fn selected_stream(self) -> Option<String> {
        match self.filter.get_untracked() {
            Filter::Feed(id) if id.starts_with("feed/") => Some(id),
            Filter::Collection(id) => Some(id),
            _ => None,
        }
    }

    pub(super) fn load_selected(self) {
        self.stream_error.set(None);
        if let Some(id) = self.selected_stream()
            && self.web_open()
            && self.web_ready.get_untracked()
            && self.verified.get_untracked()
        {
            if let Err(e) = self.load_stream(id.clone()) {
                self.stream.set(None);
                self.stream_error.set(Some((id, e.to_string())));
            }
        } else if !self.stream.with_untracked(|job| {
            matches!(
                job.as_ref().map(|j| &j.change),
                Some(Change::Manage {
                    action: Operation::LoadStream { initial: true, .. }
                })
            )
        }) {
            self.stream.set(None);
        }
    }

    pub(super) fn load_stream(self, id: String) -> Result<()> {
        let unread_only = self.scope.get_untracked() == ReadScope::Unread
            && self.selected_stream().as_ref() == Some(&id);
        self.request_stream(id, unread_only, false)
    }

    fn request_stream(self, id: String, unread_only: bool, initial: bool) -> Result<()> {
        anyhow::ensure!(
            self.web_ready.get_untracked() && self.verified.get_untracked(),
            "请先刷新 Feedly"
        );
        anyhow::ensure!(
            self.catalog.with_untracked(
                |c| c.details.contains_key(&id) || c.groups.iter().any(|g| g.id == id)
            ),
            "请刷新 Feedly 订阅列表"
        );
        if self.stream.with_untracked(|job| matches!(job.as_ref().map(|j| &j.change),
            Some(Change::Manage { action: Operation::LoadStream { id: active, unread_only: mode, .. } })
                if *active == id && *mode == unread_only)) {
            return Ok(());
        }
        let change = Change::Manage {
            action: Operation::LoadStream {
                id,
                unread_only,
                initial,
            },
        };
        let ticket = self.ticket.get_untracked() + 1;
        let job = Write {
            ticket,
            generation: self.web_generation.get_untracked(),
            user: self.db().account()?,
            change,
        };
        anyhow::ensure!(job.valid(), "无效的 Feedly 订阅源");
        self.ticket.set(ticket);
        if !initial {
            self.stream_error.set(None);
        }
        self.stream.set(Some(job));
        self.owner.run(move || {
            set_timeout(Duration::from_secs(25), move || {
                self.stream_failed(ticket, 6)
            })
        });
        Ok(())
    }

    pub(super) fn stream_failed(self, ticket: u64, code: u8) {
        let Some(job) = self.stream.get_untracked() else {
            return;
        };
        if job.ticket != ticket {
            return;
        }
        let Change::Manage {
            action: Operation::LoadStream { id, initial, .. },
        } = job.change
        else {
            return;
        };
        self.stream.set(None);
        let msg = match code {
            3 => {
                self.invalidate_page();
                self.web_ready.set(false);
                "请重新登录 Feedly"
            }
            5 => "订阅已变化，请刷新 Feedly",
            6 => "未收到 Feedly 文章，请重试",
            _ => "Feedly 文章加载失败，请重试",
        };
        if !initial || self.selected_stream().as_ref() == Some(&id) {
            self.stream_error.set(Some((id, msg.to_owned())));
        }
    }

    // Only finish when the matching response is parsed and stored. A successful
    // JavaScript call alone does not mean the articles have reached SQLite.
    pub(super) fn received_stream(self, id: &str, page_unread: bool, received_unread: bool) {
        let Some(job) = self.stream.get_untracked() else {
            return;
        };
        let Change::Manage {
            action:
                Operation::LoadStream {
                    id: requested,
                    unread_only,
                    initial,
                },
        } = job.change
        else {
            return;
        };
        if requested != id || page_unread != unread_only {
            return;
        }
        self.stream.set(None);
        let has_unread = self.catalog.with_untracked(|catalog| {
            let group = catalog.groups.iter().find(|g| g.id == id);
            self.feeds.with_untracked(|feeds| {
                feeds.iter().any(|f| {
                    f.remote
                        && f.unread > 0
                        && (f.key == id || group.is_some_and(|g| g.keys.contains(&f.key)))
                })
            })
        });
        if !received_unread && has_unread {
            if !unread_only
                && self
                    .request_stream(requested.clone(), true, initial)
                    .is_ok()
            {
                return;
            }
            if !initial || self.selected_stream().as_deref() == Some(id) {
                self.stream_error.set(Some((
                    requested,
                    "Feedly 有未读计数，但未返回可显示的文章".into(),
                )));
            }
            return;
        }
        if (initial || !unread_only)
            && let Err(err) = self.db().finish_stream(id)
        {
            self.status.set(err.to_string());
        }
    }
}

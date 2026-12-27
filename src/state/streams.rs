// Reading a stream must not block or replace queued read/star changes.
use super::*;
use feedly::{
    sources::Operation,
    web::{Change, Write},
};

impl State {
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
        } else {
            self.stream.set(None);
        }
    }

    pub(super) fn load_stream(self, id: String) -> Result<()> {
        let unread_only = self.scope.get_untracked() == ReadScope::Unread
            && self.selected_stream().as_ref() == Some(&id);
        self.request_stream(id, unread_only)
    }

    fn request_stream(self, id: String, unread_only: bool) -> Result<()> {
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
        let change = Change::Manage {
            action: Operation::LoadStream { id, unread_only },
        };
        if self
            .stream
            .with_untracked(|s| s.as_ref().is_some_and(|j| j.change == change))
        {
            return Ok(());
        }
        let ticket = self.ticket.get_untracked() + 1;
        let job = Write {
            ticket,
            generation: self.web_generation.get_untracked(),
            user: self.db().account()?,
            change,
        };
        anyhow::ensure!(job.valid(), "无效的 Feedly 订阅源");
        self.ticket.set(ticket);
        self.stream_error.set(None);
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
            action: Operation::LoadStream { id, .. },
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
        self.stream_error.set(Some((id, msg.to_owned())));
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
                },
        } = job.change
        else {
            return;
        };
        if requested != id || page_unread != unread_only {
            return;
        }
        self.stream.set(None);
        if received_unread {
            return;
        }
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
        if has_unread {
            if !unread_only && self.request_stream(requested.clone(), true).is_ok() {
                return;
            }
            self.stream_error.set(Some((
                requested,
                "Feedly 有未读计数，但未返回可显示的文章".into(),
            )));
        }
    }
}

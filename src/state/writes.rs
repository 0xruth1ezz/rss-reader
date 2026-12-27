use super::*;
use feedly::web::{Change, Write};

impl State {
    pub fn can_sync(self) -> bool {
        self.connected() || self.web_ready.get_untracked()
    }

    pub(super) fn flush(self) {
        if self.write.with_untracked(Option::is_some) {
            return;
        }
        if let Err(err) = self.try_flush() {
            self.write_error.set(err.to_string());
        }
    }

    fn try_flush(self) -> Result<()> {
        let db = self.db();
        if !db.has_pending()? {
            return Ok(());
        }
        if let Some(session) = self.session.get_untracked() {
            if !self.busy.get_untracked() {
                self.start("", async move {
                    feedly::upload_marks(db, session).await?;
                    Ok(String::new())
                });
            }
        } else if self.verified.get_untracked() && self.web_ready.get_untracked() {
            for (star, value) in feedly::MARKS {
                let ids = db.pending(star, value)?;
                if !ids.is_empty() {
                    self.submit(Change::Mark { star, value, ids })?;
                    break;
                }
            }
        }
        Ok(())
    }

    fn submit(self, change: Change) -> Result<()> {
        anyhow::ensure!(
            self.web_ready.get_untracked() && self.verified.get_untracked(),
            "请先刷新 Feedly"
        );
        anyhow::ensure!(
            self.write.with_untracked(Option::is_none),
            "请等待上一项同步完成"
        );
        let ticket = self.ticket.get_untracked() + 1;
        let job = Write {
            ticket,
            generation: self.web_generation.get_untracked(),
            user: self.db().account()?,
            change,
        };
        anyhow::ensure!(job.valid(), "无法同步此 Feedly 操作");
        self.ticket.set(ticket);
        self.write_error.set(String::new());
        self.write.set(Some(job));
        self.owner.run(move || {
            set_timeout(Duration::from_secs(30), move || {
                self.written(ticket, 6);
            })
        });
        Ok(())
    }

    pub(super) fn web_subscription(self, add: bool, key: String, folder: String) -> Result<()> {
        anyhow::ensure!(!self.db().has_pending()?, "请先同步待处理的文章标记");
        self.submit(Change::Subscription { add, key, folder })
    }

    pub(super) fn written(self, ticket: u64, code: u8) {
        let Some(job) = self.write.get_untracked() else {
            return;
        };
        if job.ticket != ticket || job.generation != self.web_generation.get_untracked() {
            return;
        }
        self.write.set(None);
        if code != 1 {
            let warning = match code {
                3 => {
                    self.web_ready.set(false);
                    self.verified.set(false);
                    "请重新验证 Feedly 账户"
                }
                4 => "Feedly 网页暂不支持此操作，请刷新或使用 API 登录",
                5 => "请检查 Feedly 文件夹是否存在或重名",
                6 => "Feedly 未确认更改，请刷新核对",
                _ => "Feedly 同步失败，请检查网络或账户权限",
            };
            self.write_error.set(warning.to_owned());
            return;
        }
        if let Err(err) = self.confirm(job) {
            self.write_error.set(err.to_string());
            return;
        }
        self.write_error.set(String::new());
        self.flush();
    }

    fn confirm(self, job: Write) -> Result<()> {
        let db = self.db();
        anyhow::ensure!(
            self.verified.get_untracked() && db.account()? == job.user,
            "Feedly 账户已变化"
        );
        match job.change {
            Change::Mark { star, value, ids } => db.ack(star, value, &ids)?,
            Change::Subscription { add, key, folder } => {
                if add {
                    self.begin(false);
                } else {
                    db.remove_remote(&key, &folder)?;
                }
                self.choose(Filter::Account(true));
                self.refresh_web();
            }
        }
        self.reload();
        Ok(())
    }

    pub(super) fn invalidate_page(self) {
        self.verified.set(false);
        if self.write.with_untracked(Option::is_some) {
            self.write.set(None);
            self.write_error
                .set("Feedly 连接中断，请刷新核对".to_owned());
        }
    }

    pub fn import_marks(self) -> Result<()> {
        let user = self.db().account()?;
        let answer=nsh_base::alert_dialog()
            .title("把旧版本中仅保存在这台电脑上的已读、未读和星标同步到 Feedly？这会覆盖对应的云端标记。")
            .cancel("no","取消").action("yes","同步旧标记").show();
        self.run(async move {
            if answer
                .await
                .is_ok_and(|a| a.action.as_deref() == Some("yes"))
                && self.can_sync()
            {
                let db = self.db();
                anyhow::ensure!(db.account()? == user, "Feedly 账户已变化");
                db.import_marks()?;
                self.reload();
                self.flush();
            }
            Ok(())
        });
        Ok(())
    }
}

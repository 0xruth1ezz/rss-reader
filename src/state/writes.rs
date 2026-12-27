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
        anyhow::ensure!(!job.is_stream() && job.valid(), "无法同步此 Feedly 操作");
        self.ticket.set(ticket);
        self.write_error.set(String::new());
        let timeout = if matches!(job.change, Change::Manage { .. }) {
            120
        } else {
            30
        };
        self.write.set(Some(job));
        self.owner.run(move || {
            set_timeout(Duration::from_secs(timeout), move || {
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
                4 => "Feedly 暂不支持此操作，请刷新后重试",
                5 => "请检查 Feedly 文件夹是否存在或重名",
                6 => "Feedly 未确认更改，请刷新核对",
                7 => "订阅已变化或部分完成，请刷新核对后重试",
                8 => "不能使用重复的文件夹名称",
                9 => "此操作需要 Feedly 团队账户或编辑权限",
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
            Change::Manage { action } => match action {
                Operation::Search { .. } | Operation::Similar { .. } => (),
                Operation::Website { .. } | Operation::AiFeed { .. } => {
                    self.status.set("已添加到 Feedly".into())
                }
                Operation::Subscribe { .. } => {
                    self.close_add();
                    self.choose(Filter::Account(true));
                    self.refresh_web();
                }
                Operation::ReadStream { id, as_of, .. } => {
                    db.confirm_stream_read(&id, as_of)?;
                    self.refresh_web();
                }
                Operation::DeleteFolder { id }
                    if self.filter.get_untracked() == Filter::Collection(id.clone()) =>
                {
                    self.choose(Filter::Account(true))
                }
                Operation::Unfollow { keys } if matches!(self.filter.get_untracked(),Filter::Feed(ref f) if keys.contains(f)) => {
                    self.choose(Filter::Account(true))
                }
                _ => (),
            },
            Change::Subscription { add, key, folder } => {
                if add {
                    self.close_add();
                } else {
                    if !self.catalog.with_untracked(|c| {
                        c.groups
                            .iter()
                            .any(|g| g.name != folder && g.keys.contains(&key))
                    }) {
                        db.remove_remote(&key, &folder)?;
                    }
                }
                self.choose(Filter::Account(true));
                self.refresh_web();
            }
        }
        self.reload();
        Ok(())
    }

    pub(super) fn invalidate_page(self) {
        self.stream.set(None);
        self.stream_error.set(None);
        self.tool_result.set(None);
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

use feedly::sources::{ImportFeed, ImportGroup, Operation};
impl State {
    pub fn manage(self, action: Operation) -> Result<()> {
        if let Operation::LoadStream { id, .. } = action {
            return self.load_stream(id);
        }
        let user = self.db().account()?;
        anyhow::ensure!(action.valid(&user), "请检查订阅源、名称或文件夹");
        let generation = self.web_generation.get_untracked();
        let profile = self.web_profile.get_untracked();
        let submit = move |mut action| {
            anyhow::ensure!(
                self.db().account()? == user
                    && self.web_profile.get_untracked() == profile
                    && self.web_generation.get_untracked() == generation,
                "Feedly 页面已变化，请重新操作"
            );
            if let Operation::ReadStream { days, as_of, .. } = &mut action {
                *as_of = chrono::Utc::now().timestamp_millis() - i64::from(*days) * 86_400_000;
            }
            if matches!(
                action,
                Operation::Mutes { .. } | Operation::Newsletter { .. } | Operation::Teams
            ) {
                self.tool_result.set(None);
            }
            if matches!(
                action,
                Operation::Keyword { .. } | Operation::Search { .. } | Operation::Similar { .. }
            ) {
                self.hits.set(None)
            } else {
                anyhow::ensure!(!self.db().has_pending()?, "请先完成阅读标记同步");
            }
            self.status.set(String::new());
            self.submit(Change::Manage { action })
        };
        if let Some(prompt) = action.prompt() {
            let alert = nsh_base::alert_dialog()
                .title(prompt)
                .cancel("no", "取消")
                .action("yes", "确认")
                .show();
            self.run(async move {
                if alert
                    .await
                    .is_ok_and(|a| a.action.as_deref() == Some("yes"))
                {
                    submit(action)?;
                }
                Ok(())
            });
            Ok(())
        } else {
            submit(action)
        }
    }

    pub fn feedly_opml(self, import: bool) {
        let db = self.db();
        let Ok(user) = db.account() else { return };
        let profile = self.web_profile.get_untracked();
        let dialog = file_dialog()
            .filter(FileFilter::new("OPML", ["opml", "xml"]))
            .file_name("Feedly.opml");
        let answer = if import {
            dialog.open_file()
        } else {
            dialog.save_file()
        };
        self.run(async move {
            let Some(path) = answer.await.map_err(anyhow::Error::msg)? else {
                return Ok(());
            };
            anyhow::ensure!(
                db.account()? == user && profile == self.web_profile.get_untracked(),
                "Feedly 账户已变化"
            );
            if import {
                let groups = blocking(move || -> Result<Vec<ImportGroup>> {
                    anyhow::ensure!(
                        std::fs::metadata(&path)?.len() <= 8 * 1024 * 1024,
                        "OPML 文件过大"
                    );
                    let feeds = local::opml(&std::fs::read_to_string(path)?)?;
                    let mut by_name = std::collections::BTreeMap::new();
                    for feed in feeds {
                        let name = if feed.folder.trim().is_empty() {
                            "OPML".to_string()
                        } else {
                            feed.folder
                        };
                        by_name
                            .entry(name)
                            .or_insert_with(std::collections::BTreeMap::new)
                            .insert(format!("feed/{}", feed.key), feed.name);
                    }
                    Ok(by_name
                        .into_iter()
                        .map(|(label, items)| ImportGroup {
                            label,
                            feeds: items
                                .into_iter()
                                .map(|(id, title)| ImportFeed { id, title })
                                .collect(),
                        })
                        .collect())
                })
                .await??;
                anyhow::ensure!(
                    db.account()? == user && profile == self.web_profile.get_untracked(),
                    "Feedly 账户已变化"
                );
                self.manage(Operation::Import { groups })?;
            } else {
                let feeds = db.feeds()?;
                let mut rows = vec![];
                for folder in db.catalog()?.groups {
                    for key in folder.keys {
                        if let Some(f) = feeds.iter().find(|f| f.key == key)
                            && let Some(url) = key
                                .strip_prefix("feed/")
                                .and_then(|s| local::web_url(s).ok())
                        {
                            rows.push(Feed {
                                key: url.into(),
                                name: f.name.clone(),
                                folder: folder.name.clone(),
                                ..Default::default()
                            });
                        }
                    }
                }
                anyhow::ensure!(!rows.is_empty(), "没有可导出的 RSS 订阅源");
                std::fs::write(path, local::export(&rows))?;
                self.status.set("已导出 Feedly 订阅".into());
            }
            Ok(())
        });
    }
}

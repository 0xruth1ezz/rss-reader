use anyhow::{Result, ensure};
use chrono::Local;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Feed {
    pub key: String,
    pub name: String,
    pub folder: String,
    pub remote: bool,
    pub unread: usize,
    #[serde(default)]
    pub collapsed: bool,
    pub error: String,
    pub etag: String,
    pub modified: String,
}
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Article {
    pub id: i64,
    pub guid: String,
    pub source: String,
    pub title: String,
    pub url: String,
    pub byline: String,
    pub body: String,
    pub html: String,
    pub date: i64,
    pub read: bool,
    pub star: bool,
}
#[derive(Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Filter {
    #[default]
    All,
    Today,
    Unread,
    Starred,
    Account(bool),
    Folder(bool, String),
    Collection(String),
    Feed(String),
}
#[derive(Copy, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ReadScope {
    #[default]
    All,
    Unread,
    Read,
}

pub struct Library(pub Connection);

impl Library {
    pub fn open(file: &Path) -> Result<Self> {
        let c = Connection::open(file)?;
        c.execute_batch("PRAGMA foreign_keys=ON;
        PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS pane_widths (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), sidebar INTEGER NOT NULL, stories INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS sidebar_preferences(
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), unread_sources INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS collapsed_folders (
            remote INTEGER NOT NULL, folder TEXT NOT NULL, PRIMARY KEY(remote,folder));
        CREATE TABLE IF NOT EXISTS feeds (
            key TEXT PRIMARY KEY, name TEXT NOT NULL, folder TEXT NOT NULL, remote INTEGER NOT NULL,
            error TEXT DEFAULT '', etag TEXT DEFAULT '', modified TEXT DEFAULT '');
        CREATE TABLE IF NOT EXISTS articles (
            id INTEGER PRIMARY KEY AUTOINCREMENT, feed TEXT NOT NULL REFERENCES feeds(key) ON DELETE CASCADE,
            guid TEXT NOT NULL,title TEXT NOT NULL,url TEXT,byline TEXT,body TEXT,html TEXT,date INTEGER,
            read INTEGER NOT NULL,star INTEGER NOT NULL,dirty_read INTEGER DEFAULT 0,dirty_star INTEGER DEFAULT 0,
            UNIQUE(feed,guid));
        CREATE INDEX IF NOT EXISTS unread_counts ON articles(feed,read);
        CREATE INDEX IF NOT EXISTS by_date ON articles(date DESC);
        CREATE INDEX IF NOT EXISTS pending_read ON articles(read,id,guid) WHERE dirty_read;
        CREATE INDEX IF NOT EXISTS pending_star ON articles(star,id,guid) WHERE dirty_star;
        CREATE TABLE IF NOT EXISTS account (id TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS web_reader (account_id TEXT PRIMARY KEY REFERENCES account(id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS web_session (
            account_id TEXT PRIMARY KEY REFERENCES web_reader(account_id) ON DELETE CASCADE,
            profile TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS web_catalog(
            account_id TEXT PRIMARY KEY REFERENCES web_reader(account_id) ON DELETE CASCADE,
            data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS initial_streams(
            source TEXT PRIMARY KEY REFERENCES feeds(key) ON DELETE CASCADE,
            retry_at INTEGER DEFAULT 0);
        CREATE INDEX IF NOT EXISTS due_streams ON initial_streams(retry_at) WHERE retry_at IS NOT NULL;
        CREATE TABLE IF NOT EXISTS web_counts (
            source TEXT PRIMARY KEY REFERENCES feeds(key) ON DELETE CASCADE, unread INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS web_members(
            folder_id TEXT NOT NULL, source TEXT NOT NULL REFERENCES feeds(key) ON DELETE CASCADE,
            PRIMARY KEY(folder_id,source));
        CREATE INDEX IF NOT EXISTS by_source ON web_members(source);
        CREATE VIEW IF NOT EXISTS active_feeds AS
            SELECT * FROM feeds f WHERE NOT remote OR NOT EXISTS(SELECT 1 FROM web_catalog)
              OR EXISTS(SELECT 1 FROM web_members m WHERE m.source=f.key);
        CREATE TABLE IF NOT EXISTS web_marks (
            id INTEGER PRIMARY KEY REFERENCES articles(id) ON DELETE CASCADE, read INTEGER, star INTEGER);
        CREATE VIEW IF NOT EXISTS displayed AS
            SELECT a.id,feed,guid,title,url,byline,body,date,html,
                coalesce(m.read,a.read) AS read, coalesce(m.star,a.star) AS star
            FROM articles a LEFT JOIN web_marks m ON m.id=a.id AND EXISTS (SELECT 1 FROM web_reader);
        INSERT OR IGNORE INTO initial_streams(source,retry_at)
            SELECT key,NULL FROM active_feeds WHERE remote AND EXISTS(SELECT 1 FROM articles WHERE feed=key);")?;
        Ok(Self(c))
    }
    // The reading pane receives the remainder, including any window resize.
    pub fn widths(&self) -> [u32; 2] {
        self.0
            .query_row(
                "SELECT sidebar,stories FROM pane_widths WHERE singleton=1",
                [],
                |row| Ok([row.get(0)?, row.get(1)?]),
            )
            .ok()
            .filter(|&[left, middle]| Self::valid_widths(left, middle))
            .unwrap_or([228, 338])
    }
    fn valid_widths(left: u32, middle: u32) -> bool {
        (190..=480).contains(&left) && (264..=760).contains(&middle)
    }
    pub fn save_widths(&self, left: u32, middle: u32) -> Result<()> {
        ensure!(Self::valid_widths(left, middle), "栏宽不在可用范围内");
        self.0.execute(
            "INSERT OR REPLACE INTO pane_widths VALUES(1,?,?)",
            params![left, middle],
        )?;
        Ok(())
    }
    pub fn unread_sources(&self) -> bool {
        self.0
            .query_row(
                "SELECT unread_sources FROM sidebar_preferences WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false)
    }
    pub fn save_unread_sources(&self, enabled: bool) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO sidebar_preferences VALUES(1,?)",
            [enabled],
        )?;
        Ok(())
    }
    pub fn toggle_folder(&self, remote: bool, folder: &str) -> Result<()> {
        ensure!(!folder.is_empty(), "请选择文件夹");
        let tx = self.0.unchecked_transaction()?;
        if tx.execute(
            "DELETE FROM collapsed_folders WHERE remote=? AND folder=?",
            params![remote, folder],
        )? == 0
        {
            tx.execute(
                "INSERT INTO collapsed_folders VALUES (?,?)",
                params![remote, folder],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn collapse_groups(&self, collapsed: bool) -> Result<()> {
        let groups = self.catalog()?.groups;
        let tx = self.0.unchecked_transaction()?;
        for group in groups {
            if collapsed {
                tx.execute(
                    "INSERT OR IGNORE INTO collapsed_folders VALUES (1,?)",
                    [&group.id],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM collapsed_folders WHERE remote=1 AND folder=?",
                    [&group.id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    // Only after the page acknowledges the server's stream operation.
    // Leave later offline edits alone, even if they raced the receipt.
    pub fn confirm_stream_read(&self, id: &str, as_of: i64) -> Result<()> {
        ensure!(as_of > 0, "无效的已读时间");
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM web_counts WHERE source IN (SELECT source FROM web_members WHERE folder_id=?1 OR source=?1)",[id])?;
        tx.execute(
            "UPDATE articles SET read=1 WHERE NOT dirty_read AND date<=?1
            AND feed IN (SELECT source FROM web_members WHERE folder_id=?2 OR source=?2)",
            params![as_of / 1000, id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn receive_counts(&self, counts: &[(String, u32)]) -> Result<()> {
        // Preserve counts already adjusted by offline changes until acknowledged.
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM web_counts WHERE NOT EXISTS(SELECT 1 FROM articles WHERE feed=source AND dirty_read)",[])?;
        for (key, count) in counts {
            tx.prepare_cached("INSERT OR IGNORE INTO web_counts SELECT key,?2 FROM active_feeds
                WHERE remote AND key=?1 AND NOT EXISTS(SELECT 1 FROM articles WHERE feed=?1 AND dirty_read)")?
                .execute(params![key,count])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn feeds(&self) -> Result<Vec<Feed>> {
        let mut s = self.0.prepare(
            "SELECT key,name,folder,remote,error,etag,modified,
            coalesce((SELECT unread FROM web_counts WHERE source=key),
                (SELECT count(*) FROM displayed WHERE feed=key AND read=0)),
            EXISTS(SELECT 1 FROM collapsed_folders c WHERE c.remote=feeds.remote AND c.folder=feeds.folder)
            FROM active_feeds AS feeds ORDER BY remote,folder COLLATE NOCASE,name COLLATE NOCASE",
        )?;
        Ok(s.query_map([], |r| {
            Ok(Feed {
                key: r.get(0)?,
                name: r.get(1)?,
                folder: r.get(2)?,
                remote: r.get(3)?,
                error: r.get(4)?,
                etag: r.get(5)?,
                modified: r.get(6)?,
                unread: r.get(7)?,
                collapsed: r.get(8)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub fn add(&self, f: &Feed) -> Result<bool> {
        ensure!(f.remote == f.key.starts_with("feed/"), "订阅源类型不匹配");
        Ok(self.0.execute(
            "INSERT OR IGNORE INTO feeds(key,name,folder,remote) VALUES (?,?,?,?)",
            params![f.key, f.name, f.folder, f.remote],
        )? > 0)
    }
    pub fn edit(&self, key: &str, name: &str, folder: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "订阅名称不能为空");
        ensure!(
            self.0.execute(
                "UPDATE feeds SET name=?, folder=? WHERE key=? AND remote=0",
                [name.trim(), folder.trim(), key]
            )? == 1,
            "找不到本地订阅"
        );
        Ok(())
    }
    pub fn delete(&self, key: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM feeds WHERE remote=0 AND key=?", [key])?;
        Ok(())
    }
    pub fn update(&self, f: &Feed, items: &[Article]) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        if tx.execute(
            "UPDATE feeds SET error='',etag=?,modified=? WHERE key=? AND remote=0",
            params![f.etag, f.modified, f.key],
        )? > 0
        {
            for a in items {
                Self::put(&tx, &f.key, a, false)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn failed(&self, key: &str, error: &str) -> Result<()> {
        self.0.execute(
            "UPDATE feeds SET error=? WHERE key=? AND remote=0",
            [error, key],
        )?;
        Ok(())
    }
    fn put(c: &Connection, key: &str, a: &Article, remote: bool) -> Result<()> {
        ensure!(!a.guid.is_empty(), "文章缺少标识");
        c.prepare_cached(
            "INSERT INTO articles(feed,guid,title,url,byline,body,date,read,star,html)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?11)
            ON CONFLICT(feed,guid) DO UPDATE SET title=?3,url=?4,byline=?5,body=?6,html=?11,
            read=CASE WHEN ?10 AND NOT dirty_read THEN ?8 ELSE read END,
            star=CASE WHEN ?10 AND NOT dirty_star THEN ?9 ELSE star END",
        )?
        .execute(params![
            key, a.guid, a.title, a.url, a.byline, a.body, a.date, a.read, a.star, remote, a.html
        ])?;
        Ok(())
    }
    pub fn list(&self, filter: &Filter, q: &str) -> Result<Vec<Article>> {
        self.list_view(filter, q, &Default::default())
    }
    pub fn list_view(
        &self,
        filter: &Filter,
        q: &str,
        opened: &std::collections::HashSet<i64>,
    ) -> Result<Vec<Article>> {
        let ids;
        let (clause, feed) = match filter {
            Filter::All => ("1", ""),
            Filter::Today => ("date>=?2", ""),
            Filter::Unread if !opened.is_empty() => {
                ids = serde_json::to_string(opened)?;
                (
                    "NOT read OR id IN (SELECT value FROM json_each(?1))",
                    ids.as_str(),
                )
            }
            Filter::Unread => ("NOT read", ""),
            Filter::Starred => ("star", ""),
            Filter::Account(true) => ("remote", ""),
            Filter::Account(false) => ("NOT remote", ""),
            Filter::Folder(remote, name) => (
                if *remote {
                    "remote AND folder=?1"
                } else {
                    "NOT remote AND folder=?1"
                },
                name.as_str(),
            ),
            Filter::Collection(id) => (
                "remote AND feed IN (SELECT source FROM web_members WHERE folder_id=?1)",
                id.as_str(),
            ),
            Filter::Feed(k) => ("feed=?1", k.as_str()),
        };
        let midnight = Local::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .earliest()
            .map(|t| t.timestamp())
            .unwrap_or(0);
        let mut s=self.0.prepare(&format!("SELECT id,name,title,date,read,star,substr(body,1,120)
            FROM displayed JOIN active_feeds ON key=feed WHERE ({clause}) AND
            (?3='' OR instr(lower(title),lower(?3)) OR instr(lower(body),lower(?3)) OR instr(lower(name),lower(?3)))
            ORDER BY date DESC,id DESC"))?;
        Ok(s.query_map(params![feed, midnight, q.trim()], |r| {
            Ok(Article {
                id: r.get(0)?,
                source: r.get(1)?,
                title: r.get(2)?,
                date: r.get(3)?,
                read: r.get(4)?,
                star: r.get(5)?,
                body: r.get(6)?,
                ..Default::default()
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub fn article(&self, id: i64) -> Result<Article> {
        Ok(self.0.query_row("SELECT name,title,url,byline,body,date,read,star,html FROM displayed JOIN feeds ON key=feed WHERE id=?",[id],
            |r|Ok(Article{id,source:r.get(0)?, title:r.get(1)?,url:r.get(2)?,byline:r.get(3)?,body:r.get(4)?,
                date:r.get(5)?,read:r.get(6)?,star:r.get(7)?,html:r.get(8)?,..Default::default()}))?)
    }
    pub fn mark(&self, ids: &[i64], star: bool, value: bool) -> Result<()> {
        let field = if star { "star" } else { "read" };
        let tx = self.0.unchecked_transaction()?;
        // Old releases promised these overrides were private. Only replace a
        // field the user has just changed. Never enqueue the rest on upgrade.
        {
            let mut mark = tx.prepare(&format!(
                "UPDATE articles SET {field}=?1,
                dirty_{field}=(SELECT remote FROM feeds WHERE key=feed)
                WHERE id=?2 AND ({field}<>?1 OR EXISTS(
                  SELECT 1 FROM web_marks WHERE id=?2 AND {field} IS NOT NULL))"
            ))?;
            let mut clear = tx.prepare(&format!("UPDATE web_marks SET {field}=NULL WHERE id=?"))?;
            for id in ids {
                if !star {
                    tx.prepare_cached(
                        "UPDATE web_counts SET unread=max(0,unread+?1)
                        WHERE source=(SELECT feed FROM displayed WHERE id=?2 AND read<>?3)",
                    )?
                    .execute(params![
                        if value { -1 } else { 1 },
                        id,
                        value
                    ])?;
                }
                mark.execute(params![value, id])?;
                clear.execute([id])?;
            }
        }
        tx.execute(
            "DELETE FROM web_marks WHERE read IS NULL AND star IS NULL",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn legacy_marks(&self) -> Result<bool> {
        Ok(self
            .0
            .query_row("SELECT EXISTS(SELECT 1 FROM web_marks)", [], |row| {
                row.get(0)
            })?)
    }
    pub fn import_marks(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "UPDATE articles AS a SET
            read=coalesce(m.read,a.read),star=coalesce(m.star,a.star),
            dirty_read=a.dirty_read OR m.read IS NOT NULL,
            dirty_star=a.dirty_star OR m.star IS NOT NULL
            FROM web_marks AS m WHERE m.id=a.id AND EXISTS(
                SELECT 1 FROM feeds WHERE key=a.feed AND remote)",
            [],
        )?;
        tx.execute("DELETE FROM web_marks", [])?;
        tx.commit()?;
        Ok(())
    }
    pub fn has_pending(&self) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM articles WHERE dirty_star) OR EXISTS(SELECT 1 FROM articles WHERE dirty_read)",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn pending(&self, star: bool, value: bool) -> Result<Vec<String>> {
        let field = if star { "star" } else { "read" };
        let mut s = self.0.prepare(&format!(
            "SELECT guid FROM articles WHERE dirty_{field} AND {field}=? ORDER BY id LIMIT 100"
        ))?;
        Ok(s.query_map([value], |r| r.get(0))?
            .collect::<Result<_, _>>()?)
    }
    pub fn ack(&self, star: bool, value: bool, ids: &[String]) -> Result<()> {
        let field = if star { "star" } else { "read" };
        let tx = self.0.unchecked_transaction()?;
        for id in ids {
            tx.prepare_cached(&format!(
                "UPDATE articles SET dirty_{field}=0 WHERE guid=? AND {field}=? AND dirty_{field}"
            ))?
            .execute(params![id, value])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn account(&self) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT id FROM account LIMIT 1", [], |r| r.get(0))?)
    }
    // Only called after explicit confirmation and a successful remote change.
    // Keep the cache if a mark was made while the request was in flight.
    pub fn remove_remote(&self, key: &str, folder: &str) -> Result<bool> {
        Ok(self.0.execute(
            "DELETE FROM feeds WHERE remote=1 AND key=?1 AND folder=?2
        AND NOT EXISTS(SELECT 1 FROM articles WHERE feed=?1 AND (dirty_read OR dirty_star))",
            [key, folder],
        )? == 1)
    }
    pub fn check_account(&self, id: &str) -> Result<()> {
        ensure!(!id.is_empty() && id.len() < 256, "无效的 Feedly 账户");
        let different: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM account WHERE id<>?)",
            [id],
            |r| r.get(0),
        )?;
        ensure!(!different, "Feedly 账户已更换，请先清除旧账户缓存");
        Ok(())
    }
    pub fn sync(&self, id: &str, feeds: &[Feed], articles: &[(String, Article)]) -> Result<()> {
        self.store_remote(id, feeds, articles, false)
    }
    // The reader cache can outlive a session. Only the opaque WebView2 profile name is persisted here.
    pub fn web_profile(&self) -> Result<Option<String>> {
        let profile: Option<String> = self
            .0
            .query_row(
                "SELECT profile FROM web_session JOIN web_reader USING(account_id) LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(profile.filter(|name| crate::feedly::web::valid_profile(name)))
    }

    pub fn forget_profile(&self) -> Result<()> {
        self.0.execute("DELETE FROM web_session", [])?;
        Ok(())
    }

    pub fn catalog(&self) -> Result<crate::feedly::sources::Catalog> {
        let data: Option<String> = self
            .0
            .query_row("SELECT data FROM web_catalog LIMIT 1", [], |r| r.get(0))
            .optional()?;
        let mut catalog: crate::feedly::sources::Catalog = match data {
            Some(text) => serde_json::from_str(&text)?,
            None => return Ok(Default::default()),
        };
        let mut stmt = self
            .0
            .prepare("SELECT folder FROM collapsed_folders WHERE remote=1")?;
        let closed = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<std::collections::HashSet<String>, _>>()?;
        for group in &mut catalog.groups {
            group.collapsed = closed.contains(&group.id)
        }
        Ok(catalog)
    }

    pub fn sync_reader(
        &self,
        profile: &str,
        catalog: Option<&crate::feedly::sources::Catalog>,
        id: &str,
        feeds: &[Feed],
        articles: &[(String, Article)],
    ) -> Result<()> {
        ensure!(
            crate::feedly::web::valid_profile(profile),
            "无效的 Feedly 浏览器配置"
        );
        let tx = self.0.unchecked_transaction()?;
        self.store_remote_in(&tx, id, feeds, articles, true)?;
        if let Some(catalog) = catalog {
            Self::track_streams(&tx, feeds)?;
            tx.execute("DELETE FROM web_members", [])?;
            let mut insert = tx.prepare("INSERT OR IGNORE INTO web_members VALUES(?,?)")?;
            for group in &catalog.groups {
                tx.execute(
                    "UPDATE OR IGNORE collapsed_folders SET folder=?1 WHERE remote=1 AND folder=?2",
                    [&group.id, &group.name],
                )?;
                ensure!(
                    group.id.starts_with(&format!("user/{id}/")),
                    "Feedly 文件夹所属账户不匹配"
                );
                for key in &group.keys {
                    insert.execute([&group.id, key])?;
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO web_catalog VALUES(?,?)",
                params![id, serde_json::to_string(catalog)?],
            )?;
        }
        tx.execute("INSERT INTO web_session VALUES (?1,?2) ON CONFLICT(account_id) DO UPDATE SET profile=excluded.profile WHERE profile<>excluded.profile", params![id,profile])?;
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub fn sync_web(&self, id: &str, feeds: &[Feed], articles: &[(String, Article)]) -> Result<()> {
        self.store_remote(id, feeds, articles, true)
    }
    fn store_remote(
        &self,
        id: &str,
        feeds: &[Feed],
        articles: &[(String, Article)],
        web: bool,
    ) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.store_remote_in(&tx, id, feeds, articles, web)?;
        tx.commit()?;
        Ok(())
    }

    fn store_remote_in(
        &self,
        tx: &Connection,
        id: &str,
        feeds: &[Feed],
        articles: &[(String, Article)],
        web: bool,
    ) -> Result<()> {
        self.check_account(id)?;
        tx.execute("INSERT OR IGNORE INTO account VALUES (?)", [id])?;
        if web {
            tx.execute("INSERT OR IGNORE INTO web_reader VALUES (?)", [id])?;
        } else {
            tx.execute("DELETE FROM web_reader", [])?;
            tx.execute("DELETE FROM web_counts", [])?;
            tx.execute("DELETE FROM web_members", [])?;
        }
        for f in feeds {
            ensure!(
                f.remote && f.key.starts_with("feed/"),
                "Feedly 订阅格式错误"
            );
            tx.execute(
                "INSERT INTO feeds(key,name,folder,remote) VALUES (?,?,?,1)
                ON CONFLICT(key) DO UPDATE SET name=excluded.name,folder=excluded.folder",
                params![f.key, f.name, f.folder],
            )?;
        }
        if !web {
            Self::track_streams(tx, feeds)?;
        }
        for (key, a) in articles {
            if feeds.iter().any(|f| &f.key == key) {
                Self::put(tx, key, a, true)?;
            }
        }
        Ok(())
    }
    // Reconcile only authoritative subscription lists. A feed can belong to several folders.
    // NULL marks a completed initial load, even for a legitimately empty feed.
    fn track_streams(tx: &Connection, feeds: &[Feed]) -> Result<()> {
        let keys = serde_json::to_string(&feeds.iter().map(|f| &f.key).collect::<Vec<_>>())?;
        tx.execute(
            "DELETE FROM initial_streams WHERE source NOT IN (SELECT value FROM json_each(?1))",
            [&keys],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO initial_streams(source) SELECT value FROM json_each(?1)",
            [&keys],
        )?;
        Ok(())
    }

    pub fn next_stream(&self) -> Result<Option<String>> {
        // Don't acquire a write lock on idle ticks.
        if !self
            .0
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM initial_streams WHERE retry_at <= unixepoch())",
            )?
            .query_row([], |row| row.get::<_, bool>(0))?
        {
            return Ok(None);
        }
        // A short lease lets the rest of the queue advance after a failure or interruption.
        Ok(self
            .0
            .query_row(
                "UPDATE initial_streams SET retry_at=unixepoch()+120 WHERE source=(
                SELECT source FROM initial_streams WHERE retry_at <= unixepoch()
                ORDER BY retry_at,rowid LIMIT 1
             ) RETURNING source",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn finish_stream(&self, key: &str) -> Result<()> {
        self.0.execute(
            "UPDATE initial_streams SET retry_at=NULL WHERE source=?1 AND retry_at IS NOT NULL",
            [key],
        )?;
        Ok(())
    }

    pub fn save_initial_articles(
        &self,
        account: &str,
        key: &str,
        articles: &[Article],
    ) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.check_account(account)?;
        if tx.execute(
            "UPDATE initial_streams SET retry_at=NULL WHERE source=?1 AND retry_at IS NOT NULL",
            [key],
        )? > 0
        {
            for article in articles {
                Self::put(&tx, key, article, true)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM feeds WHERE remote=1", [])?;
        tx.execute("DELETE FROM collapsed_folders WHERE remote=1", [])?;
        tx.execute("DELETE FROM account", [])?;
        tx.commit()?;
        Ok(())
    }
}

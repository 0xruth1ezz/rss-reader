//! The only transport for Feedly data is a native HTTP agent. No browser, JS,
//! SQLite handle or UI event is needed to send a request.
use crate::{
    db::{Article, Feed, Library},
    local,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use nsh_core::prelude::blocking;
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc, time::Duration};
use url::Url;

#[cfg(windows)]
pub mod login;
#[cfg(test)]
mod tests;

pub const LOGIN_COMPONENT: &str = "reader/FeedlySignIn";

/// This is deliberately separate from the HTTP agents used for local feeds.
/// No Debug, serialization, arbitrary URL or access to the cookie jar from UI.
#[derive(Clone)]
pub struct Session(ureq::Agent);

#[derive(Debug)]
pub struct AuthRequired(pub &'static str);
impl std::fmt::Display for AuthRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for AuthRequired {}

/// Exact sign-in origin, including scheme and port. Identity provider pages
/// may be displayed during sign-in but cannot complete the handoff.
pub fn at_feedly(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("feedly.com")
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

fn in_api_scope(domain: &str, path: &str, secure: bool) -> bool {
    secure && matches!(domain, "feedly.com" | ".feedly.com") && matches!(path, "/" | "/v3" | "/v3/")
}

// Do not transfer browser-only state (including anti-bot cookies) to the
// native client. A UI login marker does not establish the API user's identity.
#[derive(Default)]
struct LoginCheck {
    seen: bool,
    marker: bool,
    candidate: bool,
    rejected_scope: bool,
}

impl LoginCheck {
    fn consider(&mut self, name: &str, domain: &str, path: &str, secure: bool) -> bool {
        self.seen = true;
        if !matches!(domain, "feedly.com" | ".feedly.com") {
            self.rejected_scope = true;
            return false;
        }
        if name == "feedly.authed" {
            self.marker = true;
            return false;
        }
        if matches!(name, "g_state" | "cf_clearance")
            || ["intercom-", "mp_", "__cf", "_cf", "_ga", "_gcl_"]
                .iter()
                .any(|p| name.starts_with(p))
        {
            return false;
        }
        if !in_api_scope(domain, path, secure) {
            self.rejected_scope = true;
            return false;
        }
        self.candidate = true;
        true
    }

    fn failure(&self) -> &'static str {
        if !self.seen {
            "WebView2 未返回适用于 Feedly API 的 Cookie。可取消并导入 OPML。"
        } else if self.candidate {
            "Feedly 会话已过期或格式不受支持，未发出同步请求。"
        } else if self.rejected_scope {
            "没有符合 Feedly API 域名、路径和安全要求的会话，未发出同步请求。"
        } else if self.marker {
            "已检测到网页登录标记，但缺少 API 授权。可导入 OPML 在本地阅读。"
        } else {
            "只检测到浏览器辅助数据。请先完成 Feedly 登录。"
        }
    }
}

enum Request<'a> {
    Profile,
    Collections,
    Articles { user: &'a str, next: &'a str },
    Mark { action: &'a str, ids: &'a [String] },
    CreateFolder(&'a str),
    Subscribe { folder: &'a str, key: &'a str },
    Unsubscribe { folder: &'a str, key: &'a str },
}
impl Request<'_> {
    fn url(&self) -> Result<Url> {
        let mut url = Url::parse("https://feedly.com/v3/")?;
        match self {
            Self::Profile => url.set_path("/v3/profile"),
            Self::Collections | Self::CreateFolder(_) => url.set_path("/v3/collections"),
            Self::Mark { .. } => url.set_path("/v3/markers"),
            Self::Articles { user, next } => {
                url.set_path("/v3/streams/contents");
                let mut q = url.query_pairs_mut();
                q.append_pair("streamId", &format!("user/{user}/category/global.all"))
                    .append_pair("count", "25")
                    .append_pair("unreadOnly", "false");
                if !next.is_empty() {
                    q.append_pair("continuation", next);
                }
            }
            Self::Subscribe { folder, .. } | Self::Unsubscribe { folder, .. } => {
                ensure!(!matches!(*folder, "" | "." | ".."), "无效的 Feedly 文件夹");
                let mut path = url.path_segments_mut().unwrap();
                path.pop_if_empty()
                    .push("collections")
                    .push(folder)
                    .push("feeds");
                if matches!(self, Self::Unsubscribe { .. }) {
                    path.push(".mdelete");
                }
            }
        }
        Ok(url)
    }
}
impl Session {
    fn fresh() -> Self {
        let builder = ureq::Agent::config_builder();
        // Tests use an in-memory server even on hosts with HTTP_PROXY set.
        #[cfg(test)]
        let builder = builder.proxy(None);
        Self(
            builder
                .timeout_global(Some(Duration::from_secs(20)))
                .https_only(true)
                .max_redirects(0)
                .http_status_as_error(false)
                .user_agent("NetNewsWire-Windows/0.2")
                .build()
                .into(),
        )
    }

    // Only accept cookies applicable to all of this client's API paths. The
    // new jar is host-only, secure and never persisted, even for a long-lived
    // browser cookie. Never extend a server-supplied lifetime.
    fn accept(&self, name: &str, value: &str, max_age: Option<i64>) -> bool {
        if name.is_empty()
            || name.contains(['=', ';', '\r', '\n'])
            || value.contains([';', '\r', '\n'])
            || max_age.is_some_and(|n| n <= 0)
        {
            return false;
        }
        let uri = ureq::http::Uri::from_static("https://feedly.com/v3/");
        let mut scoped = format!("{name}={value}; Path=/v3/; Secure; HttpOnly");
        if let Some(age) = max_age {
            scoped += &format!("; Max-Age={age}");
        }
        let Ok(cookie) = ureq::Cookie::parse(scoped, &uri) else {
            return false;
        };
        self.0.cookie_jar_lock().insert(cookie, &uri).is_ok()
    }

    fn request(&self, req: Request<'_>) -> Result<Value> {
        let url = req.url()?;
        ensure!(
            at_feedly(url.as_str()) && url.path().starts_with("/v3/"),
            "无效的 Feedly 地址"
        );
        let endpoint = url.as_str();
        let write = matches!(
            req,
            Request::Mark { .. } | Request::Subscribe { .. } | Request::Unsubscribe { .. }
        );
        let response = match req {
            Request::Profile | Request::Collections | Request::Articles { .. } => self
                .0
                .get(endpoint)
                .header("Accept", "application/json")
                .call(),
            _ => {
                let (builder, payload) = match req {
                    Request::Mark { action, ids } => (
                        self.0.post(endpoint),
                        json!({"action":action,"type":"entries","entryIds":ids}),
                    ),
                    Request::CreateFolder(label) => (self.0.post(endpoint), json!({"label":label})),
                    Request::Subscribe { key, .. } => (self.0.put(endpoint), json!({"id":key})),
                    Request::Unsubscribe { key, .. } => (
                        self.0.delete(endpoint).force_send_body(),
                        json!([{"id":key}]),
                    ),
                    _ => unreachable!(),
                };
                builder
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json")
                    .send(payload.to_string())
            }
        };
        let mut response = response.map_err(|_| anyhow!("连接 Feedly 失败，请检查网络后重试"))?;
        let code = response.status().as_u16();
        if code == 401 {
            // Interpret only the documented error, never relay a response body
            // or an authentication challenge to the UI or logs.
            if let Ok(body) = response
                .body_mut()
                .with_config()
                .limit(16 * 1024)
                .read_to_vec()
                && let Ok(data) = serde_json::from_slice::<Value>(&body)
            {
                check_token_requirement(&data)?;
            }
        }
        check_status(code)?;
        if write && code == 204 {
            return Ok(Value::Null);
        }
        let ty = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        ensure!(
            ty.to_ascii_lowercase().contains("json"),
            AuthRequired("Feedly 未返回 API 数据，请重新登录或检查账户接口权限")
        );
        let bytes = response
            .body_mut()
            .with_config()
            .limit(12 * 1024 * 1024)
            .read_to_vec()
            .map_err(|_| anyhow!("Feedly 响应过大或未完整接收"))?;
        let data: Value = serde_json::from_slice(&bytes).context("Feedly 响应不是有效 JSON")?;
        if let Some(code) = data.get("errorCode") {
            let err = code
                .as_u64()
                .or_else(|| code.as_str()?.parse().ok())
                .context("Feedly 未确认操作")?;
            if err == 401 {
                check_token_requirement(&data)?;
            }
            if matches!(err, 401 | 403) {
                check_status(err as u16)?
            }
            bail!("Feedly 拒绝了操作，错误码 {err}")
        }
        ensure!(
            data.get("error").is_none() && data["success"] != false && data != false,
            "Feedly 未确认操作"
        );
        Ok(data)
    }
}

fn check_token_requirement(data: &Value) -> Result<()> {
    if data["errorMessage"].as_str().is_some_and(|s| {
        s.trim()
            .eq_ignore_ascii_case("must provide authorization token")
    }) {
        return Err(AuthRequired(
            "Feedly API 要求授权令牌（401），仅靠网页 Cookie 无法同步。可导入 OPML 在本地阅读。",
        )
        .into());
    }
    Ok(())
}

fn check_status(status: u16) -> Result<()> {
    match status {
        200..=299 => Ok(()),
        300..=399 => Err(AuthRequired("Feedly API 返回重定向，已停止同步。").into()),
        401 => Err(AuthRequired("Feedly API 未接受当前会话（401）。本地数据已保留。").into()),
        403 => Err(AuthRequired("Feedly 拒绝访问（403），请检查账户的 API 权限").into()),
        429 => bail!("Feedly 请求过多，请稍后重试"),
        _ => bail!("Feedly 请求失败（HTTP {status}）"),
    }
}

fn profile(api: &Session) -> Result<String> {
    let data = api.request(Request::Profile)?;
    data["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() < 256)
        .map(str::to_owned)
        .ok_or_else(|| AuthRequired("未能验证 Feedly 账户，请重新登录").into())
}
fn verify(api: &Session, expected: &str) -> Result<()> {
    ensure!(
        profile(api)? == expected,
        AuthRequired("Feedly 账户发生变化，已停止同步")
    );
    Ok(())
}

struct Snapshot {
    feeds: Vec<Feed>,
    entries: Vec<(String, Article)>,
}

fn download(api: &Session, id: &str) -> Result<Snapshot> {
    let data = api.request(Request::Collections)?;
    let mut feeds = vec![];
    let mut keys = HashSet::new();
    for folder in data.as_array().context("Feedly 订阅信息不完整")? {
        for source in folder["feeds"]
            .as_array()
            .context("Feedly 文件夹信息不完整")?
        {
            let key = source["id"].as_str().context("无效订阅")?;
            if !key.starts_with("feed/") || !keys.insert(key) {
                continue;
            }
            feeds.push(Feed {
                remote: true,
                key: key.into(),
                name: source["title"].as_str().unwrap_or(key).into(),
                folder: folder["label"].as_str().unwrap_or_default().into(),
                ..Default::default()
            });
        }
    }
    let mut entries = Vec::new();
    let mut next = String::new();
    for _ in 0..4 {
        let page = api.request(Request::Articles {
            user: id,
            next: &next,
        })?;
        for item in page["items"].as_array().context("Feedly 文章信息不完整")? {
            let key = item["origin"]["streamId"].as_str().unwrap_or_default();
            if !keys.contains(key) {
                continue;
            }
            let link = item["alternate"][0]["href"]
                .as_str()
                .or_else(|| item["canonicalUrl"].as_str())
                .and_then(|s| local::web_url(s).ok())
                .map(String::from)
                .unwrap_or_default();
            let raw = item["content"]["content"]
                .as_str()
                .or_else(|| item["summary"]["content"].as_str())
                .unwrap_or_default();
            let raw = &raw[..raw.floor_char_boundary(96_000.min(raw.len()))];
            let guid = item["id"].as_str().context("文章没有标识符")?;
            entries.push((
                key.to_string(),
                Article {
                    guid: guid.to_owned(),
                    title: local::plain(item["title"].as_str().unwrap_or("无标题")),
                    body: local::plain(raw),
                    html: local::document(raw, &link),
                    url: link,
                    byline: item["author"].as_str().unwrap_or_default().into(),
                    date: item["published"]
                        .as_i64()
                        .or_else(|| item["crawled"].as_i64())
                        .unwrap_or_default()
                        / 1000,
                    read: !item["unread"].as_bool().context("缺少已读状态")?,
                    star: item["tags"].as_array().is_some_and(|tags| {
                        tags.iter().any(|tag| {
                            tag["id"]
                                .as_str()
                                .is_some_and(|s| s.ends_with("/tag/global.saved"))
                        })
                    }),
                    ..Default::default()
                },
            ));
            if entries.len() >= 100 {
                break;
            }
        }
        next = page["continuation"].as_str().unwrap_or_default().to_owned();
        if entries.len() >= 100 || next.is_empty() {
            break;
        }
    }
    verify(api, id)?;
    Ok(Snapshot { feeds, entries })
}

pub async fn sync(db: Rc<Library>, session: Session) -> Result<usize> {
    let agent = session.clone();
    let id = blocking(move || profile(&agent)).await??;
    db.check_account(&id)
        .map_err(|_| AuthRequired("当前登录与本地 Feedly 账户不符，请切回原账户或先清除旧缓存"))?;
    let agent = session.clone();
    let expected = id.clone();
    let snap = blocking(move || download(&agent, &expected)).await??;
    db.sync(&id, &snap.feeds, &snap.entries)?;
    for (star, value, action) in [
        (false, true, "markAsRead"),
        (false, false, "keepUnread"),
        (true, true, "markAsSaved"),
        (true, false, "markAsUnsaved"),
    ] {
        loop {
            let ids = db.pending(star, value)?;
            if ids.is_empty() {
                break;
            }
            let agent = session.clone();
            let expected = id.clone();
            let ids = blocking(move || -> Result<_> {
                verify(&agent, &expected)?;
                agent.request(Request::Mark { action, ids: &ids })?;
                Ok(ids)
            })
            .await??;
            db.ack(star, value, &ids)?;
        }
    }
    Ok(snap.entries.len())
}

// Resolve a collection by label on the verified account. Never send an ID
// supplied by a different account, or guess between ambiguous labels.
pub async fn subscription(
    session: Session,
    user: String,
    key: String,
    folder: String,
    add: bool,
) -> Result<()> {
    blocking(move || -> Result<()> {
        verify(&session, &user)?;
        let folders = session.request(Request::Collections)?;
        let mut matches = folders
            .as_array()
            .context("无效文件夹列表")?
            .iter()
            .filter(|f| f["label"].as_str() == Some(&folder));
        let existing = matches.next();
        ensure!(matches.next().is_none(), "存在同名文件夹，操作已取消");
        let created;
        let collection = if let Some(f) = existing {
            f
        } else {
            ensure!(add, "所选文件夹已移除，请刷新");
            verify(&session, &user)?;
            created = session.request(Request::CreateFolder(&folder))?;
            if created.is_array() {
                &created[0]
            } else {
                &created
            }
        };
        let folder = collection["id"].as_str().context("未能取得文件夹 ID")?;
        verify(&session, &user)?;
        session.request(if add {
            Request::Subscribe { folder, key: &key }
        } else {
            Request::Unsubscribe { folder, key: &key }
        })?;
        Ok(())
    })
    .await?
}

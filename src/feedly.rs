//! API mode uses native HTTP. Web mode delegates account operations to Feedly in WebView2.
use crate::{
    db::{Article, Feed, Library},
    local,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use nsh_core::prelude::blocking;
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc};
use url::Url;

#[cfg(windows)]
pub mod login;
#[cfg(test)]
pub(crate) mod tests;

mod oauth;
mod session;
pub mod sources;
pub mod web;
use session::Response;
pub use session::Session;

#[cfg(windows)]
pub const WEB_COMPONENT: &str = "reader/FeedlyWeb";
#[cfg(windows)]
pub const LOGIN_COMPONENT: &str = "reader/FeedlySignIn";

pub fn registration_available() -> bool {
    oauth::Registration::configured().is_ok()
}

#[cfg(windows)]
pub(crate) fn redeem(grant: oauth::Grant) -> Result<Session> {
    grant.redeem(Session::agent())
}

#[derive(Debug)]
pub struct AuthRequired(pub &'static str);
impl std::fmt::Display for AuthRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for AuthRequired {}

fn at_api(u: &Url) -> bool {
    u.scheme() == "https"
        && u.host_str() == Some("api.feedly.com")
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.path().starts_with("/v3/")
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Profile,
    Collections,
    Articles {
        stream: &'a str,
        next: &'a str,
    },
    Mark {
        action: &'a str,
        ids: &'a [String],
    },
    Saved {
        user: &'a str,
        ids: &'a [String],
        save: bool,
    },
    CreateFolder(&'a str),
    Subscribe {
        folder: &'a str,
        key: &'a str,
    },
    Unsubscribe {
        folder: &'a str,
        key: &'a str,
    },
}
impl Request<'_> {
    fn url(&self) -> Result<Url> {
        let mut url = Url::parse("https://api.feedly.com/v3/")?;
        match self {
            Self::Profile => url.set_path("/v3/profile"),
            Self::Collections | Self::CreateFolder(_) => url.set_path("/v3/collections"),
            Self::Mark { .. } => url.set_path("/v3/markers"),
            Self::Saved { user, ids, save } => {
                ensure!(!ids.is_empty(), "缺少文章 ID");
                let mut path = url.path_segments_mut().unwrap();
                path.pop_if_empty()
                    .push("tags")
                    .push(&format!("user/{user}/tag/global.saved"));
                if !save {
                    ensure!(
                        ids.iter()
                            .all(|s| !s.is_empty() && !s.contains(',') && s != "." && s != ".."),
                        "无效文章 ID"
                    );
                    path.push(&ids.join(","));
                }
            }
            Self::Articles { stream, next } => {
                url.set_path("/v3/streams/contents");
                let mut q = url.query_pairs_mut();
                q.append_pair("streamId", stream)
                    .append_pair(
                        "count",
                        if stream.starts_with("feed/") {
                            "100"
                        } else {
                            "25"
                        },
                    )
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
fn send_api(http: &ureq::Agent, req: Request<'_>, token: &str) -> Result<Response> {
    let url = req.url()?;
    ensure!(at_api(&url), "无效的 Feedly 地址");
    let mut bearer = ureq::http::HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| AuthRequired("Feedly 访问令牌格式无效"))?;
    bearer.set_sensitive(true);
    let endpoint = url.as_str();
    let write = matches!(
        req,
        Request::Mark { .. }
            | Request::Saved { .. }
            | Request::Subscribe { .. }
            | Request::Unsubscribe { .. }
    );
    let response = match req {
        Request::Profile | Request::Collections | Request::Articles { .. } => http
            .get(endpoint)
            .header("Authorization", bearer)
            .header("Accept", "application/json")
            .call(),
        Request::Saved { save: false, .. } => http
            .delete(endpoint)
            .header("Authorization", bearer)
            .header("Accept", "application/json")
            .call(),
        _ => {
            let (builder, payload) = match req {
                Request::Mark { action, ids } => (
                    http.post(endpoint),
                    json!({"action":action,"type":"entries","entryIds":ids}),
                ),
                Request::Saved { ids, .. } => (http.put(endpoint), json!({"entryIds":ids})),
                Request::CreateFolder(label) => (http.post(endpoint), json!({"label":label})),
                Request::Subscribe { key, .. } => (http.put(endpoint), json!({"id":key})),
                Request::Unsubscribe { key, .. } => {
                    (http.delete(endpoint).force_send_body(), json!([{"id":key}]))
                }
                _ => unreachable!(),
            };
            builder
                .header("Authorization", bearer)
                .header("Content-Type", "application/json")
                .header("Accept", "application/json")
                .send(payload.to_string())
        }
    };
    let mut response = response.map_err(|_| anyhow!("连接 Feedly 失败，请检查网络后重试"))?;
    let code = response.status().as_u16();
    if code == 401 {
        return Ok(Response::Unauthorized);
    }
    check_status(code)?;
    if write && code == 204 {
        return Ok(Response::Data(Value::Null));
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
            return Ok(Response::Unauthorized);
        }
        if err == 403 {
            check_status(err as u16)?
        }
        bail!("Feedly 拒绝了操作，错误码 {err}")
    }
    ensure!(
        data.get("error").is_none() && data["success"] != false && data != false,
        "Feedly 未确认操作"
    );
    Ok(Response::Data(data))
}

fn check_status(status: u16) -> Result<()> {
    match status {
        200..=299 => Ok(()),
        300..=399 => Err(AuthRequired("Feedly API 返回重定向，已停止同步。").into()),
        401 => Err(AuthRequired("Feedly API 未接受当前会话（401）。本地数据已保留。").into()),
        403 => bail!("Feedly 拒绝访问（403），请检查账户的 API 权限"),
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

fn parse_collections(data: &Value) -> Result<Vec<Feed>> {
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
    Ok(feeds)
}

fn parse_article(key: &str, item: &Value) -> Result<(String, Article)> {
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
    Ok((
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
    ))
}

fn download(api: &Session, id: &str) -> Result<Snapshot> {
    let data = api.request(Request::Collections)?;
    let feeds = parse_collections(&data)?;
    let keys: HashSet<_> = feeds.iter().map(|f| f.key.as_str()).collect();
    let mut entries = Vec::new();
    let mut next = String::new();
    for _ in 0..4 {
        let page = api.request(Request::Articles {
            stream: &format!("user/{id}/category/global.all"),
            next: &next,
        })?;
        for item in page["items"].as_array().context("Feedly 文章信息不完整")? {
            let key = item["origin"]["streamId"].as_str().unwrap_or_default();
            if !keys.contains(key) {
                continue;
            }
            entries.push(parse_article(key, item)?);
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

pub fn initial_articles(api: &Session, user: &str, key: &str) -> Result<Vec<Article>> {
    ensure!(key.starts_with("feed/"), "无效的订阅源");
    verify(api, user)?;
    let page = api.request(Request::Articles {
        stream: key,
        next: "",
    })?;
    ensure!(
        page["id"].as_str().is_none_or(|id| id == key),
        "订阅源不匹配"
    );
    let items = page["items"].as_array().context("缺少文章列表")?;
    let articles: Vec<_> = items
        .iter()
        .take(100)
        .filter(|item| item["origin"]["streamId"].as_str().is_none_or(|s| s == key))
        .filter_map(|item| parse_article(key, item).ok().map(|(_, article)| article))
        .filter(|article| !article.guid.is_empty())
        .collect();
    ensure!(items.is_empty() || !articles.is_empty(), "未收到有效文章");
    Ok(articles)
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
    upload_marks(db, session).await?;
    Ok(snap.entries.len())
}

pub const MARKS: [(bool, bool); 4] = [(false, true), (false, false), (true, true), (true, false)];
pub async fn upload_marks(db: Rc<Library>, session: Session) -> Result<()> {
    let id = db.account()?;
    for (star, value) in MARKS {
        loop {
            let ids = db.pending(star, value)?;
            if ids.is_empty() {
                break;
            }
            let agent = session.clone();
            let expected = id.clone();
            let ids = blocking(move || -> Result<_> {
                verify(&agent, &expected)?;
                agent.request(if star {
                    Request::Saved {
                        user: &expected,
                        ids: &ids,
                        save: value,
                    }
                } else {
                    Request::Mark {
                        action: if value { "markAsRead" } else { "keepUnread" },
                        ids: &ids,
                    }
                })?;
                Ok(ids)
            })
            .await??;
            db.ack(star, value, &ids)?;
        }
    }
    Ok(())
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

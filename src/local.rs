use crate::db::{Article, Feed};
use anyhow::{Context, Result, bail, ensure};
use std::{sync::LazyLock, time::Duration};
use ureq::ResponseExt;
use url::Url;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("NetNewsWire-Windows/0.1")
        .build()
        .into()
});

pub fn web_url(s: &str) -> Result<Url> {
    let mut url = Url::parse(s.trim()).context("请输入完整的网址")?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        "只支持不含登录信息的 HTTP 或 HTTPS 链接"
    );
    url.set_fragment(None);
    Ok(url)
}
pub fn plain(html: &str) -> String {
    if !html.contains(['<', '&']) {
        return html.trim().to_owned();
    }
    html2text::config::plain_no_decorate()
        .link_footnotes(false)
        .string_from_read(html.as_bytes(), 4096)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub fn parse(url: &str, bytes: &[u8]) -> Result<(String, Vec<Article>)> {
    let feed = feed_rs::parser::Builder::new()
        .base_uri(Some(url))
        .build()
        .parse(bytes)?;
    let name = feed
        .title
        .map(|t| plain(&t.content))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.into());
    let now = chrono::Utc::now().timestamp();
    let articles = feed
        .entries
        .into_iter()
        .take(1000)
        .map(|e| {
            let url = e
                .links
                .iter()
                .filter(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
                .find_map(|l| web_url(&l.href).ok())
                .map(String::from)
                .unwrap_or_default();
            let raw = e
                .content
                .and_then(|c| c.body)
                .filter(|s| !s.is_empty())
                .or_else(|| e.summary.map(|s| s.content))
                .unwrap_or_default();
            let body = plain(&raw);
            let title = e
                .title
                .map(|t| plain(&t.content))
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| body.chars().take(55).collect());
            Article {
                guid: e.id,
                title: if title.is_empty() {
                    "无标题".into()
                } else {
                    title
                },
                html: document(&raw, &url),
                url,
                body,
                byline: e
                    .authors
                    .into_iter()
                    .map(|a| a.name)
                    .collect::<Vec<_>>()
                    .join(", "),
                date: e
                    .published
                    .or(e.updated)
                    .map(|d| d.timestamp())
                    .unwrap_or(now),
                ..Default::default()
            }
        })
        .collect();
    Ok((name, articles))
}

fn discover(url: &str, bytes: &[u8]) -> Option<Url> {
    let doc = scraper::Html::parse_document(&String::from_utf8_lossy(bytes));
    let selector = scraper::Selector::parse("link[rel~=alternate][href][type]").ok()?;
    let base = web_url(url).ok()?;
    doc.select(&selector).find_map(|link| {
        let mime = link.attr("type")?.to_ascii_lowercase();
        if !matches!(
            mime.as_str(),
            "application/rss+xml" | "application/atom+xml" | "application/feed+json"
        ) {
            return None;
        }
        web_url(base.join(link.attr("href")?).ok()?.as_str()).ok()
    })
}

pub fn fetch(mut f: Feed, adding: bool) -> Result<(Feed, Vec<Article>)> {
    let mut allow_discovery = adding;
    loop {
        let mut req = HTTP.get(web_url(&f.key)?.as_str());
        if !f.etag.is_empty() {
            req = req.header("If-None-Match", &f.etag)
        }
        if !f.modified.is_empty() {
            req = req.header("If-Modified-Since", &f.modified)
        }
        let mut res = req.call().context("下载失败")?;
        if res.status() == 304 && !adding {
            return Ok((f, vec![]));
        }
        let base = res.get_uri().to_string();
        let header = |key: &str| {
            res.headers()
                .get(key)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned()
        };
        let (etag, modified) = (header("etag"), header("last-modified"));
        let bytes = res
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()?;
        if let Ok((name, items)) = parse(&base, &bytes) {
            if f.name.is_empty() {
                f.name = name
            }
            f.etag = etag;
            f.modified = modified;
            return Ok((f, items));
        }
        if allow_discovery && let Some(url) = discover(&base, &bytes) {
            f.key = url.into();
            allow_discovery = false;
            continue;
        }
        bail!("未找到可用的 RSS、Atom 或 JSON Feed")
    }
}

pub fn opml(xml: &str) -> Result<Vec<Feed>> {
    ensure!(xml.len() <= MAX_BYTES as usize, "OPML 文件过大");
    let doc = roxmltree::Document::parse(xml)?;
    let mut feeds = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("outline")) {
        let Some(url) = node.attribute("xmlUrl").or(node.attribute("xmlurl")) else {
            continue;
        };
        let Ok(url) = web_url(url) else { continue };
        let name = node
            .attribute("title")
            .or(node.attribute("text"))
            .filter(|s| !s.is_empty())
            .unwrap_or(url.as_str())
            .to_string();
        let folder = node
            .parent_element()
            .filter(|n| n.has_tag_name("outline"))
            .and_then(|n| n.attribute("text").or(n.attribute("title")))
            .unwrap_or_default()
            .to_string();
        feeds.push(Feed {
            key: url.into(),
            name,
            folder,
            ..Default::default()
        });
    }
    ensure!(!feeds.is_empty(), "文件中没有可导入的订阅");
    Ok(feeds)
}
pub fn export(feeds: &[Feed]) -> String {
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\"><head><title>NetNewsWire</title></head><body>\n",
    );
    for f in feeds.iter().filter(|f| !f.remote) {
        if !f.folder.is_empty() {
            out += &format!("<outline text=\"{}\">", esc(&f.folder))
        }
        out += &format!(
            "<outline type=\"rss\" text=\"{}\" xmlUrl=\"{}\"/>",
            esc(&f.name),
            esc(&f.key)
        );
        if !f.folder.is_empty() {
            out += "</outline>"
        }
        out += "\n";
    }
    out + "</body></opml>\n"
}

/// Rebuild a small, passive HTML subset for nsh TextView. In particular,
/// never pass remote image sources, styles or embedded content to the viewer.
pub fn document(raw: &str, base: &str) -> String {
    use scraper::ElementRef;
    fn escape(t: &str) -> String {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    fn children(node: ElementRef<'_>, base: Option<&Url>, out: &mut String, depth: u8) {
        if depth >= 48 {
            return;
        }
        for child in node.children() {
            if let Some(t) = child.value().as_text() {
                out.push_str(&escape(t));
                continue;
            }
            let Some(el) = ElementRef::wrap(child) else {
                continue;
            };
            let tag = el.value().name();
            match tag {
                "script" | "iframe" | "style" | "noscript" | "svg" | "object" | "template"
                | "form" => continue,
                "img" => out.push_str(&escape(el.attr("alt").unwrap_or(""))),
                "hr" | "br" => out.push_str(&format!("<{tag}>")),
                "a" => {
                    let dest = el.attr("href").and_then(|href| {
                        let absolute = Url::options().base_url(base).parse(href).ok()?;
                        web_url(absolute.as_str()).ok()?;
                        Some(escape(absolute.as_str()))
                    });
                    if let Some(url) = &dest {
                        out.push_str(&format!("<a href=\"{url}\">"))
                    }
                    children(el, base, out, depth + 1);
                    if dest.is_some() {
                        out.push_str("</a>")
                    }
                }
                "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "em" | "b" | "strong"
                | "i" | "u" | "s" | "pre" | "code" | "ol" | "ul" | "li" | "blockquote"
                | "table" | "thead" | "tbody" | "tr" | "th" | "td" => {
                    out.push_str(&format!("<{tag}>"));
                    children(el, base, out, depth + 1);
                    out.push_str(&format!("</{tag}>"));
                }
                _ => children(el, base, out, depth + 1),
            }
        }
    }
    if !raw.contains('<') {
        return String::new();
    }
    let doc = scraper::Html::parse_fragment(raw);
    let mut result = String::new();
    children(
        doc.root_element(),
        web_url(base).ok().as_ref(),
        &mut result,
        0,
    );
    result
}

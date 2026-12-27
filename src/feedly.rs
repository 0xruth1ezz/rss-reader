use crate::{
    db::{Article, Feed, Library},
    local,
};
use anyhow::{Context, Result, bail, ensure};
use nsh_core::element::ElementRef;
use serde_json::{Value, json};
use std::rc::Rc;

pub const HOME: &str = "https://feedly.com/i/my";

async fn request(web: ElementRef, args: Value) -> Result<Value> {
    let script = format!("({})({args})", include_str!("feedly.js"));
    let response = web
        .evaluate(script, Default::default())
        .await
        .map_err(|_| anyhow::anyhow!("无法读取 Feedly 响应，请等待登录完成，或使用网页版"))?
        .value;
    if let Some(code) = response["error"].as_str() {
        match code {
            "origin" => bail!("请在下方完成登录，返回 feedly.com 后再同步"),
            "401" | "403" => bail!("Feedly 拒绝了网页会话 ({code})，请重新登录或继续使用网页版"),
            "429" => bail!("Feedly 请求过多，请稍后重试"),
            "account" => bail!("登录账户已更换，已停止同步"),
            _ => bail!("Feedly 接口未接受请求或返回格式不支持，仍可在网页版阅读"),
        }
    }
    Ok(response)
}
async fn user(web: ElementRef) -> Result<String> {
    let p = request(web, json!({"op":"profile"})).await?;
    Ok(p["id"].as_str().context("未登录 Feedly")?.to_owned())
}

pub async fn sync(db: Rc<Library>, web: ElementRef) -> Result<usize> {
    let id = user(web).await?;
    db.check_account(&id)?;
    let data = request(web, json!({"op":"folders"})).await?;
    let mut feeds = Vec::<Feed>::new();
    for f in data["feeds"].as_array().context("订阅信息不完整")? {
        let key = f["key"].as_str().context("无效订阅")?;
        if !key.starts_with("feed/") || feeds.iter().any(|x| x.key == key) {
            continue;
        }
        feeds.push(Feed {
            key: key.to_owned(),
            name: f["name"].as_str().unwrap_or(key).into(),
            folder: f["folder"].as_str().unwrap_or_default().into(),
            remote: true,
            ..Default::default()
        });
    }
    let mut articles = Vec::new();
    let mut next = String::new();
    for _ in 0..10 {
        let data = request(web, json!({"op":"articles","user":id,"next":next})).await?;
        for item in data["items"].as_array().context("文章信息不完整")? {
            let field = |name: &str| item[name].as_str().unwrap_or_default().to_owned();
            articles.push((
                field("feed"),
                Article {
                    guid: field("guid"),
                    title: local::plain(&field("title")),
                    url: local::web_url(&field("url"))
                        .map(String::from)
                        .unwrap_or_default(),
                    date: item["date"].as_i64().unwrap_or_default(),
                    byline: field("byline"),
                    body: local::plain(&field("body")),
                    html: local::document(&field("body"), &field("url")),
                    read: item["read"].as_bool().context("缺少已读状态")?,
                    star: item["star"].as_bool().context("缺少星标状态")?,
                    ..Default::default()
                },
            ));
        }
        next = data["next"].as_str().unwrap_or_default().to_owned();
        if next.is_empty() {
            break;
        }
    }
    ensure!(user(web).await? == id, "账户已切换，未写入");
    articles.retain(|(key, _)| feeds.iter().any(|f| f.key == *key));
    db.sync(&id, &feeds, &articles)?;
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
            let res = request(
                web,
                json!({"op":"mark","user":id,"action":action,"ids":ids}),
            )
            .await?;
            ensure!(res["ok"] == true, "状态同步尚未确认");
            db.ack(star, value, &ids)?;
        }
    }
    Ok(articles.len())
}

//! Only accept an authorization code for this app's registered redirect.
//! No WebView script, browser storage or browser token is used.
use super::{AuthRequired, Session};
use anyhow::{Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use url::Url;
use zeroize::Zeroizing;

const AUTHORIZE: &str = "https://cloud.feedly.com/v3/auth/auth";
const TOKEN: &str = "https://cloud.feedly.com/v3/auth/token";
const SCOPE: &str = "https://cloud.feedly.com/subscriptions";
pub(super) type Secret = Zeroizing<String>;

pub(super) struct Registration {
    client_id: String,
    redirect: Url,
    secret: Option<Secret>,
}

impl Registration {
    pub(super) fn new(client_id: String, redirect: String, secret: Option<String>) -> Result<Self> {
        ensure!(
            !client_id.is_empty()
                && client_id.len() <= 512
                && client_id.bytes().all(|c| c.is_ascii_graphic()),
            "Feedly client_id 无效"
        );
        let uri = Url::parse(&redirect).map_err(|_| anyhow!("Feedly 回调地址无效"))?;
        ensure!(
            uri.username().is_empty()
                && uri.password().is_none()
                && uri.query().is_none()
                && uri.fragment().is_none()
                && uri.as_str() == redirect
                && ((uri.scheme() == "https" && uri.host_str().is_some())
                    || (uri.scheme() == "http"
                        && matches!(uri.host_str(), Some("127.0.0.1" | "[::1]"))
                        && uri.port().is_some())
                    || (uri.scheme() == "io.github.0xruth1ezz.rssreader"
                        && uri.host_str().is_none()
                        && uri.path() == "/oauth/feedly")),
            "请配置此应用注册的回调地址，不含查询参数或片段"
        );
        Ok(Self {
            client_id,
            redirect: uri,
            secret: secret.filter(|s| !s.is_empty()).map(Zeroizing::new),
        })
    }
    pub(super) fn configured() -> Result<Self> {
        Self::new(
            std::env::var("FEEDLY_CLIENT_ID").unwrap_or_default(),
            std::env::var("FEEDLY_REDIRECT_URI").unwrap_or_default(),
            std::env::var("FEEDLY_CLIENT_SECRET").ok(),
        )
    }
    fn exchange(&self, http: &ureq::Agent, mut params: Value) -> Result<Tokens> {
        params["client_id"] = json!(self.client_id);
        if let Some(secret) = &self.secret {
            params["client_secret"] = json!(secret.as_str())
        }
        // Feedly uses JSON with snake_case keys. This request never receives
        // an API bearer and cannot recursively run the 401 retry handler.
        let issued = Instant::now();
        let mut response = http
            .post(TOKEN)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(params.to_string())
            .map_err(|_| anyhow!("连接 Feedly 授权服务失败，请稍后重试"))?;
        let status = response.status().as_u16();
        match status {
            200 => {}
            400 | 401 | 403 => {
                return Err(
                    AuthRequired("Feedly 拒绝了授权或续期，请检查应用配置并重新登录").into(),
                );
            }
            429 => bail!("Feedly 授权请求过多，请稍后重试"),
            _ => bail!("Feedly 授权服务不可用（HTTP {status}），请稍后重试"),
        }
        let bytes = Zeroizing::new(
            response
                .body_mut()
                .with_config()
                .limit(64 * 1024)
                .read_to_vec()
                .map_err(|_| anyhow!("Feedly 授权响应不完整"))?,
        );
        let value = serde_json::from_slice::<Value>(&bytes)
            .map_err(|_| anyhow!("Feedly 授权响应不是有效 JSON"))?;
        Tokens::parse(value, issued)
    }
    pub(super) fn refresh(&self, http: &ureq::Agent, refresh: &str) -> Result<Tokens> {
        self.exchange(
            http,
            json!({"grant_type":"refresh_token","refresh_token":refresh}),
        )
    }
}

fn nonce() -> Result<Secret> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(bytes.as_mut()).map_err(|_| anyhow!("无法初始化 Feedly 授权"))?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(&bytes[..])))
}

pub(super) struct Flow {
    app: Registration,
    state: Secret,
    verifier: Secret,
}

impl Flow {
    pub(super) fn start(app: Registration) -> Result<Self> {
        Ok(Self {
            app,
            state: nonce()?,
            verifier: nonce()?,
        })
    }
    pub(super) fn url(&self) -> Url {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        let mut url = Url::parse(AUTHORIZE).expect("constant OAuth endpoint");
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", self.app.client_id.as_str()),
            ("redirect_uri", self.app.redirect.as_str()),
            ("scope", SCOPE),
            ("state", self.state.as_str()),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge.as_str()),
        ]);
        url
    }
    pub(super) fn is_callback(&self, url: &Url) -> bool {
        let mut target = url.clone();
        target.set_query(None);
        target.set_fragment(None);
        target == self.app.redirect
    }
    pub(super) fn finish(self, url: &Url) -> Result<Grant> {
        ensure!(
            self.is_callback(url) && url.fragment().is_none(),
            "Feedly 回调地址不匹配"
        );
        let mut state = None;
        let mut code = None;
        for (k, v) in url.query_pairs() {
            match &*k {
                "error" => bail!("Feedly 授权未获批准，请取消后重试"),
                "state" if state.is_none() => state = Some(v),
                "code" if code.is_none() => code = Some(v),
                "state" | "code" | "access_token" | "refresh_token" => {
                    bail!("无效的 Feedly 授权响应")
                }
                _ => {}
            }
        }
        ensure!(
            state.as_deref() == Some(self.state.as_str()),
            "Feedly 授权状态不匹配，请取消后重试"
        );
        let code = code
            .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.chars().any(char::is_control))
            .ok_or_else(|| anyhow!("Feedly 未返回授权码"))?;
        Ok(Grant {
            app: self.app,
            code: Zeroizing::new(code.into_owned()),
            verifier: self.verifier,
        })
    }
}

pub(crate) struct Grant {
    app: Registration,
    code: Secret,
    verifier: Secret,
}
impl Grant {
    pub(super) fn redeem(self, http: ureq::Agent) -> Result<Session> {
        let tokens = self.app.exchange(
            &http,
            json!({
                "grant_type":"authorization_code","redirect_uri":self.app.redirect.as_str(),
                "code":self.code.as_str(),"code_verifier":self.verifier.as_str(),"scope":SCOPE
            }),
        )?;
        Ok(Session::new(http, Some(self.app), tokens))
    }
}

pub(super) struct Tokens {
    pub access: Secret,
    pub refresh: Option<Secret>,
    pub subject: Option<String>,
    pub renew_at: Option<Instant>,
    pub expires: Option<Instant>,
}
impl Tokens {
    pub(super) fn access_only(token: &str) -> Result<Self> {
        let token = token.trim();
        ensure!(
            !token.is_empty()
                && token.len() <= 16_384
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b)),
            "请只输入 Feedly 签发的访问令牌，不要包含请求头或 Cookie"
        );
        Ok(Self {
            access: Zeroizing::new(token.to_owned()),
            refresh: None,
            subject: None,
            renew_at: None,
            expires: None,
        })
    }

    fn parse(value: Value, issued: Instant) -> Result<Self> {
        ensure!(
            value.get("error").is_none() && value.get("errorCode").is_none(),
            AuthRequired("Feedly 授权失效，请重新登录")
        );
        if let Some(ty) = value.get("token_type") {
            ensure!(
                ty.as_str().is_some_and(
                    |s| s.eq_ignore_ascii_case("bearer") || s.eq_ignore_ascii_case("oauth")
                ),
                "不支持的 Feedly 令牌类型"
            );
        }
        let mut tokens = Self::access_only(value["access_token"].as_str().unwrap_or_default())
            .map_err(|_| AuthRequired("Feedly 未签发有效访问令牌，请重新登录"))?;
        if let Some(s) = value.get("refresh_token").filter(|v| !v.is_null()) {
            let refresh = s
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 16384 && !s.chars().any(char::is_control))
                .ok_or_else(|| anyhow!("Feedly 刷新令牌格式不受支持"))?;
            tokens.refresh = Some(Zeroizing::new(refresh.to_owned()));
        }
        tokens.subject = value["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(secs) = value.get("expires_in") {
            let lifetime = secs
                .as_u64()
                .or_else(|| secs.as_str()?.parse().ok())
                .filter(|n| *n > 0)
                .ok_or(AuthRequired("Feedly 返回的访问令牌已过期或有效期无效"))?;
            let expires = issued
                .checked_add(Duration::from_secs(lifetime))
                .ok_or_else(|| anyhow!("Feedly 返回的令牌有效期无效"))?;
            tokens.expires = Some(expires);
            tokens.renew_at = Some(expires - Duration::from_secs(60.min(lifetime / 5)));
        }
        Ok(tokens)
    }
}

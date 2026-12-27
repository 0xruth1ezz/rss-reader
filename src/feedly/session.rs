//! A single session is shared by all Feedly jobs. Serialize authenticated
//! operations on worker threads so a rotated refresh token is only used once.
use super::{
    AuthRequired, Request,
    oauth::{Registration, Tokens},
};
use anyhow::{Result, anyhow, ensure};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Session {
    http: ureq::Agent,
    inner: Arc<Mutex<Credentials>>,
    renewable: bool,
}
struct Credentials {
    app: Option<Registration>,
    tokens: Option<Tokens>,
    // A refresh requires profile validation before
    // another operation, even after a temporary network error.
    verify_subject: bool,
}

pub(super) enum Response {
    Data(Value),
    Unauthorized,
}

impl Session {
    pub(super) fn agent() -> ureq::Agent {
        let builder = ureq::Agent::config_builder();
        #[cfg(test)]
        let builder = builder.proxy(None);
        builder
            .timeout_global(Some(Duration::from_secs(20)))
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(concat!("NetNewsWire-Windows/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }
    pub(super) fn new(http: ureq::Agent, app: Option<Registration>, tokens: Tokens) -> Self {
        Self {
            http,
            renewable: app.is_some() && tokens.refresh.is_some(),
            inner: Arc::new(Mutex::new(Credentials {
                app,
                tokens: Some(tokens),
                verify_subject: false,
            })),
        }
    }
    pub fn manual(token: &str) -> Result<Self> {
        Ok(Self::new(Self::agent(), None, Tokens::access_only(token)?))
    }
    pub fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
    pub fn renewable(&self) -> bool {
        self.renewable
    }

    pub(super) fn request(&self, req: Request<'_>) -> Result<Value> {
        let mut creds = self
            .inner
            .lock()
            .map_err(|_| anyhow!("Feedly 会话不可用，请重新登录"))?;
        let result = creds.send(&self.http, req);
        if result.as_ref().is_err_and(|e| e.is::<AuthRequired>()) {
            creds.tokens = None;
            creds.app = None;
        }
        result
    }
}

impl Credentials {
    fn tokens(&self) -> Result<&Tokens> {
        self.tokens
            .as_ref()
            .ok_or_else(|| AuthRequired("Feedly 会话已结束，请重新登录").into())
    }
    fn renew(&mut self, http: &ureq::Agent) -> Result<()> {
        let old = self.tokens()?;
        let Some((registration, refresh)) = self.app.as_ref().zip(old.refresh.as_ref()) else {
            return Err(AuthRequired(
                "Feedly 访问令牌已失效，未获得刷新授权，请重新登录或更换令牌",
            )
            .into());
        };
        let mut next = registration.refresh(http, refresh)?;
        if let Some(expected) = &old.subject {
            if let Some(received) = &next.subject {
                ensure!(
                    expected == received,
                    AuthRequired("续期返回了其他 Feedly 账户，已停止同步")
                );
            } else {
                next.subject = Some(expected.clone());
            }
        }
        // A missing refresh_token on renewal means the old one remains valid.
        if next.refresh.is_none() {
            next.refresh = old.refresh.clone()
        }
        self.tokens = Some(next);
        self.verify_subject = true;
        Ok(())
    }
    fn check_profile(&mut self, data: &Value) -> Result<()> {
        let id = data["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
            .ok_or(AuthRequired("Feedly 未返回有效账户，请重新登录"))?;
        let Some(tokens) = self.tokens.as_mut() else {
            return Err(AuthRequired("请重新登录 Feedly").into());
        };
        ensure!(
            tokens.subject.as_deref().is_none_or(|s| s == id),
            AuthRequired("Feedly 账户不匹配，已停止同步")
        );
        tokens.subject = Some(id.to_owned());
        self.verify_subject = false;
        Ok(())
    }
    fn send(&mut self, http: &ureq::Agent, req: Request<'_>) -> Result<Value> {
        let current = self.tokens()?;
        let now = Instant::now();
        let mut renewed = false;
        if current.expires.is_some_and(|d| now >= d)
            || (current.refresh.is_some() && current.renew_at.is_some_and(|d| now >= d))
        {
            self.renew(http)?;
            renewed = true;
        }
        loop {
            if self.verify_subject && !matches!(req, Request::Profile) {
                match super::send_api(http, Request::Profile, &self.tokens()?.access)? {
                    Response::Data(data) => self.check_profile(&data)?,
                    Response::Unauthorized => {
                        return Err(AuthRequired("Feedly 续期后验证失败，请重新登录").into());
                    }
                }
            }
            match super::send_api(http, req, &self.tokens()?.access)? {
                Response::Data(data) => {
                    if matches!(req, Request::Profile) {
                        self.check_profile(&data)?;
                    }
                    return Ok(data);
                }
                // Only an explicit authentication failure allows one replay.
                // Never replay ambiguous timeouts, permission or service errors.
                Response::Unauthorized if !renewed => {
                    self.renew(http)?;
                    renewed = true;
                }
                Response::Unauthorized => {
                    return Err(AuthRequired("Feedly 续期后仍拒绝授权（401），请重新登录").into());
                }
            }
        }
    }
}

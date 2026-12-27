//! The only WebView in the application is this short-lived nsh login control.
//! Use a separate InPrivate profile. The browser never has access to native
//! commands and never passes credentials through the UI's JSON event channel.
use super::{LoginCheck, Session, at_feedly};
use nsh_platform_windows::{
    ComponentContext, FocusDirection, NativeComponent, WindowPlacement,
    windows::{
        Win32::{
            Foundation::{E_FAIL, HWND, RECT},
            UI::WindowsAndMessaging::*,
        },
        core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
    },
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};

static NEXT: AtomicU64 = AtomicU64::new(1);
// One login dialog. Transfer just the opaque, origin-bound HTTP client between
// the Windows UI thread and the nsh engine, consumed once or dropped on cancel.
static PENDING: Mutex<Option<(u64, Session)>> = Mutex::new(None);
pub fn take(ticket: u64) -> Option<Session> {
    let mut slot = PENDING.lock().ok()?;
    if slot.as_ref()?.0 != ticket {
        return None;
    }
    slot.take().map(|(_, s)| s)
}

pub fn create(cx: ComponentContext) -> Box<dyn NativeComponent> {
    // SAFETY: created on nsh's STA thread. nsh reparents this initially hidden
    // container, and owns its placement for the lifetime of the component.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            PCWSTR::null(),
            WS_CHILD | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            Some(GetDesktopWindow()),
            None,
            None,
            None,
        )
    }
    .ok();
    let control = Rc::new(Control {
        cx,
        window,
        controller: RefCell::new(None),
        ticket: NEXT.fetch_add(1, Ordering::Relaxed),
        requesting: Cell::new(false),
        started: Cell::new(false),
    });
    if window.is_none() {
        control.error("无法创建登录窗口")
    }
    Box::new(Login(control))
}
struct Control {
    cx: ComponentContext,
    window: Option<HWND>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    ticket: u64,
    requesting: Cell<bool>,
    started: Cell<bool>,
}
struct Login(Rc<Control>);

impl NativeComponent for Login {
    fn window(&self) -> Option<HWND> {
        self.0.window
    }
    fn window_placed(&mut self, at: Option<WindowPlacement>) {
        let c = &self.0;
        if at.is_some() && !c.started.replace(true) && c.start().is_err() {
            c.error("无法启动登录，请检查 Edge WebView2 Runtime");
        }
        if let Some(controller) = c.controller.borrow().as_ref() {
            let _ = c.place(controller, at.is_some());
        }
    }
    fn focus(&mut self, direction: FocusDirection) -> bool {
        let reason = match direction {
            FocusDirection::Forward => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            FocusDirection::Backward => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
            _ => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
        };
        // SAFETY: the controller belongs to this STA.
        let controller = self.0.controller.borrow().clone();
        controller.is_some_and(|c| unsafe { c.MoveFocus(reason) }.is_ok())
    }
    fn set_prop(&mut self, _: &str, _: Option<&Value>) {}
    fn command(&mut self, name: &str, _: &Value) {
        if name == "authorize" && !self.0.requesting.replace(true) && self.0.authorize().is_err() {
            self.0
                .error("无法启动 WebView2 会话检查。请确认登录页已载入。");
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        drop(take(self.ticket));
        // SAFETY: references to this component never cross the UI thread.
        unsafe {
            if let Some(c) = self.controller.get_mut().take() {
                let _ = c.Close();
            }
            if let Some(h) = self.window {
                let _ = DestroyWindow(h);
            }
        }
    }
}
fn source(web: &ICoreWebView2) -> Result<String> {
    let mut p = PWSTR::null();
    // SAFETY: WebView2 owns the interface and transfers the allocated string.
    unsafe { web.Source(&mut p)? }
    Ok(take_pwstr(p))
}
fn allowed(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && matches!(
                u.host_str(),
                Some(
                    "feedly.com"
                        | "www.feedly.com"
                        | "cloud.feedly.com"
                        | "auth.feedly.com"
                        | "accounts.google.com"
                        | "appleid.apple.com"
                        | "account.apple.com"
                        | "login.microsoftonline.com"
                        | "www.facebook.com"
                )
            )
    })
}

impl Control {
    fn error(&self, message: &str) {
        self.requesting.set(false);
        self.cx.emit("failure", message.into());
    }
    fn place(&self, c: &ICoreWebView2Controller, show: bool) -> Result<()> {
        let mut r = RECT::default();
        // SAFETY: same-thread controller with its live parent HWND.
        unsafe {
            GetClientRect(self.window.ok_or(E_FAIL)?, &mut r)?;
            c.SetBounds(r)?;
            c.SetIsVisible(show)
        }
    }
    fn start(self: &Rc<Self>) -> Result<()> {
        let base =
            directories::ProjectDirs::from("io", "rss-reader", "NetNewsWire").ok_or(E_FAIL)?;
        let folder = base.cache_dir().join("SignIn");
        std::fs::create_dir_all(&folder).map_err(|_| E_FAIL)?;
        let path = HSTRING::from(folder.as_os_str());
        let weak = Rc::downgrade(self);
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                if let Some(c) = weak.upgrade()
                    && status.and_then(|_| c.init(env.ok_or(E_FAIL)?)).is_err()
                {
                    c.error("无法创建 InPrivate 登录窗口，请更新 WebView2 Runtime");
                }
                Ok(())
            }));
        // SAFETY: WebView2 retains the handler. No external browser profile.
        unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &path, None, &handler) }
    }
    fn init(self: &Rc<Self>, env: ICoreWebView2Environment) -> Result<()> {
        let env = env.cast::<ICoreWebView2Environment10>()?;
        let weak = Rc::downgrade(self);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |status, controller| {
                if let Some(c) = weak.upgrade() {
                    if status
                        .and_then(|_| c.ready(controller.ok_or(E_FAIL)?))
                        .is_err()
                    {
                        c.error("登录页面初始化失败，请重试");
                    }
                } else if let Some(c) = controller {
                    // SAFETY: dialog was dismissed before the controller arrived.
                    unsafe {
                        let _ = c.Close();
                    }
                }
                Ok(())
            },
        ));
        // SAFETY: never fall back to the default profile if isolation fails.
        unsafe {
            let opts = env.CreateCoreWebView2ControllerOptions()?;
            opts.SetProfileName(&HSTRING::from(format!("Feedly{}", std::process::id())))?;
            opts.SetIsInPrivateModeEnabled(true)?;
            env.CreateCoreWebView2ControllerWithOptions(self.window.ok_or(E_FAIL)?, &opts, &handler)
        }
    }
    fn ready(self: &Rc<Self>, controller: ICoreWebView2Controller) -> Result<()> {
        let weak = Rc::downgrade(self);
        let mut token = 0;
        // SAFETY: callbacks run on the creating STA and hold weak references.
        unsafe {
            let web = controller.CoreWebView2()?;
            let settings = web.Settings()?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            let settings = settings.cast::<ICoreWebView2Settings4>()?;
            settings.SetIsPasswordAutosaveEnabled(false)?;
            settings.SetIsGeneralAutofillEnabled(false)?;
            let focus = Rc::downgrade(self);
            controller.add_MoveFocusRequested(
                &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(c), Some(args)) = (focus.upgrade(), args) {
                        let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT;
                        args.Reason(&mut reason)?;
                        args.SetHandled(true)?;
                        if reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS {
                            c.cx.focus_previous()
                        } else {
                            c.cx.focus_next()
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let nav = Rc::downgrade(self);
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        if !allowed(&take_pwstr(uri)) {
                            args.SetCancel(true)?;
                            if let Some(c) = nav.upgrade() {
                                c.error("该登录方式需要打开其他站点，请换一种登录方式")
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let popup = Rc::downgrade(self);
            web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                        if let Some(c) = popup.upgrade() {
                            c.error("登录窗口不支持弹出新页面，请换一种登录方式")
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |web, _| {
                    if let (Some(c), Some(web)) = (weak.upgrade(), web)
                        && let Ok(u) = url::Url::parse(&source(&web)?)
                    {
                        c.cx.emit("origin", u.origin().ascii_serialization().into());
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            self.place(&controller, true)?;
            self.controller.replace(Some(controller));
            // This is the sign-in link published on feedly.com/news-reader.
            // /i/login expects a return from the identity provider.
            web.Navigate(w!("https://feedly.com/i/back?gate=%2Fnews-reader"))
        }
    }

    // Only a press on the native consent button can initiate this operation.
    fn authorize(self: &Rc<Self>) -> Result<()> {
        let weak = Rc::downgrade(self);
        // SAFETY: COM is used exclusively on this window's STA. The manager
        // belongs to the InPrivate controller created above, not to Edge.
        unsafe {
            let web = self
                .controller
                .borrow()
                .as_ref()
                .ok_or(E_FAIL)?
                .CoreWebView2()?;
            if !at_feedly(&source(&web)?) {
                return Err(E_FAIL.into());
            }
            let manager = web.cast::<ICoreWebView2_2>()?.CookieManager()?;
            let done = GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                let Some(c) = weak.upgrade() else {
                    return Ok(());
                };
                if status.is_err() {
                    c.error("WebView2 无法读取此次登录会话，未发出同步请求。");
                    return Ok(());
                }
                if !source(&web).is_ok_and(|s| at_feedly(&s)) {
                    c.error("登录页面已变化，请返回 Feedly 再确认");
                    return Ok(());
                }
                let Some(list) = list else {
                    c.error("WebView2 未提供会话列表，未发出同步请求。");
                    return Ok(());
                };
                let mut check = LoginCheck::default();
                let session = match client_for_login(&list, &mut check) {
                    Ok(Some(session)) => session,
                    Ok(None) => {
                        c.error(check.failure());
                        return Ok(());
                    }
                    Err(_) => {
                        c.error("WebView2 读取会话属性失败，未发出同步请求。");
                        return Ok(());
                    }
                };
                // Close the browser before the engine can start a sync.
                let Some(controller) = c.controller.take() else {
                    return Ok(());
                };
                if controller.Close().is_err() {
                    c.error("未能关闭登录窗口，请取消后重试");
                    return Ok(());
                }
                if let Ok(mut slot) = PENDING.lock() {
                    *slot = Some((c.ticket, session));
                    drop(slot);
                    c.cx.emit("authorized", c.ticket.into());
                }
                Ok(())
            }));
            manager.GetCookies(w!("https://feedly.com/v3/"), &done)
        }
    }
}

fn client_for_login(
    list: &ICoreWebView2CookieList,
    check: &mut LoginCheck,
) -> Result<Option<Session>> {
    let session = Session::fresh();
    let mut count = 0;
    // SAFETY: the list is returned for exactly one HTTPS API origin in the
    // private control. Each COM string is freed immediately by take_pwstr.
    unsafe {
        list.Count(&mut count)?;
        for i in 0..count {
            let item = list.GetValueAtIndex(i)?;
            let mut p = PWSTR::null();
            item.Domain(&mut p)?;
            let domain = take_pwstr(p);
            item.Path(&mut p)?;
            let path = take_pwstr(p);
            let mut secure = BOOL::default();
            item.IsSecure(&mut secure)?;
            item.Name(&mut p)?;
            let name = take_pwstr(p);
            if !check.consider(&name, &domain, &path, secure.as_bool()) {
                continue;
            }
            let mut transient = BOOL::default();
            item.IsSession(&mut transient)?;
            let age = if transient.as_bool() {
                None
            } else {
                let mut expires = 0.;
                item.Expires(&mut expires)?;
                Some(expires as i64 - chrono::Utc::now().timestamp())
            };
            item.Value(&mut p)?;
            session.accept(&name, &take_pwstr(p), age);
        }
    }
    if session.0.cookie_jar_lock().iter().next().is_none() {
        return Ok(None);
    }
    Ok(Some(session))
}

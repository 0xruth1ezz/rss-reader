//! OAuth runs InPrivate. The web reader uses a dedicated, named profile.
//! Both disable JavaScript messaging, host objects and credential autofill.
mod reader;
use super::oauth::{Flow, Grant, Registration};
use super::web;
use nsh_platform_windows::{
    ComponentContext, FocusDirection, NativeComponent, WindowPlacement,
    windows::{
        Win32::{
            Foundation::{E_FAIL, HWND, RECT},
            UI::WindowsAndMessaging::*,
        },
        core::{HSTRING, Interface, PCWSTR, PWSTR, Result, w},
    },
};
use reader::Reader;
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

// The engine commits the disconnect before releasing the native view. Only
// explicit disconnects should retire a profile when the UI thread drops it.
static DISCARD: Mutex<Option<String>> = Mutex::new(None);
pub fn discard_on_close(profile: String) {
    *DISCARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(profile);
}

static NEXT: AtomicU64 = AtomicU64::new(1);
// One login dialog. Pass a single-use authorization grant between
// the Windows UI thread and the nsh engine, consumed once or dropped on cancel.
static PENDING: Mutex<Option<(u64, Grant)>> = Mutex::new(None);
pub fn take(ticket: u64) -> Option<Grant> {
    let mut slot = PENDING.lock().ok()?;
    if slot.as_ref()?.0 != ticket {
        return None;
    }
    slot.take().map(|(_, s)| s)
}

pub fn create(cx: ComponentContext) -> Box<dyn NativeComponent> {
    control(cx, None)
}

pub fn create_reader(cx: ComponentContext) -> Box<dyn NativeComponent> {
    let reader = Reader::new(cx.clone());
    control(cx, Some(reader))
}

fn control(cx: ComponentContext, reader: Option<Reader>) -> Box<dyn NativeComponent> {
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
        reader,
        window,
        controller: RefCell::new(None),
        ticket: NEXT.fetch_add(1, Ordering::Relaxed),
        flow: RefCell::new(None),
        started: Cell::new(false),
        visible: Cell::new(false),
        profile: std::cell::OnceCell::new(),
    });
    if window.is_none() {
        control.error("无法创建登录窗口")
    }
    Box::new(Login(control))
}
struct Control {
    reader: Option<Reader>,
    cx: ComponentContext,
    window: Option<HWND>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    ticket: u64,
    flow: RefCell<Option<Flow>>,
    started: Cell<bool>,
    visible: Cell<bool>,
    profile: std::cell::OnceCell<String>,
}
struct Login(Rc<Control>);

impl NativeComponent for Login {
    fn window(&self) -> Option<HWND> {
        self.0.window
    }
    fn window_placed(&mut self, at: Option<WindowPlacement>) {
        let c = &self.0;
        c.visible.set(at.is_some());
        if c.reader.is_none() && at.is_some() && !c.started.replace(true) && c.start().is_err() {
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
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        let c = &self.0;
        // A restored reader starts fully clipped. It may never receive a
        // visible placement, so start it as soon as nsh has adopted its HWND.
        if name != "profile" || c.reader.is_none() || c.started.get() {
            return;
        }
        let Some(profile) = value
            .and_then(Value::as_str)
            .filter(|s| web::valid_profile(s))
        else {
            return;
        };
        if c.profile.set(profile.to_owned()).is_ok() {
            c.started.set(true);
            if c.start().is_err() {
                c.error("无法恢复网页阅读，请检查 Edge WebView2 Runtime");
            }
        }
    }
    fn command(&mut self, name: &str, arg: &Value) {
        if self.0.reader.is_none() {
            return;
        }
        if matches!(name, "write" | "stream") {
            if let Ok(job) = serde_json::from_value::<web::Write>(arg.clone())
                && self
                    .0
                    .write_reader(job.generation, job.ticket, Some(&job), name == "stream")
                    .is_err()
            {
                self.0
                    .cx
                    .emit("written", serde_json::json!([job.ticket, 4]));
            }
            return;
        }
        if matches!(name, "poll" | "pollStream") {
            if let Ok((generation, ticket)) = serde_json::from_value::<(u64, u64)>(arg.clone())
                && self
                    .0
                    .write_reader(generation, ticket, None, name == "pollStream")
                    .is_err()
            {
                self.0.cx.emit("written", serde_json::json!([ticket, 4]));
            }
            return;
        }
        let target = match name {
            "all" => arg.as_str().and_then(web::all_page),
            "home" => Some(web::HOME.to_owned()),
            _ => None,
        };
        if let Some(target) = target
            && self.0.navigate_reader(&target).is_err()
        {
            self.0.error("请检查 Feedly 登录状态");
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        drop(take(self.ticket));
        // SAFETY: references to this component never cross the UI thread.
        unsafe {
            if let Some(c) = self.controller.get_mut().take() {
                let discard = self.profile.get().is_some_and(|name| {
                    DISCARD
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take_if(|pending| pending == name)
                        .is_some()
                });
                if discard
                    && let Ok(profile) = c
                        .CoreWebView2()
                        .and_then(|web| web.cast::<ICoreWebView2_13>())
                        .and_then(|web| web.Profile())
                {
                    // Deletion is managed by WebView2. Older runtimes can
                    // clear data instead. Neither path ever reuses the name.
                    if profile
                        .cast::<ICoreWebView2Profile8>()
                        .and_then(|p| p.Delete())
                        .is_err()
                        && let Ok(p) = profile.cast::<ICoreWebView2Profile2>()
                    {
                        let _ = p.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(
                            Box::new(|_| Ok(())),
                        ));
                    }
                }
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
        self.cx.emit("failure", message.into());
    }
    fn place(&self, c: &ICoreWebView2Controller, show: bool) -> Result<()> {
        let mut r = RECT::default();
        // SAFETY: same-thread controller with its live parent HWND.
        unsafe {
            if !show {
                // Retain the last nonzero viewport even when the HWND is clipped.
                return c.SetIsVisible(false);
            }
            GetClientRect(self.window.ok_or(E_FAIL)?, &mut r)?;
            c.SetBounds(r)?;
            c.SetIsVisible(show)
        }
    }
    fn start(self: &Rc<Self>) -> Result<()> {
        let base =
            directories::ProjectDirs::from("io", "rss-reader", "NetNewsWire").ok_or(E_FAIL)?;
        let folder = if self.reader.is_some() {
            base.data_local_dir().join("FeedlyWeb")
        } else {
            base.cache_dir().join("SignIn")
        };
        std::fs::create_dir_all(&folder).map_err(|_| E_FAIL)?;
        let path = HSTRING::from(folder.as_os_str());
        let weak = Rc::downgrade(self);
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                if let Some(c) = weak.upgrade()
                    && status.and_then(|_| c.init(env.ok_or(E_FAIL)?)).is_err()
                {
                    c.error("无法创建 Feedly 登录窗口，请更新 WebView2 Runtime");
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
            if self.reader.is_some() {
                let profile = self.profile.get().ok_or(E_FAIL)?;
                opts.SetProfileName(&HSTRING::from(profile.as_str()))?;
                opts.SetIsInPrivateModeEnabled(false)?;
            } else {
                opts.SetProfileName(&HSTRING::from(format!(
                    "Feedly{}_{}",
                    std::process::id(),
                    self.ticket
                )))?;
                opts.SetIsInPrivateModeEnabled(true)?;
            }
            env.CreateCoreWebView2ControllerWithOptions(self.window.ok_or(E_FAIL)?, &opts, &handler)
        }
    }
    fn ready(self: &Rc<Self>, controller: ICoreWebView2Controller) -> Result<()> {
        let weak = Rc::downgrade(self);
        let login_url = if self.reader.is_some() {
            HSTRING::from(web::HOME)
        } else {
            let flow = Registration::configured()
                .and_then(Flow::start)
                .map_err(|_| E_FAIL)?;
            let login_url = HSTRING::from(flow.url().as_str());
            self.flow.replace(Some(flow));
            login_url
        };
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
            if self.reader.is_some() {
                self.observe(&web)?;
            }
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
                        let uri = take_pwstr(uri);
                        let Some(c) = nav.upgrade() else {
                            args.SetCancel(true)?;
                            return Ok(());
                        };
                        if let Some(reader) = &c.reader {
                            if !allowed(&uri) {
                                args.SetCancel(true)?;
                                c.error("网页阅读仅允许 Feedly 与登录服务");
                            } else {
                                reader.reset(&c.cx);
                            }
                            return Ok(());
                        }
                        // Drop the borrow before consuming the one-shot flow.
                        let callback = url::Url::parse(&uri).ok().filter(|url| {
                            c.flow
                                .borrow()
                                .as_ref()
                                .is_some_and(|flow| flow.is_callback(url))
                        });
                        if let Some(url) = callback {
                            // Cancel before WebView2 can send the code to the redirect URI.
                            args.SetCancel(true)?;
                            c.complete(&url);
                        } else if c.flow.borrow().is_none() || !allowed(&uri) {
                            args.SetCancel(true)?;
                            c.error("该登录方式需要打开其他站点，请换一种登录方式");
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
            // A never-shown WebView needs a usable viewport for Feedly to
            // lay out its timeline without flashing the login dialog.
            if !self.visible.get() {
                controller.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: 1100,
                    bottom: 720,
                })?;
            }
            self.place(&controller, self.visible.get())?;
            self.controller.replace(Some(controller));
            web.Navigate(&login_url)
        }
    }

    fn complete(&self, url: &url::Url) {
        let Some(flow) = self.flow.take() else { return };
        let grant = match flow.finish(url) {
            Ok(grant) => grant,
            Err(error) => {
                self.error(&error.to_string());
                return;
            }
        };
        // Navigation is already cancelled. Unmounting the nsh modal closes
        // WebView2 outside its navigation callback, on the creating STA.
        let Ok(mut slot) = PENDING.lock() else {
            self.error("授权交接失败，请重试");
            return;
        };
        *slot = Some((self.ticket, grant));
        drop(slot);
        self.cx.emit("authorized", self.ticket.into());
    }
}

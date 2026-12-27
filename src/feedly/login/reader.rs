//! Observe a small set of successful response bodies from the opt-in reader.
//! All COM access stays on the WebView2 STA. Parsing and HTML sanitization
//! run in order off the UI thread with a bounded, nonblocking input queue.
use super::*;
use nsh_platform_windows::windows::Win32::System::Com::IStream;
use std::sync::mpsc::{self, SyncSender};

type Page = (u64, web::Endpoint, Vec<u8>);
pub(super) struct Reader {
    queue: SyncSender<Page>,
    generation: Cell<u64>,
}

impl Reader {
    pub(super) fn new(cx: ComponentContext) -> Self {
        let (queue, rx) = mpsc::sync_channel::<Page>(4);
        std::thread::spawn(move || {
            let mut collector = web::Collector::default();
            for (generation, endpoint, bytes) in rx {
                match collector.receive(generation, endpoint, &bytes) {
                    Ok(Some(batch)) => {
                        if let Ok(payload) = serde_json::to_value(batch) {
                            cx.emit("batch", payload);
                        }
                    }
                    Ok(None) => {
                        if let Some(stage) = collector.waiting_for(generation) {
                            cx.emit(stage, generation.into());
                        }
                    }
                    Err(_) => cx.emit("unavailable", generation.into()),
                }
            }
        });
        Self {
            queue,
            generation: Cell::new(0),
        }
    }
    pub(super) fn reset(&self, cx: &ComponentContext) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        cx.emit("generation", generation.into());
    }
}

fn read_body(stream: &IStream) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        let mut n = 0;
        // SAFETY: the buffer is valid for the requested byte count; the
        // callback owns a reference to the stream until this function returns.
        unsafe {
            stream
                .Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n))
                .ok()?
        }
        if n == 0 {
            return Ok(content);
        }
        if n as usize > buf.len() || content.len() + n as usize > web::MAX_BYTES {
            return Err(E_FAIL.into());
        }
        content.extend_from_slice(&buf[..n as usize]);
    }
}

impl Control {
    // ExecuteScript returns synchronously for a Promise. Poll the fixed status
    // slot instead of exposing a page-to-host JavaScript message channel.
    pub(super) fn write_reader(
        self: &Rc<Self>,
        generation: u64,
        ticket: u64,
        job: Option<&web::Write>,
        stream: bool,
    ) -> Result<()> {
        let controller = self.controller.borrow().clone().ok_or(E_FAIL)?;
        let weak = Rc::downgrade(self);
        // SAFETY: invoked on the UI STA. Recheck navigation on completion.
        unsafe {
            let browser = controller.CoreWebView2()?;
            if !web::reader(&source(&browser)?)
                || self
                    .reader
                    .as_ref()
                    .is_none_or(|r| r.generation.get() != generation)
            {
                return Err(E_FAIL.into());
            }
            let script = if let Some(job) = job {
                if job.is_stream() != stream {
                    return Err(E_FAIL.into());
                }
                job.script().map_err(|_| E_FAIL)?
            } else if stream {
                format!(
                    r#"(() => {{ const s = window[Symbol.for("NetNewsWire.currentStream")]; return s?.ticket === {ticket} && Number.isInteger(s.result) ? s.result : 6; }})()"#
                )
            } else {
                format!(
                    r#"(() => {{ const s = window[Symbol.for("NetNewsWire.currentWrite")]; if(s?.ticket !== {ticket} || !Number.isInteger(s.result)) return 6; if (s.result === 1 && s.details) return s.details; return s.result === 1 && Array.isArray(s.hits) ? s.hits.slice(0,40) : s.result; }})()"#
                )
            };
            browser.ExecuteScript(
                &HSTRING::from(script),
                &ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
                    if let Some(c) = weak.upgrade()
                        && c.reader
                            .as_ref()
                            .is_some_and(|r| r.generation.get() == generation)
                    {
                        if status.is_ok()
                            && value.starts_with('{')
                            && value.len() <= 2 * 1024 * 1024
                            && let Ok(data) =
                                serde_json::from_str::<crate::feedly::sources::ToolResult>(&value)
                        {
                            c.cx.emit("toolResult", serde_json::json!([ticket, data]));
                            return Ok(());
                        }
                        if status.is_ok()
                            && value.starts_with('[')
                            && value.len() <= 262144
                            && let Ok(hits) =
                                serde_json::from_str::<Vec<crate::feedly::sources::Hit>>(&value)
                            && hits.len() <= 40
                            && hits.iter().all(|h| h.valid())
                        {
                            c.cx.emit("results", serde_json::json!([ticket, hits]));
                            return Ok(());
                        }
                        let code = if status.is_ok() {
                            value.parse::<u8>().unwrap_or(6)
                        } else {
                            6
                        };
                        if code != 0 {
                            c.cx.emit("written", serde_json::json!([ticket, code]));
                        }
                    }
                    Ok(())
                })),
            )
        }
    }

    pub(super) fn navigate_reader(&self, target: &str) -> Result<()> {
        let controller = self.controller.borrow().clone().ok_or(E_FAIL)?;
        // SAFETY: invoked via a fixed native command on the creating STA.
        unsafe {
            let browser = controller.CoreWebView2()?;
            let page = source(&browser)?;
            if target != web::HOME && !web::reader(&page) {
                return Err(E_FAIL.into());
            }
            if page == target {
                browser.Reload()
            } else {
                browser.Navigate(&HSTRING::from(target))
            }
        }
    }

    pub(super) fn observe(self: &Rc<Self>, browser: &ICoreWebView2) -> Result<()> {
        let weak = Rc::downgrade(self);
        let mut token = 0;
        // SAFETY: all handlers run on this STA, and hold no strong reference to
        // the component. Dismissing the view invalidates pending completions.
        unsafe {
            browser.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            browser.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            browser
                .cast::<ICoreWebView2_2>()?
                .add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(
                        move |browser, args| {
                            if let (Some(c), Some(browser), Some(args)) =
                                (weak.upgrade(), browser, args)
                            {
                                c.response(&browser, args)?;
                            }
                            Ok(())
                        },
                    )),
                    &mut token,
                )
        }
    }

    fn response(
        self: &Rc<Self>,
        browser: &ICoreWebView2,
        args: ICoreWebView2WebResourceResponseReceivedEventArgs,
    ) -> Result<()> {
        let Some(reader) = &self.reader else {
            return Ok(());
        };
        let page = source(browser)?;
        if !web::reader(&page) {
            return Ok(());
        }
        // SAFETY: request/response and PWSTR ownership follow WebView2's ABI.
        unsafe {
            let request = args.Request()?;
            let mut p = PWSTR::null();
            request.Method(&mut p)?;
            let method = take_pwstr(p);
            if method != "GET" {
                return Ok(());
            }
            request.Uri(&mut p)?;
            let Some(endpoint) = web::Endpoint::match_get(&page, &method, &take_pwstr(p)) else {
                return Ok(());
            };
            let response = args.Response()?;
            let mut status = 0;
            response.StatusCode(&mut status)?;
            if status == 401 {
                reader.reset(&self.cx);
                self.cx.emit("expired", Value::Null);
            }
            if status != 200 {
                return Ok(());
            }
            response.Headers()?.GetHeader(w!("Content-Type"), &mut p)?;
            if !web::json_type(&take_pwstr(p)) {
                return Ok(());
            }
            let weak = Rc::downgrade(self);
            let generation = reader.generation.get();
            response.GetContent(&WebResourceResponseViewGetContentCompletedHandler::create(
                Box::new(move |status, stream| {
                    let Some(c) = weak.upgrade() else {
                        return Ok(());
                    };
                    let Some(reader) = &c.reader else {
                        return Ok(());
                    };
                    if generation != reader.generation.get() {
                        return Ok(());
                    }
                    let body = status.and_then(|_| read_body(&stream.ok_or(E_FAIL)?));
                    if !body.is_ok_and(|bytes| {
                        reader.queue.try_send((generation, endpoint, bytes)).is_ok()
                    }) {
                        c.cx.emit("unavailable", generation.into());
                    }
                    Ok(())
                }),
            ))
        }
    }
}

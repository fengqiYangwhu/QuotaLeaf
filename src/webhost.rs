//! Single STA WebView2 host. No COM calls are made while borrowing a TLS slot.
//! Callbacks enqueue data for the owner HWND; they never enter application state.
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
};
use webview2_com::{
    take_pwstr, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
};
use windows::{
    core::{Interface, Result, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{HWND as Window, RECT},
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_APP},
};

pub const EVENT: u32 = WM_APP + 39;

fn trace(msg: std::fmt::Arguments<'_>) {
    use std::{fs::OpenOptions, io::Write, sync::OnceLock};
    static ON: OnceLock<bool> = OnceLock::new();
    if !ON.get_or_init(|| {
        std::env::args_os().any(|a| a == "--demo")
            && std::env::args_os().any(|a| a == "--trace-web")
    }) {
        return;
    }
    if let Ok(mut file) = OpenOptions::new()
        .append(true)
        .create(true)
        .open(std::env::temp_dir().join(format!("QuotaLeaf-web-{}.log", std::process::id())))
    {
        let _ = writeln!(file, "{msg}");
    }
}

pub enum Event {
    Ready,
    Failed,
    Message(String),
}

#[derive(Clone, Copy)]
struct Owner {
    hwnd: HWND,
    generation: u64,
}

thread_local! {
    static STA:Cell<bool>=const{Cell::new(false)};
    static GENERATION:Cell<u64>=const{Cell::new(0)};
    static VISIBLE:Cell<bool>=const{Cell::new(false)};
    static ACTIVE:RefCell<Option<(Owner, ICoreWebView2Controller)>>=const{RefCell::new(None)};
    static QUEUE:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
}

impl Owner {
    fn current(self) -> bool {
        GENERATION.get() == self.generation
    }
    fn post(self, event: Event) {
        if !self.current() {
            return;
        }
        let signal = QUEUE.with_borrow_mut(|q| {
            let first = q.is_empty();
            if q.len() < 256 || matches!(event, Event::Failed) {
                q.push(event);
            }
            first
        });
        if signal {
            unsafe {
                PostMessageW(self.hwnd, EVENT, 0, 0);
            }
        }
    }
}

pub fn drain() -> Vec<Event> {
    QUEUE.take()
}

pub unsafe fn init() -> bool {
    if !STA.get() {
        STA.set(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok())
    }
    trace(format_args!("STA {}", STA.get()));
    STA.get()
}

pub unsafe fn uninit() {
    close();
    if STA.replace(false) {
        CoUninitialize()
    }
}

pub unsafe fn close() {
    GENERATION.set(GENERATION.get().wrapping_add(1));
    VISIBLE.set(false);
    QUEUE.take();
    if let Some((_, c)) = ACTIVE.take() {
        let _ = c.Close();
    }
}

fn with_controller(f: impl FnOnce(Owner, ICoreWebView2Controller)) {
    let current = ACTIVE.with_borrow(|c| c.clone());
    if let Some((owner, controller)) = current {
        f(owner, controller);
    }
}

unsafe fn set_size(owner: Owner, c: &ICoreWebView2Controller) -> Result<()> {
    let mut rect = std::mem::zeroed();
    if GetClientRect(owner.hwnd, &mut rect) != 0 {
        c.SetBounds(RECT {
            left: 0,
            top: 0,
            right: rect.right.max(1),
            bottom: rect.bottom.max(1),
        })?;
    }
    Ok(())
}
pub unsafe fn resize() {
    with_controller(|o, c| {
        let _ = set_size(o, &c);
    })
}
pub unsafe fn moved() {
    with_controller(|_, c| {
        let _ = c.NotifyParentWindowPositionChanged();
    })
}
pub unsafe fn visible(show: bool) {
    VISIBLE.set(show);
    with_controller(|_, c| {
        let _ = set_visibility(&c, show);
    })
}

// A best-effort memory hint for the short warm-reopen interval. Older
// runtimes still get SetIsVisible and the same idle-time disposal policy.
unsafe fn set_visibility(c: &ICoreWebView2Controller, show: bool) -> Result<()> {
    c.SetIsVisible(show)?;
    if let Ok(view) = c.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
        let target = if show {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        };
        let _ = view.SetMemoryUsageTargetLevel(target);
    }
    Ok(())
}
pub unsafe fn focus() {
    with_controller(|_, c| {
        let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    })
}
pub unsafe fn send(json: &str) {
    with_controller(|owner, c| {
        if c.CoreWebView2()
            .and_then(|view| view.PostWebMessageAsJson(&HSTRING::from(json)))
            .is_err()
        {
            owner.post(Event::Failed)
        }
    })
}

pub unsafe fn start(hwnd: HWND, html: &'static str) {
    close();
    let owner = Owner {
        hwnd,
        generation: GENERATION.get(),
    };
    VISIBLE.set(true);
    trace(format_args!("start {}", html.len()));
    if !STA.get()
        || create(owner, html)
            .inspect_err(|e| trace(format_args!("create {e:?}")))
            .is_err()
    {
        owner.post(Event::Failed)
    }
}

fn profile() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    if !dir.is_absolute() {
        return None;
    }
    let demo = std::env::args_os().any(|arg| arg == "--demo");
    Some(dir.join(if demo {
        "QuotaLeafPreview"
    } else {
        "QuotaLeaf"
    }))
}

unsafe fn create(owner: Owner, html: &'static str) -> Result<()> {
    let root = profile().ok_or_else(windows::core::Error::from_win32)?;
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
            trace(format_args!("environment {status:?}"));
            if !owner.current() {
                return Ok(());
            }
            if let (Ok(()), Some(env)) = (status, env) {
                let complete = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |status, ctrl| {
                        trace(format_args!("controller {status:?}"));
                        if let Some(ctrl) = ctrl {
                            if owner.current()
                                && status.is_ok()
                                && configure(owner, &ctrl, html)
                                    .inspect_err(|e| trace(format_args!("configure {e:?}")))
                                    .is_ok()
                                && owner.current()
                            {
                                ACTIVE.replace(Some((owner, ctrl)));
                                owner.post(Event::Ready);
                                return Ok(());
                            }
                            let _ = ctrl.Close();
                        }
                        owner.post(Event::Failed);
                        Ok(())
                    },
                ));
                if env
                    .CreateCoreWebView2Controller(Window(owner.hwnd), &complete)
                    .is_ok()
                {
                    return Ok(());
                }
            }
            owner.post(Event::Failed);
            Ok(())
        }));
    start_environment(&root, &handler)
}

unsafe fn start_environment(
    root: &Path,
    handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
) -> Result<()> {
    let folder = HSTRING::from(root.join("WebView2").as_os_str());
    // A small, static SVG panel doesn't need a hardware compositor. Scope this
    // to our environment, never to other apps or to provider login processes.
    let options = webview2_com::CoreWebView2EnvironmentOptions::default();
    if !std::env::args_os().any(|arg| arg == "--gpu") {
        options.set_additional_browser_arguments("--disable-gpu".to_owned());
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    #[cfg(not(target_env = "gnu"))]
    {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, handler)
    }
    #[cfg(target_env = "gnu")]
    {
        let create = loader::get(root).ok_or_else(windows::core::Error::from_win32)?;
        create(
            PCWSTR::null(),
            PCWSTR(folder.as_ptr()),
            options.as_raw(),
            handler.as_raw(),
        )
        .ok()
    }
}

#[cfg(target_env = "gnu")]
mod loader {
    use std::{
        ffi::c_void,
        fs::{self, OpenOptions},
        io::{Read, Write},
        os::windows::fs::OpenOptionsExt,
        path::Path,
        sync::OnceLock,
    };
    use windows::core::{HRESULT, HSTRING, PCWSTR};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    type Create = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
    const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));
    static CREATE: OnceLock<Option<Create>> = OnceLock::new();

    pub(super) unsafe fn get(root: &Path) -> Option<Create> {
        // Keep one loader module for the process, never the environment,
        // controller or renderer. The SDK completes creation asynchronously.
        *CREATE.get_or_init(|| load(root))
    }
    unsafe fn load(root: &Path) -> Option<Create> {
        let dir = root.join("runtime").join(format!(
            "{}-{}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::ARCH
        ));
        fs::create_dir_all(&dir).ok()?;
        let path = dir.join("WebView2Loader.dll");
        if let Ok(mut file) = OpenOptions::new().create_new(true).write(true).open(&path) {
            file.write_all(DLL).ok()?;
        }
        // Pin the verified file against writes and replacement while loading.
        // The app directory and PATH are never searched for loader dependencies.
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .ok()?;
        if file.metadata().ok()?.len() != DLL.len() as u64 {
            return None;
        }
        let mut bytes = vec![0; DLL.len()];
        file.read_exact(&mut bytes).ok()?;
        if bytes != DLL {
            return None;
        }
        let path = HSTRING::from(path.as_os_str());
        let module = LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let proc = GetProcAddress(
            module,
            c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
        )?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Create,
        >(proc))
    }
}

// NavigateToString reports an internal data URI for NavigationStarting on
// some runtimes, but its document and web messages have source about:blank.
fn allow_navigation(initial: bool, uri: &str) -> bool {
    initial && (uri == "about:blank" || uri.starts_with("data:text/html;charset=utf-8;base64,"))
}

unsafe fn configure(owner: Owner, controller: &ICoreWebView2Controller, html: &str) -> Result<()> {
    let view = controller.CoreWebView2()?;
    let settings = view.Settings()?;
    settings.SetIsStatusBarEnabled(false)?;
    settings.SetAreDevToolsEnabled(false)?;
    settings.SetAreDefaultContextMenusEnabled(false)?;
    settings.SetAreDefaultScriptDialogsEnabled(false)?;
    settings.SetAreHostObjectsAllowed(false)?;
    settings.SetIsZoomControlEnabled(false)?;
    settings.SetIsBuiltInErrorPageEnabled(false)?;
    settings.SetIsWebMessageEnabled(true)?;
    if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
        s.SetAreBrowserAcceleratorKeysEnabled(false)?;
    }
    if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
        s.SetIsPasswordAutosaveEnabled(false)?;
        s.SetIsGeneralAutofillEnabled(false)?;
    }
    if let Ok(s) = settings.cast::<ICoreWebView2Settings5>() {
        s.SetIsPinchZoomEnabled(false)?;
    }
    if let Ok(s) = settings.cast::<ICoreWebView2Settings6>() {
        s.SetIsSwipeNavigationEnabled(false)?;
    }
    if let Ok(c) = controller.cast::<ICoreWebView2Controller4>() {
        c.SetAllowExternalDrop(false)?;
    }
    // Only this one NavigateToString document (origin about:blank) may run.
    // No callback captures a controller or view, avoiding COM reference cycles.
    let mut token = Default::default();
    let mut initial = true;
    view.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut p = PWSTR::null();
                let uri = if a.Uri(&mut p).is_ok() {
                    take_pwstr(p)
                } else {
                    String::new()
                };
                trace(format_args!(
                    "navigation initial={initial}: {:.48}",
                    uri.split(',').next().unwrap_or_default()
                ));
                let allowed = allow_navigation(initial, &uri);
                if !allowed {
                    a.SetCancel(true)?;
                }
                initial = false;
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_FrameNavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(|_, args| {
            if let Some(a) = args {
                a.SetCancel(true)?;
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(a) = args {
                a.SetHandled(true)?;
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_PermissionRequested(
        &PermissionRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(a) = args {
                a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_ProcessFailed(
        &ProcessFailedEventHandler::create(Box::new(move |_, _| {
            trace(format_args!("process failed"));
            owner.post(Event::Failed);
            Ok(())
        })),
        &mut token,
    )?;
    view.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut source = PWSTR::null();
                a.Source(&mut source)?;
                let source = take_pwstr(source);
                trace(format_args!("source: {:.64}", source));
                if source != "about:blank" || !owner.current() {
                    return Ok(());
                }
                let mut message = PWSTR::null();
                a.WebMessageAsJson(&mut message)?;
                let text = take_pwstr(message);
                if text.len() <= 16384 {
                    owner.post(Event::Message(text));
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    set_size(owner, controller)?;
    set_visibility(controller, VISIBLE.get())?;
    view.NavigateToString(&HSTRING::from(html))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_html_only_on_initial_navigation() {
        let embedded = "data:text/html;charset=utf-8;base64,PCFkb2N0eXBl";
        assert!(allow_navigation(true, embedded));
        assert!(allow_navigation(true, "about:blank"));
        for uri in [
            embedded,
            "about:blank",
            "https://example.com",
            "file:///C:/other.html",
            "javascript:void(0)",
        ] {
            assert!(!allow_navigation(false, uri));
        }
        for uri in [
            "https://example.com",
            "file:///C:/other.html",
            "javascript:void(0)",
            "data:text/html,hello",
        ] {
            assert!(!allow_navigation(true, uri));
        }
    }
    #[test]
    fn close_discards_queued_and_late_callbacks() {
        let owner = Owner {
            hwnd: std::ptr::null_mut(),
            generation: GENERATION.get(),
        };
        QUEUE.with_borrow_mut(|q| q.push(Event::Ready));
        unsafe { close() }
        owner.post(Event::Failed);
        assert!(drain().is_empty());
    }
}

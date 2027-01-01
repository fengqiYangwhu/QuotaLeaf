//! Owns a single, lazy, top-level Win32 host. The notification icon and widget
//! never depend on the browser. All state changes run on the tray's UI thread.
use super::*;
use serde_json::{json, Value};

pub const SYNC: u32 = WM_APP + 40;
const START: u32 = WM_APP + 41;
const HIDE: u32 = WM_APP + 42;
const CLOSE: u32 = WM_APP + 43;
const GEOMETRY: u32 = WM_APP + 44;
const EVENT: u32 = WM_APP + 45;
const DRAG: u32 = WM_APP + 46;
const RETRY: usize = 51;
const EXPIRE: usize = 52;
const TIMEOUT: usize = 53;
const UPDATE: usize = 54;
const GEOMETRY_TIMER: usize = 55;
const IDLE_MS: u32 = 30_000;
const HTML: &str = include_str!("../frontend/dist/Native.html");
const PAGES: [&str; 5] = ["常规", "账号管理", "添加账号", "高级", "任务栏"];

pub struct Browser {
    pub enabled: bool,
    hwnd: HWND,
    /// A requested view is not displayed until React has rendered its snapshot.
    ready: bool,
    view: &'static str,
    pub(super) modal: bool,
    height: i32,
    revision: u64,
    awaiting_size: bool,
    queued: bool,
    waiting_scan: bool,
    last_update: bool,
    needs_position: bool,
    /// Distinguish a re-open from a delayed timer belonging to a previous hide.
    hidden: Option<Instant>,
}

impl Browser {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            hwnd: null_mut(),
            ready: false,
            view: "panel",
            modal: false,
            height: 440,
            revision: 0,
            awaiting_size: false,
            queued: false,
            waiting_scan: false,
            last_update: false,
            needs_position: false,
            hidden: None,
        }
    }
    pub fn settings(&self) -> bool {
        self.enabled && self.view != "panel"
    }
    pub fn hold(&self) -> bool {
        self.settings() || self.modal
    }
    pub fn cold(&self) -> bool {
        self.enabled && self.hwnd.is_null()
    }
    pub fn owner(&self, default: HWND) -> HWND {
        if self.enabled && !self.hwnd.is_null() && self.hidden.is_none() {
            self.hwnd
        } else {
            default
        }
    }
    pub unsafe fn sync(&mut self, h: HWND) {
        if self.enabled && self.ready && self.hidden.is_none() && !self.queued {
            self.queued = PostMessageW(h, SYNC, 0, 0) != 0;
        }
    }
    pub unsafe fn hide(&mut self, h: HWND) {
        self.modal = false;
        self.awaiting_size = false;
        self.waiting_scan = false;
        self.view = "panel";
        if !self.enabled || self.hwnd.is_null() {
            return;
        }
        self.hidden = Some(Instant::now());
        ShowWindow(self.hwnd, SW_HIDE);
        PostMessageW(h, HIDE, 0, 0);
        KillTimer(h, UPDATE);
        if self.ready {
            KillTimer(h, TIMEOUT);
        }
        SetTimer(h, EXPIRE, IDLE_MS, None);
    }
    pub unsafe fn dispose(&mut self, h: HWND) {
        for t in [EXPIRE, TIMEOUT, UPDATE, RETRY, GEOMETRY_TIMER] {
            KillTimer(h, t);
        }
        self.ready = false;
        self.queued = false;
        self.modal = false;
        self.hidden = None;
        let window = std::mem::replace(&mut self.hwnd, null_mut());
        if !window.is_null() {
            webhost::close();
            DestroyWindow(window);
        }
    }
    pub unsafe fn show_panel(s: &mut State, h: HWND) {
        if !s.shown {
            Self::open(s, h, "panel");
        } else {
            s.adjust_polling(h);
            if !s.web.settings() {
                s.web.position(s.anchor);
            }
            s.web.sync(h);
        }
    }
    unsafe fn open(s: &mut State, h: HWND, view: &'static str) {
        if view != "panel" {
            s.cancel_hover(h);
            if s.mini_open {
                s.hide_mini(h);
            }
        }
        let web = &mut s.web;
        let transition = web.settings() != (view != "panel");
        let hiding = web.hidden.take().is_some();
        web.revision = web.revision.wrapping_add(1);
        web.awaiting_size = true;
        web.modal = false;
        web.view = view;
        web.needs_position = transition || hiding || !s.shown;
        if transition && !web.hwnd.is_null() {
            ShowWindow(web.hwnd, SW_HIDE);
        }
        if view != "panel" && !s.shown {
            GetCursorPos(&mut s.anchor);
        }
        s.shown = true;
        s.leave = None;
        KillTimer(h, EXPIRE);
        // Scan the session only when visible. No mouse timer exists at idle.
        s.adjust_polling(h);
        PostMessageW(h, START, 0, 0);
    }
    unsafe fn position(&mut self, anchor: POINT) {
        if self.hwnd.is_null() {
            return;
        }
        let settings = self.settings();
        if settings && !self.needs_position {
            return;
        }
        let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let mut x = 96;
        let mut y = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let dpi = x.max(96) as i32;
        let (left, top, width, height) =
            dimensions(info.rcWork, anchor, dpi, settings, self.height);
        let radius = if settings { 38 } else { 44 } * dpi / 96;
        rounded(self.hwnd, width, height, radius);
        SetWindowPos(
            self.hwnd,
            if settings {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            },
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE,
        );
        self.needs_position = false;
    }
    unsafe fn snapshot(s: &mut State) -> String {
        let mut v = webbridge::snapshot(s);
        let target = s
            .widget
            .focus
            .as_ref()
            .and_then(|id| s.rows.iter().find(|r| &r.4 == id))
            .map(webbridge::row_id)
            .unwrap_or_default();
        v["target"] = json!(target);
        v["type"] = json!("state");
        v["view"] = json!(s.web.view);
        v["dark"] = json!(s.dark());
        v["noticeError"] = json!(s.notice_error);
        v["revision"] = json!(s.web.revision);
        v["pinned"] = json!(s.pinned);
        v.to_string()
    }
}

fn dimensions(
    r: RECT,
    anchor: POINT,
    dpi: i32,
    settings: bool,
    height: i32,
) -> (i32, i32, i32, i32) {
    let edge = 8 * dpi / 96;
    let scale = |v: i32| (v * dpi + 95) / 96;
    let w = scale(if settings { 808 } else { 428 }).min((r.right - r.left - 2 * edge).max(1));
    let h = scale(if settings {
        620
    } else {
        height.clamp(150, 700)
    })
    .min((r.bottom - r.top - 2 * edge).max(1));
    if settings {
        (
            r.left + (r.right - r.left - w) / 2,
            r.top + (r.bottom - r.top - h) / 2,
            w,
            h,
        )
    } else {
        let x = (anchor.x - w / 2)
            .min(r.right - w - edge)
            .max(r.left + edge);
        let y = if anchor.y - h - edge < r.top {
            r.top + edge
        } else {
            (anchor.y - h - edge).min(r.bottom - h - edge)
        };
        (x, y, w, h)
    }
}
unsafe fn rounded(hwnd: HWND, w: i32, h: i32, r: i32) {
    let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
    if SetWindowRgn(hwnd, region, 1) == 0 {
        DeleteObject(region);
    }
}
unsafe fn create(tray: HWND) -> HWND {
    let class = wide("QuotaLeafWeb");
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    RegisterClassW(&wc);
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("QuotaLeaf").as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        428,
        440,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if !h.is_null() {
        SetWindowLongPtrW(h, GWLP_USERDATA, tray as isize);
        DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&2i32 as *const i32).cast(),
            4,
        );
    }
    h
}

unsafe extern "system" fn window(h: HWND, m: u32, w: usize, l: isize) -> isize {
    let tray = GetWindowLongPtrW(h, GWLP_USERDATA) as HWND;
    if !tray.is_null() {
        match m {
            webhost::EVENT => {
                PostMessageW(tray, EVENT, h as usize, 0);
                return 0;
            }
            WM_CLOSE => {
                PostMessageW(tray, CLOSE, h as usize, 0);
                return 0;
            }
            WM_MOVE | WM_SIZE => {
                PostMessageW(tray, GEOMETRY, h as usize, m as isize);
            }
            WM_DPICHANGED => {
                let r = *(l as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                SetTimer(tray, GEOMETRY_TIMER, 60, None);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            _ => {}
        }
    }
    DefWindowProcW(h, m, w, l)
}

// Calls into COM may pump messages. Post work first, then release the State
// borrow before calling the renderer, running a modal loop or starting a drag.
fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| Some(f(s.try_borrow_mut().ok()?.as_mut()?)))
}
unsafe fn fail(h: HWND) {
    with_state(|s| {
        let page = PAGES.iter().position(|p| *p == s.web.view);
        let shown = s.shown && !s.mini_open;
        s.web.dispose(h);
        s.web.enabled = false;
        if s.mini_open {
            return;
        }
        s.shown = false;
        KillTimer(h, 2);
        if shown {
            if let Some(i) = page {
                PostMessageW(h, OPEN_MENU, i, 0);
            } else {
                s.place(h);
                s.notify(h, "WebView2 不可用，已使用原生面板");
            }
        }
    });
}
unsafe fn start(h: HWND) {
    let mut launch = false;
    let hwnd = with_state(|s| {
        if !s.web.enabled || !s.shown || s.mini_open {
            return null_mut();
        }
        if !s.demo && s.last_scan.elapsed().as_secs() >= 2 {
            s.rescan(h);
        } else if s.model.is_empty() {
            s.request_model(h);
        }
        if s.web.hwnd.is_null() {
            s.web.hwnd = create(h);
            launch = true;
        }
        s.web.position(s.anchor);
        s.web.sync(h);
        s.web.hwnd
    })
    .unwrap_or(null_mut());
    if launch && hwnd.is_null() {
        fail(h);
        return;
    }
    if !hwnd.is_null() {
        if with_state(|s| s.web.awaiting_size).unwrap_or(false) {
            SetTimer(h, TIMEOUT, 12_000, None);
        }
        if launch {
            webhost::start(hwnd, HTML);
        } else {
            webhost::resize();
            webhost::visible(true);
        }
    }
}
unsafe fn respond(text: &str, ok: bool) {
    if !text.is_empty() {
        webhost::send(&json!({"type":"notice","text":text,"ok":ok}).to_string())
    }
}
unsafe fn command(h: HWND, v: Value) {
    let mut focus = false;
    let mut display = false;
    let mut measured = false;
    let mut reply = None;
    with_state(|s| {
        let Some(cmd) = v["cmd"].as_str() else { return };
        if cmd == "ready" {
            s.web.ready = true;
            if !s.shown || s.mini_open {
                KillTimer(h, TIMEOUT);
                return;
            }
            s.web.sync(h);
            return;
        }
        if !s.shown
            || s.mini_open
            || !s.web.ready
            || s.modal
            || v["revision"].as_u64().is_some_and(|r| r != s.web.revision)
        {
            return;
        }
        match cmd {
            "close" => {
                s.close(h);
                return;
            }
            "view" => {
                let Some(view) = v["view"].as_str() else {
                    return;
                };
                if view == "panel" {
                    s.pinned = !s.prefs.click_only;
                    if s.anchor.x == 0 && s.anchor.y == 0 {
                        GetCursorPos(&mut s.anchor);
                    }
                    if s.prefs.mini {
                        s.close(h);
                        s.pinned = !s.prefs.click_only;
                        s.place(h);
                    } else {
                        Browser::open(s, h, "panel");
                    }
                } else if let Some(page) = PAGES.iter().find(|p| **p == view) {
                    Browser::open(s, h, page);
                }
                return;
            }
            "drag" if s.web.settings() && !s.web.modal => {
                PostMessageW(h, DRAG, s.web.hwnd as usize, 0);
                return;
            }
            "size" => {
                KillTimer(h, TIMEOUT);
                s.web.awaiting_size = false;
                measured = true;
                if !s.web.settings() {
                    if let Some(height) = v["height"].as_f64() {
                        s.web.height = (height.ceil() as i32).clamp(150, 700);
                    }
                    s.web.position(s.anchor);
                }
                display = IsWindowVisible(s.web.hwnd) == 0;
                // The pointer may leave during WebView2 cold start.
                if display
                    && !s.pinned
                    && !s.prefs.click_only
                    && !s.web.settings()
                    && !s.still_hovering()
                {
                    s.close(h);
                    display = false;
                    return;
                }
                focus = display && s.web.settings();
                return;
            }
            "modal" => {
                s.web.modal = v["modal"] == true;
                s.adjust_polling(h);
                s.leave = None;
                focus = s.web.modal;
                return;
            }
            "pin" => {
                s.pinned = v["pinned"].as_bool().unwrap_or(!s.pinned);
                s.adjust_polling(h);
                s.leave = None;
                s.notify(
                    h,
                    if s.pinned {
                        "面板已固定"
                    } else {
                        "已取消固定"
                    },
                );
            }
            _ => reply = Some(webbridge::command(h, s, &v)),
        }
        s.web.sync(h);
    });
    // Apply React's measured bounds before showing the top-level window.
    // WM_SIZE alone may arrive after WebView2 has painted at the bootstrap size.
    if measured {
        webhost::resize();
    }
    if display || focus {
        let hwnd = with_state(|s| s.web.hwnd).unwrap_or(null_mut());
        if !hwnd.is_null() {
            if display {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if focus {
                SetForegroundWindow(hwnd);
                webhost::focus();
            }
        }
    }
    if let Some(res) = reply {
        match res {
            Ok(t) => respond(&t, true),
            Err(t) => respond(&t, false),
        }
    }
}
pub unsafe fn route(h: HWND, m: u32, w: usize, l: isize) -> bool {
    let ours = matches!(m, START | HIDE | SYNC | CLOSE | GEOMETRY | EVENT | DRAG)
        || (m == WM_TIMER && matches!(w, EXPIRE | RETRY | UPDATE | TIMEOUT | GEOMETRY_TIMER));
    if !ours && m != OPEN_MENU {
        return false;
    }
    if STATE.with(|s| s.try_borrow_mut().is_err()) {
        if m == EVENT {
            SetTimer(h, RETRY, 60, None);
        } else if m != WM_TIMER && m != GEOMETRY {
            PostMessageW(h, m, w, l);
        }
        return true;
    }
    if m == OPEN_MENU {
        return with_state(|s| {
            if !s.web.enabled {
                return false;
            }
            if !s.modal {
                s.web.waiting_scan = l == 4 && s.busy;
                let page = if l == 4 && !s.busy && s.rows.iter().all(|r| r.0 == "QuotaLeaf") {
                    2
                } else {
                    w
                };
                Browser::open(s, h, PAGES.get(page).copied().unwrap_or("常规"));
            }
            true
        })
        .unwrap_or(false);
    }
    let valid = || {
        with_state(|s| s.web.enabled && !s.web.hwnd.is_null() && s.web.hwnd as usize == w)
            .unwrap_or(false)
    };
    match m {
        START => start(h),
        HIDE => {
            if with_state(|s| {
                if !s.web.enabled || (s.shown && !s.mini_open) {
                    return false;
                }
                if s.prefs.economy {
                    s.web.dispose(h);
                    return false;
                }
                true
            })
            .unwrap_or(false)
            {
                webhost::visible(false);
            }
        }
        CLOSE if valid() => {
            with_state(|s| {
                if !s.modal && !s.mini_open {
                    s.close(h)
                }
            });
        }
        DRAG if valid() => {
            ReleaseCapture();
            SendMessageW(w as HWND, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
        }
        GEOMETRY if valid() => {
            if l == WM_SIZE as isize {
                webhost::resize()
            } else {
                webhost::moved()
            }
        }
        SYNC => {
            let msg = with_state(|s| {
                s.web.queued = false;
                if !s.web.ready || !s.shown || s.mini_open {
                    return None;
                }
                if s.web.waiting_scan && !s.busy {
                    s.web.waiting_scan = false;
                    if s.rows.iter().all(|r| r.0 == "QuotaLeaf") {
                        Browser::open(s, h, "添加账号");
                        return None;
                    }
                }
                if s.web.view == "高级" && update::state().0 {
                    s.web.last_update = true;
                    SetTimer(h, UPDATE, 650, None);
                }
                Some(Browser::snapshot(s))
            })
            .flatten();
            if let Some(json) = msg {
                webhost::send(&json);
            }
        }
        EVENT if valid() => {
            for event in webhost::drain() {
                match event {
                    webhost::Event::Ready => {}
                    webhost::Event::Failed => {
                        fail(h);
                        break;
                    }
                    webhost::Event::Message(raw) => {
                        if raw.len() <= 16384 {
                            if let Ok(v) = serde_json::from_str(&raw) {
                                command(h, v)
                            }
                        }
                    }
                }
            }
        }
        WM_TIMER => {
            KillTimer(h, w);
            match w {
                RETRY => {
                    with_state(|s| PostMessageW(h, EVENT, s.web.hwnd as usize, 0));
                }
                TIMEOUT => {
                    if with_state(|s| s.web.awaiting_size && s.shown && !s.mini_open)
                        .unwrap_or(false)
                    {
                        fail(h)
                    }
                }
                EXPIRE => {
                    with_state(|s| {
                        if let Some(last) = s.web.hidden {
                            let elapsed = last.elapsed().as_millis() as u32;
                            if elapsed >= IDLE_MS {
                                s.web.dispose(h)
                            } else {
                                SetTimer(h, w, IDLE_MS - elapsed, None);
                            }
                        }
                    });
                }
                UPDATE => {
                    with_state(|s| {
                        if s.web.last_update {
                            s.web.last_update = false;
                            s.web.sync(h);
                        }
                    });
                }
                GEOMETRY_TIMER => {
                    with_state(|s| {
                        if s.web.enabled && s.shown && !s.mini_open {
                            if !s.web.settings() {
                                s.web.position(s.anchor);
                            } else {
                                let mut rect = zeroed();
                                GetWindowRect(s.web.hwnd, &mut rect);
                                rounded(
                                    s.web.hwnd,
                                    rect.right - rect.left,
                                    rect.bottom - rect.top,
                                    38 * GetDpiForWindow(s.web.hwnd) as i32 / 96,
                                );
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_in_work_area_at_mixed_dpi_and_negative_origins() {
        for (left, top, width, height) in [
            (0, 0, 1920, 1032),
            (-1280, -720, 1280, 670),
            (0, 48, 1366, 720),
            (0, 0, 768, 540),
        ] {
            let r = RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            };
            for dpi in [96, 120, 144, 192] {
                for settings in [true, false] {
                    for anchor in [
                        POINT {
                            x: left + 5,
                            y: top - 20,
                        },
                        POINT {
                            x: left + width,
                            y: top + height + 20,
                        },
                    ] {
                        let (x, y, w, h) = dimensions(r, anchor, dpi, settings, 740);
                        assert!(
                            x >= left
                                && y >= top
                                && x + w <= r.right
                                && y + h <= r.bottom
                                && w > 0
                                && h > 0
                        );
                    }
                }
            }
        }
    }
}

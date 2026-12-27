#![windows_subsystem = "windows"]
mod data;
mod http;
mod paint;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::Mutex,
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const TRAY: u32 = WM_APP + 1;
const DONE: u32 = WM_APP + 2;
const LOGGED: u32 = WM_APP + 3;
static RESULT: Mutex<Option<Vec<data::Row>>> = Mutex::new(None);
struct State {
    rows: Vec<data::Row>,
    dpi: i32,
    pinned: bool,
    busy: bool,
    offset: usize,
    checked: i64,
    anchor: POINT,
    leave: Option<Instant>,
    tray: NOTIFYICONDATAW,
    restart: u32,
    demo: bool,
    shown: bool,
}
thread_local! {static STATE:RefCell<Option<State>>=const{RefCell::new(None)};}
impl State {
    fn visible(&self) -> usize {
        self.rows.len().min(6)
    }
    fn height(&self) -> i32 {
        92 + 65 * self.visible() as i32
    }
    unsafe fn refresh(&mut self, h: HWND) {
        if self.busy || self.demo {
            return;
        }
        self.busy = true;
        InvalidateRect(h, null(), 0);
        let handle = h as usize;
        thread::spawn(move || {
            let rows = data::load();
            *RESULT.lock().unwrap() = Some(rows);
            PostMessageW(handle as HWND, DONE, 0, 0);
        });
    }
    unsafe fn place(&mut self, h: HWND) {
        let m = MonitorFromPoint(self.anchor, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut info);
        let r = info.rcWork;
        let mut xdpi = 96;
        let mut ydpi = 96;
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut xdpi, &mut ydpi);
        self.dpi = (xdpi as i32)
            .max(96)
            .min(((r.bottom - r.top - 16) * 96 / self.height()).max(72));
        let w = 362 * self.dpi / 96;
        let height = self.height() * self.dpi / 96;
        let x = (self.anchor.x - w / 2).min(r.right - w - 8).max(r.left + 8);
        let y = if self.anchor.y < r.top + height + 8 {
            r.top + 8
        } else {
            (self.anchor.y - height - 8).min(r.bottom - height - 8)
        };
        let radius = 26 * self.dpi / 96;
        let region = CreateRoundRectRgn(0, 0, w + 1, height + 1, radius, radius);
        if SetWindowRgn(h, region, 0) == 0 {
            DeleteObject(region);
        }
        SetWindowPos(
            h,
            HWND_TOPMOST,
            x,
            y,
            w,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        self.shown = true;
        self.leave = None;
        SetTimer(h, 2, 100, None);
        SetTimer(h, 3, 30000, None);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn close(&mut self, h: HWND) {
        self.shown = false;
        self.pinned = false;
        KillTimer(h, 2);
        KillTimer(h, 3);
        ShowWindow(h, SW_HIDE);
    }
    unsafe fn menu(&mut self, h: HWND) {
        let m = CreatePopupMenu();
        let add = |id, t: &str| {
            AppendMenuW(m, MF_STRING, id, wide(t).as_ptr());
        };
        add(1, "立即刷新");
        add(2, "编辑账号设置");
        add(5, "Windows 凭据管理器");
        add(3, "查看使用说明");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        for i in 1..=self.rows.iter().filter(|r| r.0 == "Codex").count().min(20) {
            add(10 + i, &format!("登录 Codex {:02}", i));
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(4, "退出 QuotaLeaf");
        let mut pt = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(h);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
        DestroyMenu(m);
        PostMessageW(h, WM_NULL, 0, 0);
        match id {
            1 => self.refresh(h),
            2 => {
                let _ = std::process::Command::new("notepad.exe")
                    .arg(data::config())
                    .spawn();
            }
            3 => {
                ShellExecuteW(
                    h,
                    null(),
                    wide("https://github.com/fengqiYangwhu/QuotaLeaf").as_ptr(),
                    null(),
                    null(),
                    SW_SHOW,
                );
            }
            5 => {
                let _ = std::process::Command::new("control.exe")
                    .args(["/name", "Microsoft.CredentialManager"])
                    .spawn();
            }
            4 => {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            11..=30 => {
                let handle = h as usize;
                thread::spawn(move || {
                    let ok = data::login(id as usize - 10);
                    PostMessageW(handle as HWND, LOGGED, ok as usize, 0);
                });
            }
            _ => {}
        }
    }
    unsafe fn dispatch(&mut self, h: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
        match msg {
            TRAY => match l as u32 {
                WM_MOUSEMOVE if !self.shown => {
                    let mut id: NOTIFYICONIDENTIFIER = zeroed();
                    id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
                    id.hWnd = h;
                    id.uID = 1;
                    let mut rect = zeroed();
                    GetCursorPos(&mut self.anchor);
                    if self.demo
                        || (Shell_NotifyIconGetRect(&id, &mut rect) == 0
                            && PtInRect(&rect, self.anchor) != 0)
                    {
                        self.place(h)
                    }
                }
                WM_LBUTTONUP => {
                    if self.pinned {
                        self.close(h)
                    } else {
                        self.pinned = true;
                        GetCursorPos(&mut self.anchor);
                        self.place(h);
                    }
                }
                WM_RBUTTONUP => self.menu(h),
                _ => {}
            },
            WM_TIMER if w == 1 => self.refresh(h),
            WM_TIMER if w == 2 && !self.pinned => {
                let mut pt = zeroed();
                GetCursorPos(&mut pt);
                let mut r = zeroed();
                GetWindowRect(h, &mut r);
                let near = (pt.x - self.anchor.x).abs() < 18 && (pt.y - self.anchor.y).abs() < 18;
                if near || PtInRect(&r, pt) != 0 {
                    self.leave = None
                } else if self
                    .leave
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    .as_millis()
                    > 350
                {
                    self.close(h)
                }
            }
            WM_TIMER if w == 3 => {
                InvalidateRect(h, null(), 0);
            }
            WM_LBUTTONUP => {
                let x = (l as i16 as i32) * 96 / self.dpi;
                let y = ((l >> 16) as i16 as i32) * 96 / self.dpi;
                if y < 48 && x > 260 {
                    self.pinned = !self.pinned;
                    InvalidateRect(h, null(), 0);
                }
                if y > self.height() - 42 {
                    if x >= 300 {
                        self.menu(h)
                    } else if x > 235 {
                        self.refresh(h)
                    } else {
                        self.scroll(h, false)
                    }
                }
            }
            WM_MOUSEWHEEL => self.scroll(h, (w >> 16) as i16 > 0),
            WM_CONTEXTMENU => self.menu(h),
            DONE => {
                if let Some(rows) = RESULT.lock().unwrap().take() {
                    self.rows = rows;
                }
                self.offset = 0;
                self.busy = false;
                self.checked = data::now();
                if self.shown {
                    self.place(h)
                }
            }
            LOGGED => {
                if w == 0 {
                    MessageBoxW(
                        h,
                        wide("请确认 codex.exe 在 PATH 中且已完成官方登录。").as_ptr(),
                        wide("登录未完成").as_ptr(),
                        MB_OK,
                    );
                }
                self.refresh(h)
            }
            WM_PAINT => paint::draw(h, self),
            WM_ERASEBKGND => return Some(1),
            WM_CLOSE => {
                Shell_NotifyIconW(NIM_DELETE, &self.tray);
                DestroyIcon(self.tray.hIcon);
                PostQuitMessage(0);
            }
            m if m == self.restart => {
                Shell_NotifyIconW(NIM_ADD, &self.tray);
            }
            _ => return None,
        }
        Some(0)
    }
    unsafe fn scroll(&mut self, h: HWND, up: bool) {
        let n = self.rows.len() - self.visible();
        self.offset = if up {
            self.offset.saturating_sub(1)
        } else if self.offset == n {
            0
        } else {
            self.offset + 1
        };
        InvalidateRect(h, null(), 0);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    STATE
        .with(|s| s.try_borrow_mut().ok()?.as_mut()?.dispatch(h, m, w, l))
        .unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
fn main() {
    unsafe {
        let demo = std::env::args().any(|s| s == "--demo");
        let lock = CreateMutexW(
            null(),
            0,
            wide(if demo {
                "Local\\QuotaLeafPreview"
            } else {
                "Local\\QuotaLeafTray"
            })
            .as_ptr(),
        );
        if lock.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let cls = wide("QuotaLeafTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            cls.as_ptr(),
            WS_POPUP,
            0,
            0,
            360,
            300,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&2i32 as *const i32).cast(),
            4,
        );
        let mut tray: NOTIFYICONDATAW = zeroed();
        tray.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        tray.hWnd = h;
        tray.uID = 1;
        tray.uFlags = NIF_ICON | NIF_MESSAGE;
        tray.uCallbackMessage = TRAY;
        tray.hIcon = paint::icon();
        if Shell_NotifyIconW(NIM_ADD, &tray) == 0 {
            return;
        }
        let mut state = State {
            rows: if demo {
                data::demo()
            } else {
                vec![data::Row(
                    "QuotaLeaf".into(),
                    "读取中".into(),
                    [None, None],
                    ["5h", "7d"],
                )]
            },
            dpi: 96,
            pinned: demo,
            busy: false,
            offset: 0,
            checked: data::now(),
            anchor: zeroed(),
            leave: None,
            tray,
            restart: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            demo,
            shown: false,
        };
        if demo {
            state.anchor = POINT {
                x: GetSystemMetrics(SM_CXSCREEN) - 30,
                y: GetSystemMetrics(SM_CYSCREEN) - 5,
            };
            state.place(h)
        } else {
            state.refresh(h);
            SetTimer(h, 1, 300000, None);
        }
        STATE.with(|s| *s.borrow_mut() = Some(state));
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

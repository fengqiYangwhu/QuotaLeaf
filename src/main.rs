#![windows_subsystem = "windows"]
mod connect;
mod data;
mod dialog;
mod local;
mod monitor;
mod panels;
mod prefs;
mod render;
mod update;
mod widget;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Hit {
    #[default]
    None,
    Pin,
    Layout,
    Refresh,
    Menu,
    Next,
    One(usize),
    Alias(usize),
    Switch(usize),
}
const WIDTH: i32 = 408;
const HEADER: i32 = 64;
const LEGEND: i32 = 32;
const ROW: i32 = 84;
const SHORT: i32 = 68;
const FEATURE: i32 = 162;
const FOOTER: i32 = 52;
const QUOTAS: i32 = 218;
const SWITCH: i32 = 156;

// Keep the selected account anchored without reordering the source list.
// All pointer actions refer to original source indices, including on later pages.
#[derive(Clone, Copy)]
struct Layout {
    hero: Option<usize>,
    count: usize,
    offset: usize,
}
impl Layout {
    fn new(rows: &[data::Row], active: &str, focus: bool, offset: usize) -> Self {
        let hero = if focus && !active.is_empty() {
            rows.iter().position(|r| r.0 == "Codex" && r.4 == active)
        } else {
            None
        };
        let count = rows.len().min(6);
        Self {
            hero,
            count,
            offset: offset.min(rows.len() - count),
        }
    }
    fn first_y(self) -> i32 {
        HEADER + if self.hero.is_some() { FEATURE } else { LEGEND }
    }
    fn row_height(self) -> i32 {
        if self.hero.is_some() {
            SHORT
        } else {
            ROW
        }
    }
    fn height(self) -> i32 {
        self.first_y()
            + self.row_height() * (self.count - usize::from(self.hero.is_some())) as i32
            + FOOTER
    }
    fn items(self) -> impl Iterator<Item = (usize, i32)> {
        (0..self.count - usize::from(self.hero.is_some())).map(move |slot| {
            let pos = slot + self.offset;
            let index = pos + usize::from(self.hero.is_some_and(|h| pos >= h));
            (index, self.first_y() + slot as i32 * self.row_height())
        })
    }
    fn offset_for(self, index: usize) -> usize {
        if self.hero == Some(index) {
            0
        } else {
            index - usize::from(self.hero.is_some_and(|h| h < index))
        }
    }
    fn hit(self, rows: &[data::Row], active: &str, private: bool, x: i32, y: i32) -> Hit {
        if !(0..WIDTH).contains(&x) || !(0..self.height()).contains(&y) {
            return Hit::None;
        }
        if y < HEADER {
            return match (x, y) {
                (284..=319, 12..=51) => Hit::Layout,
                (320..=355, 12..=51) => Hit::Pin,
                (356..=394, 12..=51) => Hit::Menu,
                _ => Hit::None,
            };
        }
        if y >= self.height() - FOOTER {
            return if x >= 292 {
                Hit::Refresh
            } else if rows.len() > self.count {
                Hit::Next
            } else {
                Hit::None
            };
        }
        if let Some(hero) = self.hero {
            if y < self.first_y() {
                return if !(16..392).contains(&x) || y >= HEADER + FEATURE - 10 {
                    Hit::None
                } else if y >= HEADER + 49 {
                    Hit::One(hero)
                } else if x < 275 && !private {
                    Hit::Alias(hero)
                } else {
                    Hit::None
                };
            }
        }
        let Some((idx, top)) = self
            .items()
            .find(|(_, top)| y >= *top && y < *top + self.row_height())
        else {
            return Hit::None;
        };
        let r = &rows[idx];
        if r.0 == "QuotaLeaf" {
            return Hit::Menu;
        }
        let compact = self.hero.is_some();
        if (QUOTAS..396).contains(&x) || (!compact && (14..65).contains(&x)) {
            return Hit::One(idx);
        }
        let current = !active.is_empty() && r.4 == active;
        if r.0 == "Codex" && (SWITCH..QUOTAS).contains(&x) {
            if !current
                && !active.is_empty()
                && r.6 > 0
                && !r.4.is_empty()
                && (y - top - self.row_height() / 2 + 11).abs() <= 16
            {
                return Hit::Switch(idx);
            }
            return Hit::None;
        }
        let left = if compact { 18 } else { 65 };
        if x >= left && x < QUOTAS && !private && !r.4.is_empty() {
            return Hit::Alias(idx);
        }
        Hit::None
    }
}
const EDIT: u32 = WM_APP + 4;
const PICK: u32 = WM_APP + 5;
const OPEN_MENU: u32 = WM_APP + 6;
static JOB: Mutex<Option<local::Outcome<&'static str>>> = Mutex::new(None);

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
static RESULT: Mutex<std::collections::VecDeque<(String, Vec<data::Row>, i64)>> =
    Mutex::new(std::collections::VecDeque::new());
struct State {
    widget: widget::Bar,
    monitor: monitor::Monitor,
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
    active: String,
    model: String,
    aliases: serde_json::Value,
    hovered: Hit,
    down: Hit,
    job: Option<&'static str>,
    notice: String,
    modal: bool,
    last_scan: Instant,
    queued: bool,
    // Provider whose login must appear in the next discovery result.
    pending_login: Option<usize>,
    login_complete: bool,
    prefs: prefs::Prefs,
    alerts: prefs::Alerts,
    ring_value: Option<(usize, i32)>,
}
thread_local! {static STATE:RefCell<Option<State>>=const{RefCell::new(None)};}
impl State {
    fn visible(&self) -> usize {
        self.rows.len().min(6)
    }
    fn layout(&self) -> Layout {
        Layout::new(
            &self.rows,
            &self.active,
            self.prefs.focus_layout,
            self.offset,
        )
    }
    fn height(&self) -> i32 {
        self.layout().height()
    }
    fn scan(&mut self) {
        if self.demo {
            return;
        }
        self.active = local::active();
        self.model = local::model();
        self.last_scan = Instant::now();
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        self.layout()
            .hit(&self.rows, &self.active, self.prefs.private, x, y)
    }
    fn point(&self, l: isize) -> Hit {
        self.hit(
            (l as i16 as i32) * 96 / self.dpi,
            ((l >> 16) as i16 as i32) * 96 / self.dpi,
        )
    }
    unsafe fn notify(&mut self, h: HWND, text: &str) {
        self.notice = text.to_string();
        SetTimer(h, 4, 4500, None);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn job<F>(&mut self, h: HWND, title: &'static str, task: F)
    where
        F: FnOnce() -> local::Outcome<&'static str> + Send + 'static,
    {
        if self.job.is_some() {
            self.notify(h, "正在处理，请稍候");
            return;
        }
        if self.demo {
            self.notify(h, "演示模式，不修改账号");
            return;
        }
        self.job = Some(title);
        self.notice.clear();
        InvalidateRect(h, null(), 0);
        let handle = h as usize;
        thread::spawn(move || {
            *JOB.lock().unwrap() = Some(task());
            PostMessageW(handle as HWND, LOGGED, 0, 0);
        });
    }
    unsafe fn click(&mut self, h: HWND, hit: Hit) {
        match hit {
            Hit::Layout => {
                self.prefs.focus_layout = !self.prefs.focus_layout;
                if !self.demo && self.prefs.save().is_err() {
                    self.prefs.focus_layout = !self.prefs.focus_layout;
                    self.notify(h, "未能保存布局");
                    return;
                }
                self.offset = 0;
                self.hovered = Hit::None;
                self.place(h);
                self.notify(
                    h,
                    if self.prefs.focus_layout {
                        if self.layout().hero.is_none() {
                            "未识别当前 Codex，暂用列表"
                        } else {
                            "当前账号优先"
                        }
                    } else {
                        "轻盈列表"
                    },
                );
            }
            Hit::Pin => {
                self.pinned = !self.pinned;
                self.notify(
                    h,
                    if self.pinned {
                        "面板已固定"
                    } else {
                        "已取消固定"
                    },
                );
            }
            Hit::Refresh => {
                if self.demo {
                    self.notify(h, "演示数据已刷新")
                } else if self.busy {
                    self.notify(h, "正在刷新，请稍候")
                } else {
                    self.notice.clear();
                    self.refresh(h)
                }
            }
            Hit::Next => self.scroll(h, false),
            Hit::Menu => {
                PostMessageW(
                    h,
                    OPEN_MENU,
                    if self.rows.iter().all(|r| r.0 == "QuotaLeaf") {
                        2
                    } else {
                        0
                    },
                    0,
                );
            }
            Hit::One(i) => {
                let id = self.rows[i].4.clone();
                if self.demo {
                    self.notify(h, "演示模式 · 单账号刷新")
                } else if self.monitor.pending(&id) {
                    self.notify(h, "该账号正在刷新")
                } else if self.job.is_some() {
                    self.notify(h, "请等待账号操作完成")
                } else {
                    self.notify(h, "正在刷新此账号…");
                    self.schedule(h, Some(&id), false)
                }
            }
            Hit::Alias(i) => {
                PostMessageW(h, EDIT, i, 0);
            }
            Hit::Switch(i) => {
                let expected = self.active.clone();
                let target = self.rows[i].4.clone();
                let slot = self.rows[i].6;
                if self.demo {
                    self.active = target;
                    self.update_icon(false);
                    self.notify(h, "演示模式 · 已模拟切换");
                    return;
                }
                self.job(h, "正在验证并切换…", move || {
                    local::switch(slot, &expected, &target)?;
                    Ok("已切换 · 现有会话可能需重开")
                })
            }
            _ => {}
        }
    }
    unsafe fn refresh(&mut self, h: HWND) {
        if self.job.is_some() {
            self.queued = true;
            return;
        }
        if self.busy || self.demo {
            return;
        }
        self.schedule(h, None, false);
    }
    unsafe fn place(&mut self, h: HWND) {
        if !self.shown {
            self.scan();
            self.update_icon(false);
        }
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
        let w = WIDTH * self.dpi / 96;
        let height = self.height() * self.dpi / 96;
        let x = (self.anchor.x - w / 2).min(r.right - w - 8).max(r.left + 8);
        let y = if self.anchor.y < r.top + height + 8 {
            r.top + 8
        } else {
            (self.anchor.y - height - 8).min(r.bottom - height - 8)
        };
        let radius = 46 * self.dpi / 96;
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
        self.hovered = Hit::None;
        self.down = Hit::None;
        self.widget.focus = None;
        self.shown = false;
        self.pinned = false;
        KillTimer(h, 2);
        KillTimer(h, 3);
        ShowWindow(h, SW_HIDE);
        SetTimer(h, 8, 8000, None);
    }
    unsafe fn menu(&mut self, h: HWND) {
        let m = CreatePopupMenu();
        let add = |id, t: &str| {
            AppendMenuW(m, MF_STRING, id, wide(t).as_ptr());
        };
        add(1, "立即刷新");
        add(34, "任务栏小组件…");
        add(
            32,
            if self.prefs.private {
                "关闭隐私模式"
            } else {
                "开启隐私模式"
            },
        );
        add(33, "刷新、隐私与更新…");
        add(9, "设置与账号管理");
        add(2, "高级配置文件");
        add(31, "添加账号…");
        add(201, "重新检测本机登录");
        add(7, "导入或更新 auth.json…");
        if data::root().join("original.dpapi").exists() {
            add(8, "恢复切号前的原始登录");
        }
        for n in 1..=data::ag_count(&data::read(data::config())) {
            add(100 + n, &format!("登录 Antigravity {n:02}"))
        }
        add(5, "Windows 凭据管理器");
        add(3, "查看使用说明");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        for r in self.rows.iter().filter(|r| r.0 == "Codex" && r.6 > 0) {
            let i = r.6;
            let label = if self.prefs.private {
                "隐私模式".into()
            } else {
                self.aliases[&r.4]
                    .as_str()
                    .unwrap_or(&r.1)
                    .replace("&", "&&")
            };
            add(
                10 + i,
                &format!(
                    "Codex {i:02} · {label} · {}",
                    if r.5 {
                        "可续期 · 重新授权"
                    } else if r.4.is_empty() {
                        "登录"
                    } else {
                        "临时授权 · 独立登录"
                    }
                ),
            );
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(4, "退出 QuotaLeaf");
        let mut pt = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(h);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
        DestroyMenu(m);
        PostMessageW(h, WM_NULL, 0, 0);
        self.command(h, id)
    }
    unsafe fn command(&mut self, h: HWND, id: i32) {
        if id == 32 {
            if self.modal || self.job.is_some() {
                return;
            }
            self.prefs.private = !self.prefs.private;
            if !self.demo && self.prefs.save().is_err() {
                self.prefs.private = !self.prefs.private;
                self.notify(h, "设置保存失败");
                return;
            }
            self.update_icon(true);
            self.notify(
                h,
                if self.prefs.private {
                    "隐私模式已开启"
                } else {
                    "隐私模式已关闭"
                },
            );
            return;
        }
        if id == 34 {
            PostMessageW(h, OPEN_MENU, 4, 0);
            return;
        }
        if id == 33 {
            PostMessageW(h, OPEN_MENU, 3, 0);
            return;
        }
        if id == 31 {
            PostMessageW(h, OPEN_MENU, 2, 0);
            return;
        }
        if id == 9 {
            PostMessageW(h, OPEN_MENU, 0, 0);
            return;
        }
        if self.demo && id > 1 && id != 4 {
            self.notify(h, "演示模式，不修改配置");
            return;
        }
        if (300..=305).contains(&id) {
            connect::open_guide((id - 300) as usize);
            return;
        }
        if (self.job.is_some() || self.login_complete)
            && matches!(id,6..=8 | 10..=30 | 101..=110 | 200..=205 | 400..=420)
        {
            self.notify(h, "正在处理账号，请稍候");
            return;
        }
        if id == 201 {
            self.notify(h, "正在检测本机登录…");
            if !self.busy {
                self.refresh(h)
            }
            PostMessageW(h, OPEN_MENU, 1, 4);
            return;
        }
        if matches!(id,6|10..=30|101..=110|200|202..=205 | 400..=420) {
            self.pending_login = Some(match id {
                101..=110 | 200 => 1,
                202..=205 => (id - 200) as usize,
                400..=420 => 2,
                _ => 0,
            });
            self.login_complete = false;
        }
        match id {
            400..=420 => self.job(h, "等待 Claude Code 登录…", move || {
                connect::reconnect_claude((id - 400) as usize)
            }),
            202..=205 => self.job(h, "等待官方客户端授权…", move || {
                connect::login_extra((id - 200) as usize)
            }),
            1 => self.click(h, Hit::Refresh),
            7 => {
                let slot = (1..=20).find(|i| !local::slot(*i).exists()).unwrap_or(21);
                PostMessageW(h, PICK, slot, 0);
            }
            6 => {
                let slot = (1..=20).find(|i| !local::slot(*i).exists());
                if let Some(i) = slot {
                    self.job(h, "等待浏览器授权…", move || {
                        data::login(i, "")?;
                        Ok("账号已添加")
                    })
                } else {
                    self.pending_login = None;
                    self.notify(h, "最多添加 20 个账号");
                    PostMessageW(h, OPEN_MENU, 2, 3);
                }
            }
            8 => {
                let expected = self.active.clone();
                self.job(h, "正在恢复…", move || {
                    local::restore(&expected)?;
                    Ok("已恢复原登录")
                })
            }
            200 => {
                let linked = self.rows.iter().any(|r| r.0 == "Antigravity");
                self.job(h, "等待 Antigravity 授权…", move || {
                    panels::add_ag(linked)
                })
            }
            101..=110 => self.job(h, "等待 Antigravity 登录…", move || {
                if data::login_ag(id as usize - 100) {
                    Ok("登录完成")
                } else {
                    Err("登录失败，请检查 agy")
                }
            }),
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
            10..=30 => {
                let i = id as usize - 10;
                let Some(row) = self.rows.iter().find(|r| r.0 == "Codex" && r.6 == i) else {
                    self.pending_login = None;
                    self.notify(h, "账号已变化，请重新检测");
                    return;
                };
                let old = row.4.clone();
                self.job(h, "等待浏览器授权…", move || {
                    data::login(i, &old)?;
                    Ok("独立授权已更新")
                });
            }
            _ => {}
        }
    }
    unsafe fn dispatch(&mut self, h: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
        match msg {
            WM_TIMER if w == 8 => {
                KillTimer(h, 8);
                if !self.shown && !self.modal && (!self.prefs.widget || self.prefs.private) {
                    render::release();
                }
            }
            WM_TIMER if w == 7 => self.sync_widget(false),
            WM_TIMER if w == 5 => {
                if !self.demo {
                    let next = local::active();
                    if next != self.active {
                        self.active = next;
                        if self.shown && self.prefs.focus_layout {
                            self.place(h)
                        }
                        InvalidateRect(h, null(), 0);
                    } else if self.prefs.widget {
                        return Some(0);
                    }
                    self.update_icon(false);
                }
            }
            WM_TIMER if w == 4 => {
                self.notice.clear();
                KillTimer(h, 4);
                InvalidateRect(h, null(), 0);
            }
            WM_TIMER if w == 2 && self.modal => {}
            WM_MOUSEMOVE => {
                let hit = self.point(l);
                if hit != self.hovered {
                    self.hovered = hit;
                    InvalidateRect(h, null(), 0);
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                if hit != Hit::None {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                }
            }
            0x02a3 => {
                self.hovered = Hit::None;
                InvalidateRect(h, null(), 0);
            }
            WM_SETCURSOR if self.hovered != Hit::None => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return Some(1);
            }
            WM_LBUTTONDOWN => {
                self.down = self.point(l);
                if self.down != Hit::None {
                    SetCapture(h);
                    InvalidateRect(h, null(), 0);
                }
            }
            WM_CAPTURECHANGED => {
                self.down = Hit::None;
                InvalidateRect(h, null(), 0);
            }
            WM_CANCELMODE => {
                self.down = Hit::None;
                ReleaseCapture();
                InvalidateRect(h, null(), 0);
            }

            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED => {
                self.sync_widget(true);
                InvalidateRect(h, null(), 0);
            }
            TRAY if w == 1 && !self.modal => match l as u32 {
                WM_MOUSEMOVE if !self.shown => {
                    let mut id: NOTIFYICONIDENTIFIER = zeroed();
                    id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
                    id.hWnd = h;
                    id.uID = 1;
                    let mut rect = zeroed();
                    GetCursorPos(&mut self.anchor);
                    let hit = Shell_NotifyIconGetRect(&id, &mut rect);
                    if self.demo || hit == 1 || (hit == 0 && PtInRect(&rect, self.anchor) != 0) {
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
            WM_TIMER if w == 1 => {
                let now = data::now();
                if self.job.is_none()
                    && (now - self.monitor.scan >= self.prefs.interval as i64 * 60
                        || self
                            .monitor
                            .health
                            .iter()
                            .any(|(k, v)| v.next <= now && !self.monitor.pending(k)))
                {
                    self.schedule(h, None, true)
                }
                if self.prefs.updates && !self.modal {
                    update::check(false, true);
                }
            }
            WM_TIMER if w == 2 => {
                if self.last_scan.elapsed().as_secs() >= 5 && !self.demo {
                    let prev = (self.active.clone(), self.model.clone());
                    self.scan();
                    if prev.0 != self.active || !self.prefs.widget {
                        self.update_icon(false);
                    }
                    if prev.0 != self.active && self.prefs.focus_layout {
                        self.place(h)
                    }
                    if prev.0 != self.active || prev.1 != self.model {
                        InvalidateRect(h, null(), 0);
                    }
                }
                if self.pinned || self.down != Hit::None {
                    return Some(0);
                }
                let mut pt = zeroed();
                GetCursorPos(&mut pt);
                let mut r = zeroed();
                GetWindowRect(h, &mut r);
                let near = (pt.x - self.anchor.x).abs() < 18 && (pt.y - self.anchor.y).abs() < 18;
                if near || self.widget.contains(pt) || PtInRect(&r, pt) != 0 {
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
                let pressed = std::mem::take(&mut self.down);
                ReleaseCapture();
                InvalidateRect(h, null(), 0);
                if pressed == self.point(l) {
                    self.click(h, pressed)
                }
            }
            WM_MOUSEWHEEL => self.scroll(h, (w >> 16) as i16 > 0),
            WM_CONTEXTMENU => self.menu(h),
            DONE => {
                self.accept(h);
                self.alerts();
                if self.busy {
                    return Some(0);
                }
                self.scan();
                if self.monitor.failed_save {
                    self.notify(h, "仅内存缓存 · 本地保存失败")
                } else if self.rows.iter().any(|r| r.7 != [0; 2]) {
                    self.notify(h, "灰色读数为上次有效值")
                } else if self.notice == "正在刷新此账号…" {
                    self.notice.clear()
                }
                if self.notice.is_empty() {
                    let fails = self
                        .rows
                        .iter()
                        .filter(|r| r.0 != "QuotaLeaf" && r.2.iter().all(Option::is_none))
                        .count();
                    self.notify(
                        h,
                        &if self.rows.iter().all(|r| r.0 == "QuotaLeaf") {
                            "检测完成".into()
                        } else if fails > 0 {
                            format!("已刷新 · {fails} 项无数据")
                        } else {
                            "额度已更新".into()
                        },
                    );
                }
                if self.queued {
                    self.queued = false;
                    self.refresh(h);
                }
                self.checked = data::now();
                if self.login_complete && !self.busy && self.job.is_none() {
                    self.login_complete = false;
                    if let Some(provider) = self.pending_login.take() {
                        let found = self
                            .rows
                            .iter()
                            .any(|r| r.0 == connect::PROVIDERS[provider]);
                        if !found {
                            self.notify(h, "登录已完成，暂未检测到账号，请重新检测")
                        }
                        if !self.modal {
                            PostMessageW(
                                h,
                                OPEN_MENU,
                                if found { 1 } else { 2 },
                                if found { 2 } else { 3 },
                            );
                        }
                    }
                }
                if self.shown {
                    self.place(h)
                }
            }
            LOGGED => {
                self.job = None;
                if !self.demo {
                    self.prefs = prefs::Prefs::load();
                }
                self.scan();
                self.update_icon(false);
                if self.shown && self.prefs.focus_layout {
                    self.place(h);
                }
                if let Some(outcome) = JOB.lock().unwrap().take() {
                    let msg = match outcome {
                        Ok(m) | Err(m) => m,
                    };
                    self.notify(h, msg);
                    if self.pending_login.is_some() {
                        if outcome.is_ok() {
                            self.login_complete = true;
                        } else {
                            self.pending_login = None;
                            if !self.modal {
                                PostMessageW(h, OPEN_MENU, 2, 3);
                            }
                        }
                    }
                    if outcome.is_ok() || self.queued {
                        self.queued = false;
                        if self.busy {
                            self.queued = true
                        } else {
                            self.refresh(h)
                        }
                    }
                }
            }
            WM_PAINT => paint::draw(h, self),
            WM_ERASEBKGND => return Some(1),
            WM_CLOSE => {
                if self.modal {
                    return Some(0);
                }
                if !self.demo && update::installing() {
                    self.notify(h, "正在安装，稍后再退出");
                    return Some(0);
                }
                if self.job.is_some() {
                    self.notify(h, "请等待账号操作结束后退出");
                    return Some(0);
                }
                if self.busy && !self.demo {
                    self.monitor.save()
                }
                if !self.widget.h.is_null() {
                    DestroyWindow(self.widget.h);
                }
                Shell_NotifyIconW(NIM_DELETE, &self.tray);
                DestroyIcon(self.tray.hIcon);
                PostQuitMessage(0);
            }
            m if m == self.restart => {
                Shell_NotifyIconW(NIM_ADD, &self.tray);
                self.sync_widget(true);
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
    if m == OPEN_MENU {
        panels::settings(h, w, l);
        return 0;
    }
    if m == EDIT || m == PICK {
        let entry = STATE.with(|s| {
            let mut borrow = s.try_borrow_mut().ok()?;
            let state = borrow.as_mut()?;
            if state.modal || state.job.is_some() {
                return None;
            }
            let item = if m == EDIT {
                if state.prefs.private {
                    return None;
                }
                let r = state.rows.get(w)?;
                (
                    r.0.clone(),
                    r.4.clone(),
                    state.aliases[&r.4].as_str().unwrap_or("").to_owned(),
                )
            } else {
                Default::default()
            };
            state.modal = true;
            Some(item)
        });
        if let Some((provider, id, initial)) = entry {
            let name = if m == EDIT {
                panels::alias(h, &provider, &initial)
            } else {
                None
            };
            let file = if m == PICK { dialog::choose(h) } else { None };
            STATE.with(|s| {
                let mut b = s.borrow_mut();
                let state = b.as_mut().unwrap();
                state.modal = false;
                state.leave = None;
                if let Some(n) = name {
                    if state.demo {
                        state.aliases[&id] = serde_json::Value::String(n);
                        state.notify(h, "演示别名已更新")
                    } else if let Err(e) = local::rename(&id, &n) {
                        state.notify(h, e)
                    } else {
                        state.aliases = local::aliases();
                        state.notify(h, "别名已保存")
                    }
                }
                state.sync_widget(true);
                if let Some(p) = file {
                    state.pending_login = Some(0);
                    state.login_complete = false;
                    state.job(h, "正在导入…", move || local::import(w, &p))
                } else if m == PICK {
                    PostMessageW(h, OPEN_MENU, 2, 0);
                }
            });
        }
        return 0;
    }
    if (m == DONE || m == LOGGED) && STATE.with(|s| s.try_borrow_mut().is_err()) {
        SetTimer(h, if m == DONE { 11 } else { 12 }, 200, None);
        return 0;
    }
    if m == WM_TIMER && (w == 11 || w == 12) {
        KillTimer(h, w);
        PostMessageW(h, if w == 11 { DONE } else { LOGGED }, 0, 0);
        return 0;
    }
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
        tray.hIcon = paint::icon(None);
        if Shell_NotifyIconW(NIM_ADD, &tray) == 0 {
            return;
        }
        let first_run = !demo && !data::root().join("accounts.json").exists();
        let mut state = State {
            widget: widget::Bar::new(),
            monitor: if demo {
                Default::default()
            } else {
                monitor::Monitor::load()
            },
            rows: if demo {
                data::demo()
            } else {
                vec![data::Row(
                    "QuotaLeaf".into(),
                    "检测本机登录中…".into(),
                    [None, None],
                    ["5h", "7d"],
                    String::new(),
                    false,
                    0,
                    [0; 2],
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
            active: if demo {
                "demo:Codex:账号 01".into()
            } else {
                local::active()
            },
            model: if demo {
                "最近会话 · GPT-5.4".into()
            } else {
                local::model()
            },
            aliases: if demo {
                serde_json::json!({"demo:Codex:账号 01":"工作","demo:Codex:账号 02":"备用","demo:Antigravity:账号 01 · Gemini":"个人"})
            } else {
                local::aliases()
            },
            hovered: Hit::None,
            down: Hit::None,
            job: None,
            notice: String::new(),
            modal: false,
            last_scan: Instant::now(),
            queued: false,
            pending_login: None,
            login_complete: false,
            prefs: prefs::Prefs::load(),
            alerts: prefs::Alerts::load(),
            ring_value: None,
        };
        if demo {
            state.anchor = POINT {
                x: GetSystemMetrics(SM_CXSCREEN) - 30,
                y: GetSystemMetrics(SM_CYSCREEN) - 5,
            };
            if std::env::args().any(|s| s == "--hover") {
                state.hovered = Hit::Alias(0);
            }
            state.place(h);
            state.update_icon(false);
        } else {
            state.refresh(h);
            SetTimer(h, 1, 15000, None);
            if state.prefs.updates {
                update::check(false, true);
            }
            SetTimer(h, 5, 30000, None);
        }
        STATE.with(|s| *s.borrow_mut() = Some(state));
        if first_run {
            PostMessageW(h, OPEN_MENU, 1, 4);
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        render::release();
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn keeps_active_visible_and_actions_aligned() {
        let mut rows = data::demo();
        rows.extend(data::demo());
        rows[6].0 = "Codex".into();
        rows[6].4 = "last".into();
        for active in ["last", rows[0].4.as_str(), rows[1].4.as_str(), "missing"] {
            for focus in [true, false] {
                let mut all = std::collections::HashSet::new();
                for offset in 0..=2 {
                    let l = Layout::new(&rows, active, focus, offset);
                    let mut page = std::collections::HashSet::new();
                    if let Some(i) = l.hero {
                        assert_eq!(rows[i].4, active);
                        page.insert(i);
                        assert_eq!(l.hit(&rows, active, false, 52, HEADER + 92), Hit::One(i));
                        assert_eq!(l.hit(&rows, active, true, 52, HEADER + 20), Hit::None);
                    }
                    for (idx, y) in l.items() {
                        assert!(page.insert(idx));
                        assert!(idx < rows.len());
                        let mid = y + l.row_height() / 2 - 11;
                        assert_eq!(l.hit(&rows, active, false, 90, mid), Hit::Alias(idx));
                        assert_eq!(l.hit(&rows, active, true, 90, mid), Hit::None);
                        assert_eq!(l.hit(&rows, active, false, 291, mid), Hit::One(idx));
                        if rows[idx].0 == "Codex" && rows[idx].4 != active {
                            assert_eq!(l.hit(&rows, active, false, 183, mid), Hit::Switch(idx))
                        }
                    }
                    assert_eq!(page.len(), 6);
                    all.extend(page)
                }
                assert_eq!(all.len(), rows.len());
            }
        }
    }
    #[test]
    fn list_is_default_and_unknown_login_keeps_rows() {
        let rows = data::demo();
        assert!(!prefs::Prefs::parse(&serde_json::json!({})).focus_layout);
        assert!(prefs::Prefs::parse(&serde_json::json!({"layout":"focus"})).focus_layout);
        let l = Layout::new(&rows, "", true, 0);
        assert_eq!(l.hero, None);
        assert_eq!(l.items().count(), rows.len());
        assert_eq!(l.hit(&rows, "", false, 300, 30), Hit::Layout);
        assert_eq!(l.hit(&rows, "", false, 375, 30), Hit::Menu);
    }
}

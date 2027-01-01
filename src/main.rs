#![windows_subsystem = "windows"]
mod avoid;
mod connect;
mod data;
mod dialog;
mod dismiss;
mod events;
mod hover;
mod local;
mod mini;
mod monitor;
mod panels;
mod prefs;
mod render;
mod traymenu;
mod update;
mod webbridge;
mod webhost;
mod webwindow;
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
const HOVER_TIMER: usize = 13;
const MODEL_READY: u32 = WM_APP + 7;
static MODEL: Mutex<Option<(String, String)>> = Mutex::new(None);
struct Completion {
    message: &'static str,
    verified: Option<data::Row>,
}
static JOB: Mutex<Option<local::Outcome<Completion>>> = Mutex::new(None);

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
static RESULT: Mutex<std::collections::VecDeque<monitor::Reading>> =
    Mutex::new(std::collections::VecDeque::new());
struct State {
    popup: traymenu::Popup,
    events: events::Events,
    listening: bool,
    web: webwindow::Browser,
    hover: Option<hover::Hover>,
    mini_open: bool,
    mini_page: usize,
    mini_label_due: Option<i64>,
    notice_error: bool,
    privacy_override: Option<bool>,
    reading_model: bool,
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
    fn dark(&self) -> bool {
        match self.prefs.theme {
            "深色" => true,
            "浅色" => false,
            _ => unsafe { paint::dark() },
        }
    }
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
        self.last_scan = Instant::now();
    }
    fn request_model(&mut self, h: HWND) {
        if self.demo
            || self.mini_open
            || self.events.sleeping()
            || self.reading_model
            || self.prefs.private
            || !self.shown
            || self.web.settings()
        {
            return;
        }
        self.reading_model = true;
        let handle = h as usize;
        let account = self.active.clone();
        thread::spawn(move || {
            let value = local::model();
            *MODEL.lock().unwrap() = Some((account, value));
            unsafe {
                PostMessageW(handle as HWND, MODEL_READY, 0, 0);
            }
        });
    }
    unsafe fn rescan(&mut self, h: HWND) {
        if self.demo || self.job.is_some() || self.events.sleeping() {
            return;
        }
        let previous = self.active.clone();
        self.scan();
        if previous != self.active {
            self.model.clear();
            self.hovered = Hit::None;
            self.down = Hit::None;
            self.update_icon(false);
            self.monitor.login_changed(&self.active, data::now());
            self.schedule(h, None, true);
        } else if !self.prefs.widget {
            self.update_icon(false);
        }
        self.request_model(h);
    }
    unsafe fn privacy(&mut self, h: HWND, private: bool) {
        if self.prefs.private == private {
            return;
        }
        self.prefs.private = private;
        if self.job.is_some() {
            self.privacy_override = Some(private);
        }
        if !self.demo {
            self.model.clear();
        }
        if private && (!self.shown || self.mini_open) && self.web.enabled && !self.web.cold() {
            // Never reuse a hidden compositor frame that still contains names.
            self.web.dispose(h);
        }
        self.request_model(h);
        self.update_icon(true);
        if self.job.is_none() && !self.demo && self.prefs.save().is_err() {
            self.notify_error(h, "隐私设置仅本次生效，未能保存");
        } else {
            self.notify(
                h,
                if private {
                    "隐私模式已开启"
                } else {
                    "隐私模式已关闭"
                },
            );
        }
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        if self.mini_open {
            return mini::hit(self, x, y);
        }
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
        self.notice_error = false;
        self.notice = text.to_string();
        self.web.sync(h);
        SetTimer(h, 4, 4500, None);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn notify_error(&mut self, h: HWND, text: &str) {
        self.notify(h, text);
        self.notice_error = true;
    }
    unsafe fn job<F>(&mut self, h: HWND, title: &'static str, task: F)
    where
        F: FnOnce() -> local::Outcome<&'static str> + Send + 'static,
    {
        self.start_job(h, title, move || {
            task().map(|message| Completion {
                message,
                verified: None,
            })
        })
    }
    unsafe fn start_job<F>(&mut self, h: HWND, title: &'static str, task: F)
    where
        F: FnOnce() -> local::Outcome<Completion> + Send + 'static,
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
        self.web.sync(h);
        self.notice.clear();
        self.notice_error = false;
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
                self.leave = None;
                self.adjust_polling(h);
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
                    self.checked = data::now();
                    self.notify(h, "演示数据已刷新")
                } else if self.busy {
                    self.notify(h, "正在刷新，请稍候")
                } else {
                    self.notice.clear();
                    self.notice_error = false;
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
                if self.job.is_some()
                    || self.login_complete
                    || !webbridge::can_switch(&self.rows[i], &self.active)
                {
                    return;
                }
                if self.events.offline {
                    self.notify_error(h, "网络离线，请先点刷新重试");
                    return;
                }
                let expected = self.active.clone();
                let target = self.rows[i].4.clone();
                let slot = self.rows[i].6;
                // Don't start two queries against the same profile or let an
                // older worker overwrite the response used for validation.
                if self.monitor.pending(&target) {
                    self.notify(h, "目标账号正在刷新，请稍后切换");
                    return;
                }
                if self.demo {
                    self.active = target;
                    self.down = Hit::None;
                    self.hovered = Hit::None;
                    self.update_icon(false);
                    self.notify(h, "演示模式 · 已模拟切换");
                    return;
                }
                self.start_job(h, "正在验证并切换…", move || {
                    let verified = local::switch(slot, &expected, &target)?;
                    Ok(Completion {
                        message: "已切换 · 现有会话可能需重开",
                        verified: Some(verified),
                    })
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
    unsafe fn adjust_polling(&mut self, h: HWND) {
        self.listen_outside(h, self.click_panel());
        SetTimer(
            h,
            2,
            if self.web.hold() || self.pinned || self.click_panel() {
                5000
            } else {
                100
            },
            None,
        );
    }
    unsafe fn place(&mut self, h: HWND) {
        KillTimer(h, HOVER_TIMER);
        // A refresh while settings are open must not replace them with a panel.
        if self.prefs.mini && !self.web.settings() {
            let opening = !self.mini_open;
            self.mini_open = true;
            self.shown = true;
            if opening {
                self.leave = None;
                self.mini_page = 0;
                self.adjust_polling(h);
            }
            mini::show(h, self);
            return;
        }
        if self.mini_open {
            self.hide_mini(h);
        }
        if !self.shown && !self.web.enabled {
            self.scan();
            self.shown = true;
            self.request_model(h);
            self.update_icon(false);
        }
        if self.web.enabled {
            webwindow::Browser::show_panel(self, h);
            return;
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
        self.adjust_polling(h);
        SetTimer(h, 3, 30000, None);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn hide_mini(&mut self, h: HWND) {
        self.mini_open = false;
        self.mini_page = 0;
        self.hovered = Hit::None;
        self.down = Hit::None;
        self.shown = false;
        KillTimer(h, 3);
        ShowWindow(h, SW_HIDE);
        SetTimer(h, 8, 8000, None);
    }
    unsafe fn close(&mut self, h: HWND) {
        self.listen_outside(h, false);
        self.cancel_hover(h);
        self.hovered = Hit::None;
        self.down = Hit::None;
        self.widget.focus = None;
        self.shown = false;
        if self.mini_open {
            self.hide_mini(h);
        } else {
            self.web.hide(h);
        }
        self.pinned = false;
        KillTimer(h, 2);
        KillTimer(h, 3);
        ShowWindow(h, SW_HIDE);
        SetTimer(h, 8, 8000, None);
    }
    unsafe fn menu(&mut self, h: HWND) {
        if self.modal || self.events.sleeping() || self.web.modal {
            return;
        }
        self.cancel_hover(h);
        if self.shown && !self.web.hold() {
            self.close(h);
        }
        if traymenu::open(h, self) {
            return;
        }
        // Preserve the standard, accessible system menu for high contrast,
        // screen readers, and systems where the custom window cannot open.
        let m = CreatePopupMenu();
        let add = |id, t: &str| {
            AppendMenuW(m, MF_STRING, id, wide(t).as_ptr());
        };
        add(1, "立即刷新");
        add(
            35,
            if self.prefs.click_only {
                "改为悬停显示"
            } else {
                "改为点击显示"
            },
        );
        add(
            36,
            if self.prefs.mini {
                "使用完整面板"
            } else {
                "使用 Mini 面板"
            },
        );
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
        if !self.demo && data::root().join("original.dpapi").exists() {
            add(8, "恢复切号前的原始登录");
        }
        for n in 1..=if self.demo {
            0
        } else {
            data::ag_count(&data::read(data::config()))
        } {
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
        if GetCursorPos(&mut pt) == 0 {
            DestroyMenu(m);
            return;
        }
        SetForegroundWindow(h);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
        DestroyMenu(m);
        PostMessageW(h, WM_NULL, 0, 0);
        self.command(h, id)
    }
    unsafe fn command(&mut self, h: HWND, id: i32) {
        if id == 37 {
            PostMessageW(h, OPEN_MENU, 1, 0);
            return;
        }
        if matches!(id, 35 | 36) {
            let (key, value) = if id == 35 {
                ("clickOnly", !self.prefs.click_only)
            } else {
                ("mini", !self.prefs.mini)
            };
            let command = serde_json::json!({"cmd":"pref","key":key,"value":value});
            match webbridge::command(h, self, &command) {
                Ok(_) if !self.web.settings() => self.close(h),
                Ok(_) => self.web.sync(h),
                Err(message) => self.notify_error(h, &message),
            }
            return;
        }
        if id == 32 {
            if !self.modal {
                self.privacy(h, !self.prefs.private);
            }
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
        if self.event(h, msg, w, l) {
            return Some(0);
        }
        match msg {
            WM_INPUT => {
                self.outside_input(h, l);
                return None;
            }
            MODEL_READY => {
                self.reading_model = false;
                let ready = MODEL.lock().unwrap().take();
                if let Some((account, value)) = ready {
                    if account != self.active {
                        self.request_model(h);
                    } else if !self.prefs.private && value != self.model {
                        self.model = value;
                        self.web.sync(h);
                        InvalidateRect(h, null(), 0);
                    }
                }
            }
            WM_TIMER if w == 8 => {
                KillTimer(h, 8);
                if !self.popup.visible()
                    && (!self.shown || (self.web.enabled && !self.mini_open))
                    && !self.modal
                    && (!self.prefs.widget || self.prefs.private)
                {
                    render::release();
                }
            }
            WM_TIMER if w == 7 => self.sync_widget(false),
            avoid::READY => {
                self.widget.bounds.result();
                self.sync_widget(false);
            }
            WM_TIMER if w == avoid::RECHECK => {
                KillTimer(h, w);
                self.widget.bounds.invalidate();
                self.sync_widget(false);
            }
            m if self.widget.bounds.shell != 0 && m == self.widget.bounds.shell => {
                match w as u32 & 0x7fff {
                    HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED => {
                        SetTimer(h, avoid::RECHECK, 650, None);
                    }
                    HSHELL_WINDOWACTIVATED => self.sync_widget(false),
                    _ => {}
                }
            }
            WM_TIMER if w == 4 => {
                self.notice.clear();
                self.notice_error = false;
                self.popup.repaint();
                self.web.sync(h);
                KillTimer(h, 4);
                InvalidateRect(h, null(), 0);
            }
            WM_TIMER if w == 2 && self.modal => {}
            WM_TIMER if w == HOVER_TIMER => self.hover_tick(h),
            WM_MOUSEMOVE => {
                let hit = self.point(l);
                if hit != self.hovered {
                    self.hovered = hit;
                    if self.mini_open {
                        mini::arm_clock(h, self)
                    }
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
                if self.mini_open {
                    mini::arm_clock(h, self)
                }
                InvalidateRect(h, null(), 0);
            }
            WM_SETCURSOR if self.hovered != Hit::None => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return Some(1);
            }
            // The native panel doubles as the hidden tray message window.
            // Ignore late pointer events once dismissed or replaced by WebView2.
            WM_LBUTTONDOWN | WM_LBUTTONUP if !self.shown || IsWindowVisible(h) == 0 => {
                if self.down != Hit::None {
                    self.down = Hit::None;
                    ReleaseCapture();
                }
            }
            WM_LBUTTONDOWN => {
                let target = self.point(l);
                self.down = if self.mini_open {
                    mini::press(target, self.hovered)
                } else {
                    target
                };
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

            WM_TIMECHANGE | WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED => {
                self.widget.bounds.invalidate();
                if msg == WM_TIMECHANGE {
                    self.arm_schedule(h);
                    self.arm_updates(h);
                }
                if self.mini_open {
                    mini::show(h, self);
                }
                self.sync_widget(true);
                self.web.sync(h);
                InvalidateRect(h, null(), 0);
            }
            TRAY if w == 1 && !self.modal => match l as u32 {
                WM_MOUSEMOVE if !self.popup.visible() => self.tray_hover(h),
                WM_LBUTTONUP if self.web.hold() => {
                    SetForegroundWindow(self.web.owner(h));
                }
                WM_LBUTTONUP => {
                    traymenu::close(self);
                    if self.pinned || self.click_panel() {
                        self.close(h)
                    } else {
                        self.cancel_hover(h);
                        self.widget.focus = None;
                        self.pinned = !self.prefs.click_only;
                        self.leave = None;
                        self.adjust_polling(h);
                        GetCursorPos(&mut self.anchor);
                        self.place(h);
                    }
                }
                WM_RBUTTONUP => self.menu(h),
                _ => {}
            },
            WM_TIMER if w == 2 => {
                if !self.demo && !self.events.paused() && self.last_scan.elapsed().as_secs() >= 5 {
                    self.last_scan = Instant::now();
                    self.request_model(h);
                }
                if self.web.hold() || self.pinned || self.down != Hit::None || self.click_panel() {
                    return Some(0);
                }
                let mut pt = zeroed();
                GetCursorPos(&mut pt);
                let mut r = zeroed();
                GetWindowRect(self.web.owner(h), &mut r);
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
                if self.mini_open {
                    mini::tick(h, self);
                } else {
                    InvalidateRect(h, null(), 0);
                }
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
                if !self.events.paused() {
                    self.alerts();
                }
                if self.busy {
                    return Some(0);
                }
                self.rescan(h);
                if self.monitor.failed_save {
                    self.notify_error(h, "仅内存缓存 · 本地保存失败")
                } else if !self.notice_error && self.rows.iter().any(|r| r.7 != [0; 2]) {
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
                self.arm_schedule(h);
                let mut privacy_save_failed = false;
                if !self.demo {
                    self.prefs = prefs::Prefs::load();
                    if let Some(private) = self.privacy_override.take() {
                        self.prefs.private = private;
                        if self.prefs.save().is_err() {
                            privacy_save_failed = true;
                        }
                    }
                }
                self.scan();
                self.model.clear();
                self.request_model(h);
                self.update_icon(false);
                if self.shown && (self.prefs.focus_layout || self.mini_open) {
                    self.place(h);
                }
                let result = JOB.lock().unwrap().take();
                if let Some(outcome) = result {
                    let ok = outcome.is_ok();
                    let (msg, verified) = match outcome {
                        Ok(done) => (done.message, done.verified),
                        Err(m) => (m, None),
                    };
                    let switched = verified.is_some();
                    let changed = verified.as_ref().is_some_and(|r| r.4 != self.active);
                    if let Some(row) = verified {
                        self.hovered = Hit::None;
                        self.down = Hit::None;
                        self.apply_switch(h, row);
                    }
                    if changed {
                        self.notify_error(h, "本机登录已变化，请重新确认");
                    } else if privacy_save_failed {
                        self.notify_error(h, &format!("{msg} · 隐私设置仅本次生效"));
                    } else if !ok {
                        self.notify_error(h, msg)
                    } else {
                        self.notify(h, msg)
                    }
                    if self.pending_login.is_some() {
                        if ok {
                            self.login_complete = true;
                        } else {
                            self.pending_login = None;
                            if !self.modal {
                                PostMessageW(h, OPEN_MENU, 2, 3);
                            }
                        }
                    }
                    if switched && !self.queued {
                        // Discover any newly managed slot, respecting existing deadlines.
                        self.schedule(h, None, true);
                    } else if ok || self.queued {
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
                if self.busy && !self.demo && self.prefs.cache {
                    self.monitor.save()
                }
                traymenu::close(self);
                self.listen_outside(h, false);
                self.events.shutdown(h);
                self.widget.bounds.register(h, false);
                if !self.widget.h.is_null() {
                    DestroyWindow(self.widget.h);
                }
                Shell_NotifyIconW(NIM_DELETE, &self.tray);
                DestroyIcon(self.tray.hIcon);
                PostQuitMessage(0);
            }
            m if m == self.restart => {
                Shell_NotifyIconW(NIM_ADD, &self.tray);
                self.widget.bounds.invalidate();
                self.sync_widget(true);
            }
            _ => return None,
        }
        Some(0)
    }
    unsafe fn scroll(&mut self, h: HWND, up: bool) {
        if self.mini_open {
            mini::scroll(h, self, up);
            return;
        }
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
    // A system menu runs a nested message loop. DefWindowProc(WM_CLOSE)
    // would destroy only the tray window and leave the process running.
    if m == WM_CLOSE && STATE.with(|s| s.try_borrow_mut().is_err()) {
        EndMenu();
        SetTimer(h, 16, 200, None);
        return 0;
    }
    if webwindow::route(h, m, w, l) {
        return 0;
    }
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
            Some((item, state.web.owner(h)))
        });
        if let Some(((provider, id, initial), owner)) = entry {
            let name = if m == EDIT {
                panels::alias(h, &provider, &initial)
            } else {
                None
            };
            let file = if m == PICK {
                dialog::choose(owner)
            } else {
                None
            };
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
    if matches!(m, DONE | LOGGED | MODEL_READY) && STATE.with(|s| s.try_borrow_mut().is_err()) {
        SetTimer(
            h,
            match m {
                DONE => 11,
                LOGGED => 12,
                _ => 15,
            },
            200,
            None,
        );
        return 0;
    }
    if m == WM_TIMER && matches!(w, 11 | 12 | 15 | 16) {
        KillTimer(h, w);
        PostMessageW(
            h,
            match w {
                11 => DONE,
                12 => LOGGED,
                16 => WM_CLOSE,
                _ => MODEL_READY,
            },
            0,
            0,
        );
        return 0;
    }
    STATE
        .with(|s| {
            let mut b = s.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            let result = st.dispatch(h, m, w, l);
            if matches!(m, DONE | LOGGED) {
                st.web.sync(h);
                st.popup.repaint();
            }
            result
        })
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
        let prefs = if demo {
            prefs::Prefs::parse(
                &serde_json::json!({"layout":"focus","widget":std::env::args().any(|a|a=="--widget"),
                "mini":std::env::args().any(|a|a=="--mini"),
                "timeStyle":if std::env::args().any(|a|a=="--countdown"){"countdown"}else{"auto"},
                "dwell":std::env::args().find_map(|arg|arg.strip_prefix("--dwell-ms=")?.parse::<u32>().ok()).unwrap_or(400),
                "clickOnly":std::env::args().any(|a|a=="--click-only")}),
            )
        } else {
            prefs::Prefs::load()
        };
        let use_web = !std::env::args().any(|s| s == "--native") && webhost::init();
        let mut state = State {
            popup: Default::default(),
            events: events::Events::new(h, demo),
            listening: false,
            web: webwindow::Browser::new(use_web),
            hover: None,
            mini_open: false,
            mini_page: 0,
            mini_label_due: None,
            notice_error: false,
            privacy_override: None,
            reading_model: false,
            widget: widget::Bar::new(),
            monitor: if demo || !prefs.cache {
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
                String::new()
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
            prefs,
            alerts: if demo {
                prefs::Alerts::empty()
            } else {
                prefs::Alerts::load()
            },
            ring_value: None,
        };
        if demo {
            state.anchor = POINT {
                x: GetSystemMetrics(SM_CXSCREEN) - 30,
                y: GetSystemMetrics(SM_CYSCREEN) - 5,
            };
            if std::env::args().any(|s| s == "--hover") {
                state.hovered = if state.prefs.mini {
                    Hit::Switch(1)
                } else {
                    Hit::Alias(0)
                };
            }
            if std::env::args().any(|s| s == "--pools") {
                let mut other = state.rows[2].clone();
                other.1 = "账号 01 · Argon".into();
                other.2[0] = Some(data::Meter(64., data::now() + 5320));
                state.rows.insert(3, other);
            }
            if std::env::args().any(|s| s == "--dwell") {
                // Exercise the dwell timer without moving the user's cursor.
                state.pinned = false;
                if GetCursorPos(&mut state.anchor) != 0 {
                    let pt = state.anchor;
                    state.begin_hover(
                        h,
                        RECT {
                            left: pt.x - 8,
                            top: pt.y - 8,
                            right: pt.x + 9,
                            bottom: pt.y + 9,
                        },
                        hover::Origin::Tray,
                    );
                }
            } else if !std::env::args().any(|s| s == "--idle") {
                state.place(h);
            } else {
                state.pinned = false;
            }
            state.update_icon(false);
        } else {
            // A cold start should restore cached readings even when offline.
            state.schedule(h, None, true);
            state.arm_updates(h);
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
        STATE.with(|state| {
            if let Some(mut s) = state.borrow_mut().take() {
                s.web.dispose(h);
            }
        });
        if use_web {
            webhost::uninit();
        }
        render::release();
    }
}

unsafe fn native_update(h: HWND, s: &mut State) {
    s.offset = s.offset.min(s.rows.len().saturating_sub(s.visible()));
    s.hovered = Hit::None;
    s.down = Hit::None;
    s.update_icon(false);
    s.web.sync(h);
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

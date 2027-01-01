//! Short-lived native tray menu. It uses the tray message loop, so account
//! completions and the network watcher keep running while the menu is open.
use super::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const WM_MOUSELEAVE: u32 = 0x02a3;
const W: i32 = 268;
const ITEM: i32 = 34;
const TOP: i32 = 48;
const MORE: i32 = -1;
const LOGINS: i32 = -2;
const BACK: i32 = -3;
const PREV: i32 = -4;
const NEXT: i32 = -5;
const SWITCH: i32 = -6;
const PROFILE: i32 = 500;
const PROFILE_HEIGHT: i32 = 54;
const FEEDBACK: usize = 1;
const AGE: usize = 2;
const PAGE: usize = 7;
const LEFT: i32 = 132;
const SPLIT: i32 = 192;
const RIGHT: i32 = 252;

struct Item {
    y: i32,
    id: i32,
    icon: &'static str,
    label: String,
    // Bind reauthorization to the account shown, even if a background
    // discovery result arrives between pointer-down and pointer-up.
    account: Option<String>,
}
impl Item {
    fn profile(&self) -> bool {
        (PROFILE..=PROFILE + 20).contains(&self.id)
    }
    fn height(&self) -> i32 {
        if self.profile() {
            PROFILE_HEIGHT
        } else {
            ITEM
        }
    }
    fn lookup(&self, rows: &[data::Row]) -> Option<usize> {
        let id = self.account.as_deref()?;
        rows.iter()
            .position(|r| r.0 == "Codex" && !r.4.is_empty() && webbridge::row_id(r) == id)
    }
    fn row(id: i32, icon: &'static str, label: &str) -> Self {
        Self {
            y: 0,
            id,
            icon,
            label: label.into(),
            account: None,
        }
    }
}
fn group(list: &mut Vec<Item>, items: impl IntoIterator<Item = Item>) {
    let mut y = list.last().map_or(TOP, |r| r.y + r.height() + 11);
    for mut item in items {
        item.y = y;
        y += item.height();
        list.push(item);
    }
}

#[derive(Default)]
pub struct Popup {
    hwnd: HWND,
    anchor: (i32, i32),
    dpi: i32,
    page: i32,
    index: usize,
    items: Vec<Item>,
    hot: Option<usize>,
    down: Option<(usize, i32)>,
    keys: bool,
    note: String,
    error: bool,
}

impl Popup {
    unsafe fn flash(&mut self, note: &str, error: bool) {
        self.note = note.into();
        self.error = error;
        SetTimer(self.hwnd, FEEDBACK, if error { 4500 } else { 2300 }, None);
        self.repaint();
    }
    pub unsafe fn repaint(&self) {
        if self.visible() {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    pub fn visible(&self) -> bool {
        !self.hwnd.is_null()
    }
    pub unsafe fn contains(&self, pt: POINT) -> bool {
        let mut r = zeroed();
        self.visible() && GetWindowRect(self.hwnd, &mut r) != 0 && PtInRect(&r, pt) != 0
    }
    fn height(&self) -> i32 {
        self.items.last().map_or(TOP, |r| r.y + r.height() + 8)
            + if self.page == SWITCH { 27 } else { 0 }
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if !(7..W - 7).contains(&x) {
            return None;
        }
        self.items
            .iter()
            .position(|r| (r.y..r.y + r.height()).contains(&y))
    }
    fn point(&self, l: isize) -> (i32, i32) {
        (
            l as i16 as i32 * 96 / self.dpi,
            (l >> 16) as i16 as i32 * 96 / self.dpi,
        )
    }
    fn selected(&self) -> Option<i32> {
        self.hot.map(|i| self.items[i].id)
    }
    fn step(&mut self, step: i32) {
        let count = self.items.len() as i32;
        self.hot = Some(
            (self.hot.map_or(if step > 0 { -1 } else { 0 }, |v| v as i32) + step).rem_euclid(count)
                as usize,
        );
        self.keys = true;
    }
}

fn main_items(switchable: bool) -> Vec<Item> {
    let mut list = vec![];
    let row = Item::row;
    let mut accounts = vec![row(1, "\u{e72c}", "立即刷新")];
    if switchable {
        accounts.push(row(SWITCH, "\u{e8ab}", "切换 Codex"));
    }
    accounts.push(row(37, "\u{e716}", "账号管理"));
    accounts.push(row(31, "\u{e710}", "添加账号"));
    group(&mut list, accounts);
    group(
        &mut list,
        [
            row(36, "\u{e8a7}", "面板样式"),
            row(35, "\u{e962}", "显示方式"),
            row(32, "\u{e72e}", "隐私模式"),
        ],
    );
    group(
        &mut list,
        [
            row(34, "\u{e7f4}", "任务栏小组件"),
            row(9, "\u{e713}", "设置"),
            row(MORE, "\u{e712}", "更多操作"),
        ],
    );
    group(&mut list, [row(4, "\u{e7e8}", "退出 QuotaLeaf")]);
    list
}
fn back(title: &str) -> Vec<Item> {
    let mut b = Item::row(BACK, "\u{e76b}", title);
    b.y = 6;
    vec![b]
}
fn more_items(s: &State) -> Vec<Item> {
    let row = Item::row;
    let mut list = back("更多操作");
    let mut actions = vec![
        row(201, "\u{e721}", "重新检测本机登录"),
        row(7, "\u{e8e5}", "导入或更新 auth.json"),
    ];
    if s.demo
        || data::ag_count(&data::read(data::config())) > 0
        || s.rows.iter().any(|r| r.0 == "Codex" && r.6 > 0)
    {
        actions.push(row(LOGINS, "\u{e77b}", "登录与重新授权"));
    }
    if !s.demo && data::root().join("original.dpapi").exists() {
        actions.push(row(8, "\u{e7a7}", "恢复切号前的原始登录"));
    }
    group(&mut list, actions);
    group(
        &mut list,
        [
            row(33, "\u{e713}", "刷新、隐私与更新"),
            row(2, "\u{e8a5}", "高级配置文件"),
            row(5, "\u{e72e}", "Windows 凭据管理器"),
        ],
    );
    group(&mut list, [row(3, "\u{e897}", "使用说明")]);
    list
}
fn login_items(s: &State, index: usize) -> Vec<Item> {
    let mut list = back("登录与重新授权");
    let mut choices = vec![];
    let n = if s.demo {
        1
    } else {
        data::ag_count(&data::read(data::config()))
    };
    for i in 1..=n {
        choices.push(Item::row(
            100 + i as i32,
            "\u{e77b}",
            &format!("登录 Antigravity {i:02}"),
        ));
    }
    for r in s
        .rows
        .iter()
        .filter(|r| r.0 == "Codex" && (1..=20).contains(&r.6))
    {
        let action = if r.5 { "重新授权" } else { "独立登录" };
        let name = if s.prefs.private {
            format!("账号 {:02}", r.6)
        } else {
            r.display(&s.aliases)
        };
        let mut item = Item::row(
            10 + r.6 as i32,
            "\u{e77b}",
            &format!("{action} · Codex {name}"),
        );
        item.account = Some(webbridge::row_id(r));
        choices.push(item);
    }
    paginate(&mut list, choices, index);
    list
}
fn switch_items(rows: &[data::Row], active: &str, index: usize) -> Vec<Item> {
    let mut list = back("切换 Codex");
    let choices = rows
        .iter()
        .filter(|r| {
            r.0 == "Codex" && !r.4.is_empty() && (r.4 == active || webbridge::can_switch(r, active))
        })
        .map(|r| {
            let mut item = Item::row(PROFILE + r.6 as i32, "", "");
            item.account = Some(webbridge::row_id(r));
            item
        })
        .collect();
    paginate(&mut list, choices, index);
    list
}
fn paginate(list: &mut Vec<Item>, choices: Vec<Item>, index: usize) {
    let len = choices.len();
    group(list, choices.into_iter().skip(index * PAGE).take(PAGE));
    let mut paging = vec![];
    if index > 0 {
        paging.push(Item::row(PREV, "\u{e70e}", "上一页"))
    }
    if (index + 1) * PAGE < len {
        paging.push(Item::row(NEXT, "\u{e70d}", "下一页"))
    }
    group(list, paging);
}

fn bounds(pt: POINT, area: RECT, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let fit = |pos: i32, start: i32, end: i32, len: i32| {
        pos.clamp(start + gap, (end - gap - len).max(start + gap))
    };
    let y = if pt.y - h - gap >= area.top + gap {
        pt.y - h - gap
    } else {
        pt.y + gap
    };
    (
        fit(pt.x - w / 2, area.left, area.right, w),
        fit(y, area.top, area.bottom, h),
    )
}
unsafe fn layout(s: &mut State, page: i32, index: usize, keys: bool) {
    let items = match page {
        MORE => more_items(s),
        LOGINS => login_items(s, index),
        SWITCH => switch_items(&s.rows, &s.active, index),
        _ => main_items(s.rows.iter().any(|r| webbridge::can_switch(r, &s.active))),
    };
    let p = &mut s.popup;
    p.page = page;
    p.index = index;
    p.items = items;
    p.hot = keys.then_some(usize::from(
        page != 0 && page != SWITCH && p.items.len() > 1,
    ));
    p.keys = keys;
    p.down = None;
    p.note.clear();
    KillTimer(p.hwnd, FEEDBACK);
    let anchor = POINT {
        x: p.anchor.0,
        y: p.anchor.1,
    };
    let mon = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut info) == 0 {
        return;
    }
    let area = info.rcWork;
    let (mut x, mut y) = (96, 96);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    p.dpi = (x as i32)
        .min((area.bottom - area.top - 32) * 96 / p.height())
        .min((area.right - area.left - 32) * 96 / W)
        .max(60);
    let px = |v: i32| (v * p.dpi + 48) / 96;
    let (w, ht) = (px(W), px(p.height()));
    let (left, top) = bounds(anchor, area, w, ht, px(6));
    let region = CreateRoundRectRgn(0, 0, w + 1, ht + 1, px(30), px(30));
    if SetWindowRgn(p.hwnd, region, 0) == 0 {
        DeleteObject(region);
    }
    SetWindowPos(
        p.hwnd,
        HWND_TOPMOST,
        left,
        top,
        w,
        ht,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    InvalidateRect(p.hwnd, null(), 0);
}
unsafe fn system_menu() -> bool {
    let mut reader: BOOL = 0;
    let mut contrast = HIGHCONTRASTW::default();
    contrast.cbSize = size_of::<HIGHCONTRASTW>() as u32;
    (SystemParametersInfoW(SPI_GETSCREENREADER, 0, (&mut reader as *mut BOOL).cast(), 0) != 0
        && reader != 0)
        || (SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && contrast.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0)
}
pub(super) unsafe fn open(tray: HWND, s: &mut State) -> bool {
    if s.popup.visible() {
        close(s);
        return true;
    }
    if system_menu() {
        return false;
    }
    let mut anchor = zeroed();
    if GetCursorPos(&mut anchor) == 0 {
        // Automated previews can run without an input desktop. Keep the
        // fallback limited to demo data and never move the system pointer.
        if !s.demo {
            return false;
        }
        anchor = POINT {
            x: GetSystemMetrics(SM_CXSCREEN) - 30,
            y: GetSystemMetrics(SM_CYSCREEN) - 5,
        };
    }
    let instance = GetModuleHandleW(null());
    let cls = wide("QuotaLeafMenu");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window),
        style: CS_DROPSHADOW,
        hInstance: instance,
        lpszClassName: cls.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        cls.as_ptr(),
        wide("QuotaLeaf").as_ptr(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return false;
    }
    s.popup = Popup {
        hwnd,
        anchor: (anchor.x, anchor.y),
        ..Default::default()
    };
    layout(s, 0, 0, false);
    if s.popup.dpi == 0 {
        close(s);
        return false;
    }
    s.listen_outside(tray, true);
    SetTimer(hwnd, AGE, 60_000, None);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
    true
}
pub(super) unsafe fn close(s: &mut State) {
    let hwnd = s.popup.hwnd;
    if hwnd.is_null() {
        return;
    }
    s.popup = Popup::default();
    let h = s.tray.hWnd;
    s.listen_outside(h, s.click_panel());
    DestroyWindow(hwnd);
    SetTimer(h, 8, 8000, None);
}

fn side(id: i32, x: i32) -> Option<bool> {
    if !(LEFT..RIGHT).contains(&x) {
        return None;
    }
    // true means click-only (right) or Mini (left).
    match id {
        35 => Some(x >= SPLIT),
        36 => Some(x < SPLIT),
        _ => None,
    }
}
unsafe fn invoke(s: &mut State, id: i32, x: i32) {
    let tray = s.tray.hWnd;
    let keys = s.popup.keys;
    let index = s.popup.index;
    let page = s.popup.page;
    match id {
        SWITCH if s.prefs.private => s.popup.flash("隐私模式已隐藏", false),
        MORE | LOGINS | SWITCH => layout(s, id, 0, keys),
        PREV => layout(s, page, index.saturating_sub(1), keys),
        NEXT => layout(s, page, index + 1, keys),
        BACK if page != 0 => {
            layout(s, if page == LOGINS { MORE } else { 0 }, 0, false);
            if keys {
                s.popup.keys = true;
                s.popup.hot = s.popup.items.iter().position(|r| r.id == page);
            }
        }
        BACK => close(s),
        32 | 35 | 36 => {
            let (key, current) = match id {
                32 => ("privacy", s.prefs.private),
                35 => ("clickOnly", s.prefs.click_only),
                _ => ("mini", s.prefs.mini),
            };
            let value = side(id, x).unwrap_or(!current);
            if value == current {
                return;
            }
            let cmd = serde_json::json!({"cmd":"pref","key":key,"value":value});
            let result = webbridge::command(tray, s, &cmd);
            match result {
                Err(message) => s.popup.flash(&message, true),
                Ok(_) if id == 32 && s.notice_error => s.popup.flash("隐私仅本次生效", true),
                Ok(_) => s.popup.flash(
                    match (id, value) {
                        (32, true) => "已开启隐私",
                        (32, false) => "已关闭隐私",
                        (35, true) => "已设为点击",
                        (35, false) => "已设为悬停",
                        (36, true) => "已切到 Mini",
                        _ => "已切到完整面板",
                    },
                    false,
                ),
            }
            s.web.sync(tray);
            InvalidateRect(s.popup.hwnd, null(), 0);
        }
        _ => {
            if page == SWITCH && (PROFILE..=PROFILE + 20).contains(&id) {
                let Some(i) = s
                    .popup
                    .items
                    .iter()
                    .find(|r| r.id == id)
                    .and_then(|r| r.lookup(&s.rows))
                else {
                    s.popup.flash("账号已变更，请重开菜单", true);
                    return;
                };
                if s.prefs.private
                    || s.job.is_some()
                    || s.login_complete
                    || !webbridge::can_switch(&s.rows[i], &s.active)
                {
                    return;
                }
                s.popup.note.clear();
                s.click(tray, Hit::Switch(i));
                s.popup.repaint();
                return;
            }
            if (11..=30).contains(&id) {
                let target = s
                    .popup
                    .items
                    .iter()
                    .find(|r| r.id == id)
                    .and_then(|r| r.lookup(&s.rows));
                if target.is_none() {
                    s.popup.flash("账号已变更", true);
                    return;
                }
            }
            if id == 1 {
                if s.busy || s.job.is_some() {
                    return;
                }
                s.notice_error = false;
                s.command(tray, id);
                s.popup.note.clear();
                InvalidateRect(s.popup.hwnd, null(), 0);
                return;
            }
            close(s);
            s.command(tray, id);
        }
    }
}

unsafe fn event(s: &mut State, m: u32, w: usize, l: isize) {
    let p = &mut s.popup;
    let h = p.hwnd;
    match m {
        WM_PAINT => paint::buffered(h, p.dpi.max(1), |v| draw(v, s)),
        WM_TIMER if w == AGE => p.repaint(),
        WM_TIMER if w == FEEDBACK => {
            KillTimer(h, FEEDBACK);
            p.note.clear();
            p.repaint();
        }
        WM_CLOSE | WM_CANCELMODE | WM_DISPLAYCHANGE | WM_DPICHANGED => close(s),
        WM_MOUSEMOVE => {
            let (x, y) = p.point(l);
            let hot = p.hit(x, y);
            if p.hot != hot || p.keys {
                p.hot = hot;
                p.keys = false;
                InvalidateRect(h, null(), 0);
            }
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut t);
        }
        WM_MOUSELEAVE => {
            if !p.keys {
                p.hot = None;
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = p.point(l);
            p.keys = false;
            p.hot = p.hit(x, y);
            if let Some(r) = p.hot.map(|i| &p.items[i]).filter(|r| r.profile()) {
                p.down = None;
                if m != WM_LBUTTONDOWN
                    || !switch_button(r, x, y)
                    || s.prefs.private
                    || s.job.is_some()
                    || s.login_complete
                    || s.events.offline
                    || !r.lookup(&s.rows).is_some_and(|i| {
                        webbridge::can_switch(&s.rows[i], &s.active)
                            && !s.monitor.pending(&s.rows[i].4)
                    })
                {
                    return;
                }
            }
            p.down = p.hot.map(|i| (i, x));
            SetCapture(h);
            InvalidateRect(h, null(), 0);
        }
        WM_CAPTURECHANGED => {
            p.down = None;
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = p.point(l);
            let down = p.down.take();
            ReleaseCapture();
            InvalidateRect(h, null(), 0);
            if let Some((i, from)) = down {
                let id = p.items[i].id;
                if p.items[i].profile() && (m != WM_LBUTTONUP || !switch_button(&p.items[i], x, y))
                {
                    return;
                }
                if p.hit(x, y) == Some(i) && side(id, from) == side(id, x) {
                    invoke(s, id, x);
                }
            }
        }
        WM_KEYDOWN => {
            let key = w as u16;
            p.keys = true;
            let id = p.selected();
            InvalidateRect(h, null(), 0);
            match key {
                VK_ESCAPE | VK_BACK => invoke(s, BACK, 0),
                VK_F5 => invoke(s, 1, 0),
                VK_UP => p.step(-1),
                VK_DOWN | VK_TAB => p.step(if key == VK_TAB && GetKeyState(VK_SHIFT.into()) < 0 {
                    -1
                } else {
                    1
                }),
                VK_HOME => p.hot = Some(0),
                VK_END => p.hot = Some(p.items.len() - 1),
                VK_LEFT | VK_RIGHT if matches!(id, Some(35 | 36)) => {
                    invoke(s, id.unwrap(), if key == VK_LEFT { LEFT } else { SPLIT })
                }
                VK_LEFT if p.page != 0 => invoke(s, BACK, 0),
                VK_RIGHT if matches!(id, Some(MORE | LOGINS | SWITCH | NEXT)) => {
                    invoke(s, id.unwrap(), 0)
                }
                VK_RETURN | VK_SPACE if l & (1 << 30) == 0 => {
                    if let Some(id) = id {
                        invoke(s, id, 0)
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}
unsafe extern "system" fn window(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_ERASEBKGND => return 1,
        WM_ACTIVATE if w as u16 == WA_INACTIVE as u16 => {
            PostMessageW(h, WM_CLOSE, 0, 0);
            return 0;
        }
        WM_TIMER | WM_PAINT | WM_CLOSE | WM_CANCELMODE | WM_MOUSEMOVE | WM_MOUSELEAVE
        | WM_CAPTURECHANGED | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_LBUTTONDOWN | WM_LBUTTONUP
        | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_KEYDOWN => {}
        _ => return DefWindowProcW(h, m, w, l),
    }
    STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            if m == WM_CLOSE {
                PostMessageW(h, m, w, l);
            }
            return;
        };
        if let Some(s) = state.as_mut().filter(|s| s.popup.hwnd == h) {
            event(s, m, w, l)
        }
    });
    0
}

fn switch_button(item: &Item, x: i32, y: i32) -> bool {
    (192..252).contains(&x) && (-13..13).contains(&(y - item.y - PROFILE_HEIGHT / 2))
}
fn reading_status(rows: &[data::Row], now: i64) -> Option<&'static str> {
    let mut live = false;
    let mut missing = false;
    let mut cached = false;
    for r in rows.iter().filter(|r| !r.4.is_empty()) {
        let mut empty = true;
        for k in 0..2 {
            if paint::remaining(r, k, now).is_some() {
                empty = false;
                cached |= r.7[k] > 0;
                live |= r.7[k] == 0;
            }
        }
        missing |= empty;
    }
    match (live, cached, missing) {
        (false, true, _) => Some("仅有缓存"),
        (false, false, true) => Some("暂无有效读数"),
        (true, true, _) => Some("部分为缓存"),
        (true, _, true) => Some("部分暂无数据"),
        _ => None,
    }
}
fn status(s: &State) -> (String, bool) {
    if !s.popup.note.is_empty() {
        return (s.popup.note.clone(), s.popup.error);
    }
    if s.events.offline {
        return (
            if s.busy {
                "正在重连…"
            } else {
                "网络离线"
            }
            .into(),
            true,
        );
    }
    if let Some(job) = s.job {
        return (job.into(), false);
    }
    if s.busy {
        return ("正在刷新…".into(), false);
    }
    if s.notice_error {
        return (s.notice.clone(), true);
    }
    if s.notice.starts_with("已切换") || s.notice.contains("已模拟切换") {
        return ("切换成功".into(), false);
    }
    if let Some(note) = reading_status(&s.rows, data::now()) {
        return (note.into(), true);
    }
    if s.notice == "演示数据已刷新" || s.notice == "额度已更新" {
        return ("已更新".into(), false);
    }
    let latest = if s.demo {
        Some(s.checked)
    } else {
        s.monitor
            .health
            .values()
            .map(|h| h.last)
            .filter(|t| *t > 0)
            .max()
    };
    (
        latest
            .map(|t| format!("{}更新", monitor::age(t)))
            .unwrap_or_else(|| "暂无读数".into()),
        false,
    )
}
unsafe fn draw(v: &render::Surface, s: &State) {
    let p = &s.popup;
    let dark = s.dark();
    let (bg, ink, dim, line, accent, tint, track, selected, border) = if dark {
        (
            0x222933, 0xf4f6fb, 0xbac5d5, 0x39424e, 0x6ee4c4, 0x34465a, 0x171e28, 0x425366,
            0x475261,
        )
    } else {
        (
            0xfafcfe, 0x182437, 0x56647a, 0xe1e6ed, 0x006e57, 0xe6effc, 0xe8edf3, 0xffffff,
            0xd7dfe9,
        )
    };
    v.rect(0, 0, W + 1, p.height() + 1, 0, border);
    v.rect(1, 1, W - 2, p.height() - 2, 14, bg);
    let warning = if dark { 0xffa69b } else { 0xab352e };
    let (note, error) = status(s);
    let note_color = if error {
        warning
    } else if p.note.is_empty() {
        dim
    } else {
        accent
    };
    if p.page == 0 {
        v.leaf(26, 24, 10);
        v.text(45, 23, 107, 16, 650, ink, false, "QuotaLeaf");
        let width = v.measure(&note, 12, 500).min(118);
        v.text(
            W - 21 - width,
            24,
            width + 4,
            12,
            500,
            note_color,
            false,
            &note,
        );
        v.rect(16, 43, W - 32, 1, 0, line);
    } else if p.page == SWITCH {
        let purpose = "已打开的会话可能需要重开";
        let feedback = if !p.note.is_empty() {
            p.note.as_str()
        } else if let Some(job) = s.job {
            job
        } else if !s.notice.is_empty() {
            &s.notice
        } else if s.events.offline || s.busy {
            &note
        } else {
            purpose
        };
        v.rect(16, p.height() - 32, W - 32, 1, 0, line);
        v.text(
            10,
            p.height() - 17,
            W - 20,
            12,
            450,
            if error && feedback != purpose {
                warning
            } else {
                dim
            },
            true,
            feedback,
        );
    }
    for (i, r) in p.items.iter().enumerate() {
        let y = r.y;
        let cy = y + r.height() / 2;
        if i > 0 && y > p.items[i - 1].y + p.items[i - 1].height() {
            v.rect(16, y - 6, W - 32, 1, 0, line)
        }
        let hot = Some(i) == p.hot;
        let pressed = p.down.is_some_and(|(idx, _)| i == idx);
        let disabled =
            (r.id == 1 && (s.busy || s.job.is_some())) || (r.id == SWITCH && s.prefs.private);
        let special = matches!(r.id, 35 | 36 | 32) || r.profile();
        let hover = if dark { 0x285caf } else { 0x2167ce };
        let fill = if special { tint } else { hover };
        if hot && !disabled {
            v.rect(
                7,
                y + 1,
                W - 14,
                r.height() - 2,
                8,
                if pressed {
                    paint::mix(fill, ink, 0.1)
                } else {
                    fill
                },
            );
        }
        if r.profile() {
            let Some(idx) = r.lookup(&s.rows).filter(|_| !s.prefs.private) else {
                v.text(
                    18,
                    cy,
                    W - 36,
                    13,
                    500,
                    dim,
                    false,
                    if s.prefs.private {
                        "账号已隐藏"
                    } else {
                        "账号已变更，请重新打开菜单"
                    },
                );
                continue;
            };
            let row = &s.rows[idx];
            let current = row.4 == s.active;
            let now = data::now();
            let values = [0, 1].map(|k| paint::remaining(row, k, now));
            let hues = if dark {
                [0x50dbb4, 0x78afff]
            } else {
                [0x0db68b, 0x428afb]
            };
            let colors = [0, 1].map(|k| {
                if row.7[k] > 0 {
                    dim
                } else if values[k].is_some_and(|n| n < 10.) {
                    warning
                } else {
                    hues[k]
                }
            });
            v.rings(
                32,
                cy,
                15,
                values,
                colors,
                if dark { 0x485463 } else { 0xd6e2ec },
                if hot { tint } else { bg },
                current.then_some(hues[0]),
            );
            v.text(
                57,
                cy - 10,
                131,
                14,
                600,
                ink,
                false,
                &row.display(&s.aliases),
            );
            for k in 0..2 {
                let pct = values[k].map_or_else(
                    || "—".into(),
                    |n| format!("{}%", if n < 10. { n.floor() } else { n.round() }),
                );
                let cached = row.7[k] > 0;
                let text = format!("{} {}{}", row.3[k], if cached { "≈" } else { "" }, pct);
                v.text(
                    57 + k as i32 * 66,
                    cy + 10,
                    66,
                    12,
                    500,
                    if !cached && values[k].is_some_and(|n| n < 10.) {
                        warning
                    } else {
                        dim
                    },
                    false,
                    &text,
                );
            }
            let pending = s.monitor.pending(&row.4);
            let enabled = !pending
                && !s.events.offline
                && s.job.is_none()
                && !s.login_complete
                && webbridge::can_switch(row, &s.active);
            let title = if current {
                "当前"
            } else if pending {
                "刷新中"
            } else if enabled {
                "切换"
            } else {
                "不可用"
            };
            if enabled {
                v.rect(192, cy - 13, 60, 26, 10, if hot { accent } else { tint });
            }
            v.text(
                192,
                cy - 1,
                60,
                12,
                600,
                if hot && enabled {
                    bg
                } else if current || enabled {
                    accent
                } else {
                    dim
                },
                true,
                title,
            );
            continue;
        }
        let lit = hot && !special && !disabled;
        let fg = if lit {
            0xffffff
        } else if disabled {
            dim
        } else {
            ink
        };
        let hint = if lit { 0xffffff } else { dim };
        v.text(
            14,
            cy,
            24,
            15,
            400,
            if hot && special { accent } else { hint },
            true,
            r.icon,
        );
        let label = if r.id == 1 && disabled {
            "正在处理…"
        } else {
            &r.label
        };
        v.text(
            45,
            cy - 1,
            if special { 85 } else { W - 63 },
            if r.id == BACK { 15 } else { 14 },
            if r.id == BACK { 600 } else { 450 },
            fg,
            false,
            label,
        );
        match r.id {
            BACK if p.page != SWITCH
                && (!p.note.is_empty()
                    || s.busy
                    || s.notice_error
                    || s.notice == "演示数据已刷新"
                    || s.notice == "额度已更新") =>
            {
                v.text(
                    163,
                    cy,
                    88,
                    11,
                    500,
                    if lit { hint } else { note_color },
                    true,
                    &note,
                )
            }
            SWITCH => {
                if s.prefs.private {
                    v.text(W - 68, cy, 54, 12, 450, hint, true, "已隐藏");
                } else {
                    if let Some(row) = s.rows.iter().find(|r| r.0 == "Codex" && r.4 == s.active) {
                        let alias = row.display(&s.aliases);
                        let width = v.measure(&alias, 12, 450).min(84);
                        v.text(
                            W - 43 - width,
                            cy - 1,
                            width + 3,
                            12,
                            450,
                            hint,
                            false,
                            &alias,
                        );
                    }
                    v.text(W - 36, cy, 22, 11, 500, hint, true, "\u{e76c}");
                }
            }
            1 => v.text(W - 47, cy, 32, 12, 500, hint, true, "F5"),
            37 if !s.prefs.private => {
                let count = webbridge::rows(s).count();
                let text = format!("{count} 个账号");
                let width = v.measure(&text, 12, 450);
                v.text(
                    W - 19 - width,
                    cy - 1,
                    width + 3,
                    12,
                    450,
                    hint,
                    false,
                    &text,
                );
            }
            34 => {
                let mode = if s.prefs.private {
                    "已隐藏"
                } else if s.prefs.widget {
                    "已开启"
                } else {
                    "已关闭"
                };
                v.text(W - 55, cy - 1, 40, 12, 450, hint, false, mode);
            }
            MORE | LOGINS => v.text(W - 36, cy, 22, 11, 500, hint, true, "\u{e76c}"),
            35 | 36 => {
                let (labels, first) = if r.id == 36 {
                    (["Mini", "完整"], s.prefs.mini)
                } else {
                    (["悬停", "点击"], !s.prefs.click_only)
                };
                v.rect(LEFT, cy - 13, RIGHT - LEFT, 26, 8, track);
                let x = if first { LEFT } else { SPLIT };
                v.rect(x + 2, cy - 10, 56, 22, 6, paint::mix(track, ink, 0.10));
                v.rect(x + 2, cy - 11, 56, 22, 6, selected);
                for j in 0..2 {
                    let on = (j == 0) == first;
                    v.text(
                        LEFT + j * 60,
                        cy - 1,
                        60,
                        12,
                        if on { 600 } else { 450 },
                        if on { accent } else { dim },
                        true,
                        labels[j as usize],
                    );
                }
            }
            32 => {
                let on = s.prefs.private;
                v.rect(
                    RIGHT - 34,
                    cy - 10,
                    34,
                    20,
                    10,
                    if on {
                        0x009f79
                    } else if dark {
                        0x566477
                    } else {
                        0xb9c3d1
                    },
                );
                v.rect(
                    RIGHT - if on { 18 } else { 32 },
                    cy - 8,
                    16,
                    16,
                    8,
                    0xffffff,
                );
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_fits_corners_and_negative_monitor_origins() {
        for x in [-1920, 0] {
            let area = RECT {
                left: x,
                top: 0,
                right: x + 1920,
                bottom: 1032,
            };
            for point in [
                POINT { x, y: 0 },
                POINT {
                    x: x + 1919,
                    y: 1079,
                },
            ] {
                let (l, t) = bounds(point, area, 402, 644, 9);
                assert!(l >= x && l + 402 <= x + 1920 && t >= 0 && t + 644 <= 1032);
            }
        }
    }
    #[test]
    fn switching_is_bound_to_a_visible_button_and_the_original_login() {
        let mut rows = data::demo();
        let list = switch_items(&rows, &rows[0].4, 0);
        assert_eq!(list.len(), 3);
        let backup = &list[2];
        assert_eq!(backup.lookup(&rows), Some(1));
        assert!(!switch_button(backup, 120, backup.y + 27));
        assert!(!switch_button(backup, 220, backup.y + 1));
        assert!(switch_button(backup, 220, backup.y + 27));
        rows.swap(0, 1);
        assert_eq!(backup.lookup(&rows), Some(0));
        rows[0].6 += 1;
        assert_eq!(backup.lookup(&rows), None);
        rows[0].6 -= 1;
        rows[0].4 = "other".into();
        assert_eq!(backup.lookup(&rows), None);
        assert!(main_items(true).iter().any(|r| r.id == SWITCH));
        assert!(!main_items(false).iter().any(|r| r.id == SWITCH));
    }
    #[test]
    fn cached_and_missing_results_do_not_report_a_full_update() {
        let mut rows = data::demo();
        let now = data::now();
        assert_eq!(reading_status(&rows, now), None);
        rows[1].2 = [None, None];
        assert_eq!(reading_status(&rows, now), Some("部分暂无数据"));
        rows[0].7[0] = 1;
        assert_eq!(reading_status(&rows, now), Some("部分为缓存"));
        rows.truncate(1);
        rows[0].7[1] = 2;
        assert_eq!(reading_status(&rows, now), Some("仅有缓存"));
        rows[0].7 = [0, 0];
        assert_eq!(reading_status(&rows, now + 900000), Some("暂无有效读数"));
    }
    #[test]
    fn menu_navigation_and_segments() {
        let mut p = Popup {
            items: main_items(false),
            ..Default::default()
        };
        assert_eq!(p.hit(30, TOP), Some(0));
        assert_eq!(p.hit(30, TOP + ITEM * 3 + 5), None);
        p.step(-1);
        assert_eq!(p.selected(), Some(4));
        p.step(1);
        assert_eq!(p.selected(), Some(1));
        assert_eq!(side(36, LEFT), Some(true));
        assert_eq!(side(35, LEFT), Some(false));
        assert_eq!(side(35, SPLIT), Some(true));
        assert_eq!(side(36, SPLIT), Some(false));
    }
}

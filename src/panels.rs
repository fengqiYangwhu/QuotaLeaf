//! Native, DPI-scaled preferences and alias editor. No persistent UI worker.
use super::*;
use crate::{
    data::Row,
    paint::{mix, rgb},
    prefs::Prefs,
};
use serde_json::Value;
use std::collections::HashSet;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    General,
    Widget,
    Smart,
    Health(usize),
    Accounts,
    Add,
    Remove(usize),
    Hidden,
    Alias,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Action {
    #[default]
    None,
    Close,
    Save,
    Page(Page),
    Interval(u32),
    Ring(usize),
    Mode(bool),
    Layout(bool),
    Mini(bool),
    ClickOnly(bool),
    Style(usize),
    Select(usize),
    DefaultAccounts,
    Shift(i32),
    Low,
    Adaptive,
    Private,
    Updates,
    Check(bool),
    One(usize),
    Rate(usize, u64),
    Reset,
    Startup,
    Prev,
    Next,
    Rename(usize),
    Move(usize, bool),
    Command(i32),
    Confirm(usize),
    Forget,
    Restore(usize),
}
#[derive(Clone, Copy)]
struct Area(i32, i32, i32, i32);
struct Panel {
    page: Page,
    prefs: Prefs,
    aliases: Value,
    rows: Vec<Row>,
    active: String,
    auto: bool,
    demo: bool,
    provider: String,
    input: String,
    font: HFONT,
    brush: HBRUSH,
    dpi: i32,
    hover: Action,
    press: Action,
    controls: Vec<(Area, Action)>,
    first: usize,
    command: i32,
    msg: String,
    forget: bool,
    refresh: bool,
    installed: [bool; 6],
    scanning: bool,
}
impl Panel {
    fn new(page: Page) -> Self {
        Self {
            page,
            prefs: Prefs::load(),
            aliases: Value::Null,
            rows: vec![],
            active: String::new(),
            auto: prefs::startup(),
            demo: false,
            provider: String::new(),
            input: String::new(),
            font: null_mut(),
            brush: null_mut(),
            dpi: 96,
            hover: Action::None,
            press: Action::None,
            controls: vec![],
            first: 0,
            command: 0,
            msg: String::new(),
            forget: false,
            refresh: false,
            installed: [false; 6],
            scanning: false,
        }
    }
    fn size(&self) -> (i32, i32) {
        if self.page == Page::Alias {
            (398, 244)
        } else {
            (508, 515)
        }
    }
    fn hit(&self, l: isize) -> Action {
        let x = (l as i16 as i32) * 96 / self.dpi;
        let y = ((l >> 16) as i16 as i32) * 96 / self.dpi;
        self.controls
            .iter()
            .rev()
            .find(|(Area(a, b, w, h), _)| x >= *a && x < a + w && y >= *b && y < b + h)
            .map_or(Action::None, |v| v.1)
    }
    fn persist(&self) -> local::Outcome<()> {
        if self.demo {
            Ok(())
        } else {
            self.prefs.save()
        }
    }
    fn order(&mut self) {
        self.prefs.order = self.rows.iter().map(Row::uid).collect();
    }
    fn list_len(&self) -> usize {
        if self.page == Page::Hidden {
            self.prefs.removed.len()
        } else {
            self.rows.len()
        }
    }
    fn sync_rows(&mut self, state: &State) {
        let mut rows = state.rows.clone();
        self.prefs.sort(&mut rows);
        let mut seen = HashSet::new();
        rows.retain(|r| r.0 != "QuotaLeaf" && seen.insert(r.uid()));
        self.active = state.active.clone();
        self.rows = rows;
    }
    fn scan_result(&mut self, state: &State) {
        self.scanning = false;
        self.sync_rows(state);
        self.installed = connect::availability();
        if matches!(self.page, Page::Accounts | Page::Add) {
            self.to(if self.rows.is_empty() {
                Page::Add
            } else {
                Page::Accounts
            });
        }
        self.msg = if self.rows.is_empty() {
            if state.rows.iter().any(|r| r.1 == "配置格式错误") {
                "配置格式错误，请检查高级配置".into()
            } else {
                "未检测到登录，请选择服务添加账号".into()
            }
        } else {
            format!("检测完成 · 正在监控 {} 个账号", self.rows.len())
        };
    }
    fn to(&mut self, page: Page) {
        self.controls.clear();
        self.page = page;
        self.first = 0;
        self.hover = Action::None;
        self.forget = false;
    }
    fn remove(&mut self, i: usize) -> local::Outcome<()> {
        let r = &self.rows[i];
        let uid = r.uid();
        let del = self.forget && r.0 == "Codex" && r.6 > 0 && !r.4.is_empty();
        let prefs = self.prefs.clone();
        self.prefs.removed.push(uid.clone());
        self.prefs.order.retain(|k| k != &uid);
        self.persist()?;
        if del && !self.demo {
            let forget = || -> local::Outcome<()> {
                let _guard = data::PROFILE_IO
                    .try_write()
                    .map_err(|_| "正在查询，请稍后再试")?;
                if local::active() == r.4 || local::info(r.6).0 != r.4 {
                    return Err("登录状态发生变化，请刷新");
                }
                let path = local::slot(r.6);
                if path.canonicalize().ok()
                    == local::live_home().join("auth.json").canonicalize().ok()
                {
                    return Err("不能删除当前登录");
                }
                std::fs::remove_file(path).map_err(|_| "无法删除本地授权")
            };
            if let Err(msg) = forget() {
                self.prefs = prefs;
                self.persist()?;
                return Err(msg);
            }
        }
        self.rows.remove(i);
        self.refresh = true;
        self.to(Page::Accounts);
        self.msg = "已从监控列表移除".into();
        Ok(())
    }
    unsafe fn act(&mut self, h: HWND, action: Action) -> local::Outcome<()> {
        self.msg.clear();
        let old = self.prefs.clone();
        match action {
            Action::Close => {
                EndDialog(h, 2);
                return Ok(());
            }
            Action::Save => {
                if self.page == Page::Alias {
                    let mut b = [0u16; 66];
                    let n = GetDlgItemTextW(h, 101, b.as_mut_ptr(), 65);
                    self.input = String::from_utf16_lossy(&b[..n as usize]).trim().into();
                }
                EndDialog(h, 1);
                return Ok(());
            }
            Action::Page(p) => {
                self.to(p);
                if matches!(p, Page::Smart | Page::Health(_)) {
                    SetTimer(h, 21, 350, None);
                }
            }
            Action::Prev => self.first = self.first.saturating_sub(5),
            Action::Next => {
                if self.first + 5 < self.list_len() {
                    self.first += 5
                }
            }
            Action::Interval(v) => self.prefs.interval = v,
            Action::Ring(v) => self.prefs.ring = v,
            Action::Layout(v) => self.prefs.focus_layout = v,
            Action::Mini(v) => self.prefs.mini = v,
            Action::ClickOnly(v) => self.prefs.click_only = v,
            Action::Mode(v) => {
                self.prefs.widget = v;
                self.msg = if self.prefs.private {
                    "隐私模式下仅显示静态图标"
                } else if v {
                    "小组件已开启，右键组件可调整样式"
                } else {
                    "仅显示当前 Codex 账号"
                }
                .into();
            }
            Action::Style(v) => {
                self.prefs.style = v;
            }
            Action::Shift(v) => self.prefs.shift = (self.prefs.shift + v).clamp(0, 8000),
            Action::DefaultAccounts => self.prefs.selection.clear(),
            Action::Select(i) => {
                let mut keys: Vec<_> = widget::selected(&self.rows, &self.prefs)
                    .iter()
                    .map(|&j| self.rows[j].4.clone())
                    .collect();
                let id = &self.rows[i].4;
                if keys.contains(id) {
                    keys.retain(|k| k != id)
                } else {
                    keys.push(id.clone())
                }
                if keys.is_empty() {
                    self.msg = "请至少保留一个账号".into()
                } else {
                    self.prefs.selection = keys
                }
            }
            Action::Adaptive => self.prefs.adaptive = !self.prefs.adaptive,
            Action::Private => self.prefs.private = !self.prefs.private,
            Action::Updates => self.prefs.updates = !self.prefs.updates,
            Action::Check(install) => {
                if self.demo {
                    self.msg = "演示模式不检查更新".into()
                } else {
                    update::check(true, install);
                    SetTimer(h, 21, 350, None);
                }
            }
            Action::One(i) => {
                if self.demo {
                    self.msg = "演示数据已刷新".into()
                } else {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.schedule(GetWindow(h, GW_OWNER), Some(&self.rows[i].4), false)
                        }
                    });
                    self.msg = "正在刷新此账号…".into();
                    SetTimer(h, 21, 350, None);
                }
            }
            Action::Rate(i, n) => {
                let id = &self.rows[i].4;
                if n == 0 {
                    self.prefs.rates.as_object_mut().unwrap().remove(id);
                } else {
                    self.prefs.rates[id] = n.into()
                }
            }
            Action::Low => self.prefs.low = !self.prefs.low,
            Action::Reset => self.prefs.recovered = !self.prefs.recovered,
            Action::Startup => {
                if !self.demo {
                    prefs::set_startup(!self.auto)?
                }
                self.auto = !self.auto;
                self.msg = "已保存".into();
            }
            Action::Move(i, up) => {
                let to = if up { i.saturating_sub(1) } else { i + 1 };
                if to < self.rows.len() {
                    self.rows.swap(i, to);
                    self.order();
                    self.first = to / 5 * 5;
                    if let Err(e) = self.persist() {
                        self.rows.swap(i, to);
                        self.prefs = old;
                        return Err(e);
                    }
                    self.msg = "顺序已保存".into();
                    return Ok(());
                }
            }
            Action::Rename(i) => {
                if self.prefs.private {
                    return Err("隐私模式已隐藏别名");
                }
                let r = &self.rows[i];
                if let Some(v) = alias(h, &r.0, self.aliases[&r.4].as_str().unwrap_or("")) {
                    if !self.demo {
                        local::rename(&r.4, &v)?;
                    }
                    self.aliases[&r.4] = Value::String(v);
                    self.msg = "别名已保存".into();
                }
            }
            Action::Forget => self.forget = !self.forget,
            Action::Confirm(i) => return self.remove(i),
            Action::Restore(i) => {
                self.prefs.removed.remove(i);
                self.refresh = true;
                self.to(Page::Accounts);
                self.msg = "关闭设置后重新查询".into();
            }
            Action::Command(id) => {
                if self.demo {
                    self.msg = "演示模式不会修改登录或打开外部程序".into()
                } else if (300..=305).contains(&id) {
                    connect::open_guide((id - 300) as usize);
                    self.msg = "安装后点击「检测本机」，或重启组件".into();
                } else if id == 201 {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            if !st.busy {
                                st.refresh(GetWindow(h, GW_OWNER))
                            }
                        }
                    });
                    self.scanning = true;
                    self.msg = "正在检测本机登录…".into();
                    SetTimer(h, 20, 250, None);
                } else {
                    self.command = id;
                    EndDialog(h, 1);
                    return Ok(());
                }
            }
            _ => {}
        }
        if old != self.prefs {
            if let Err(e) = self.persist() {
                self.prefs = old;
                return Err(e);
            }
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.prefs = self.prefs.clone();
                    if old.focus_layout != self.prefs.focus_layout {
                        st.offset = 0;
                        st.hovered = Hit::None;
                        if st.shown {
                            st.place(GetWindow(h, GW_OWNER))
                        }
                    }
                    if self.prefs.private != old.private
                        || self.prefs.widget != old.widget
                        || self.prefs.style != old.style
                        || self.prefs.selection != old.selection
                        || self.prefs.shift != old.shift
                        || self.prefs.ring != old.ring
                    {
                        st.update_icon(true);
                        InvalidateRect(GetWindow(h, GW_OWNER), null(), 0);
                    }
                    if old.rates != self.prefs.rates
                        || old.interval != self.prefs.interval
                        || old.adaptive != self.prefs.adaptive
                    {
                        for (key, health) in &mut st.monitor.health {
                            if !matches!(action,Action::Rate(i,_) if self.rows[i].4!=*key) {
                                let subset = st
                                    .rows
                                    .iter()
                                    .filter(|r| r.4 == *key)
                                    .cloned()
                                    .collect::<Vec<_>>();
                                health.next =
                                    data::now() + health.delay(&st.prefs, key, &subset, data::now())
                            }
                        }
                    }
                    st.arm_schedule(st.tray.hWnd);
                    st.arm_updates(st.tray.hWnd);
                }
            });
            if !self.demo && !old.updates && self.prefs.updates {
                SetTimer(h, 21, 350, None);
            }
            if self.msg.is_empty() {
                self.msg = "已保存".into()
            }
        }
        Ok(())
    }
}

pub fn add_ag(linked: bool) -> local::Outcome<&'static str> {
    let cfg = data::read(data::config());
    let previous = cfg["agy_profiles"].as_u64().unwrap_or(1).clamp(1, 10) as usize;
    let index = if !linked
        && previous == 1
        && !connect::signed_ag(1)
        && !prefs::Prefs::load()
            .removed
            .contains(&"agy:账号 01".to_owned())
    {
        1
    } else {
        previous + 1
    };
    if index > 10 {
        return Err("最多 10 个 Antigravity 账号");
    }
    if !data::login_ag(index) {
        return Err("登录失败，请检查 agy");
    }
    let mut cfg = data::read(data::config());
    if !cfg.is_object() {
        return Err("配置格式有误");
    }
    cfg["antigravity"] = true.into();
    cfg["agy_profiles"] = index.into();
    local::write_atomic(&data::config(), &serde_json::to_vec_pretty(&cfg).unwrap())?;
    Ok("已添加 Antigravity")
}
pub unsafe fn settings(h: HWND, page: usize, reason: isize) {
    let panel = STATE.with(|s| {
        let mut b = s.try_borrow_mut().ok()?;
        let state = b.as_mut()?;
        if state.modal {
            return None;
        }
        if state.job.is_some() {
            state.notify(h, "请等待账号操作完成");
            return None;
        }
        let mut p = Panel::new(match page {
            1 => Page::Accounts,
            2 => Page::Add,
            3 => Page::Smart,
            4 => Page::Widget,
            _ => Page::General,
        });
        p.installed = if state.demo {
            [true, true, true, false, true, false]
        } else {
            connect::availability()
        };
        p.prefs = state.prefs.clone();
        p.demo = state.demo;
        p.aliases = state.aliases.clone();
        p.sync_rows(state);
        let count = p.rows.len();
        p.msg = match reason {
            2 if count == 0 => "尚未检测到账号，请重新检测".into(),
            2 => format!("已完成授权 · 正在监控 {count} 个账号"),
            3 => state.notice.clone(),
            _ => String::new(),
        };
        if reason == 4 || (state.busy && count == 0 && reason == 0) {
            if state.busy {
                p.scanning = true;
                p.msg = "正在检测本机登录…".into()
            } else {
                p.scan_result(state)
            }
        }
        state.modal = true;
        Some(p)
    });
    let Some(mut p) = panel else { return };
    show(h, &mut p);
    STATE.with(|s| {
        let mut b = s.borrow_mut();
        let state = b.as_mut().unwrap();
        state.modal = false;
        if !state.shown {
            SetTimer(h, 8, 8000, None);
        }
        state.leave = None;
        state.prefs = p.prefs;
        state.aliases = p.aliases;
        state.prefs.sort(&mut state.rows);
        state.down = Hit::None;
        state.hovered = Hit::None;
        state.offset = 0;

        state.update_icon(false);
        if state.shown {
            state.place(h)
        }
        if p.command != 0 {
            state.command(h, p.command)
        }
        if p.refresh {
            if state.busy {
                state.queued = true
            } else {
                state.refresh(h)
            }
        }
    });
}
pub unsafe fn alias(owner: HWND, provider: &str, initial: &str) -> Option<String> {
    let mut p = Panel::new(Page::Alias);
    p.provider = provider.to_owned();
    p.input = initial.into();
    if show(owner, &mut p) == 1 {
        Some(p.input)
    } else {
        None
    }
}
unsafe fn show(owner: HWND, p: &mut Panel) -> isize {
    let style = WS_POPUP | WS_CLIPCHILDREN | DS_CENTER as u32;
    let mut template = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        180,
        112,
        0,
        0,
    ];
    template.extend(wide(if p.page == Page::Alias {
        "QuotaLeaf · 账号别名"
    } else {
        "QuotaLeaf · 设置"
    }));
    let cell = RefCell::new(p);
    let res = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        template.as_ptr().cast(),
        owner,
        Some(panel_proc),
        (&cell as *const RefCell<&mut Panel>) as isize,
    );
    let p = cell.into_inner();
    if !p.font.is_null() {
        DeleteObject(p.font);
    }
    if !p.brush.is_null() {
        DeleteObject(p.brush);
    }
    res
}
unsafe extern "system" fn panel_proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<&mut Panel>;
    if ptr.is_null() {
        return 0;
    }
    let Ok(mut state) = (*ptr).try_borrow_mut() else {
        return 0;
    };
    let p = &mut **state;
    let mut a = Action::None;
    match m {
        WM_INITDIALOG => {
            let monitor = MonitorFromWindow(GetWindow(h, GW_OWNER), MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let area = info.rcWork;
            let (width, height) = p.size();
            let mut dx = 96;
            let mut dy = 96;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            p.dpi = (dx as i32)
                .min((area.bottom - area.top - 24) * 96 / height)
                .max(72);
            let scale = p.dpi;
            let px = |v: i32| (v * scale + 48) / 96;
            let (wd, ht) = (px(width), px(height));
            SetWindowPos(
                h,
                HWND_TOPMOST,
                (area.left + area.right - wd) / 2,
                (area.top + area.bottom - ht) / 2,
                wd,
                ht,
                SWP_SHOWWINDOW,
            );
            let region = CreateRoundRectRgn(0, 0, wd + 1, ht + 1, px(38), px(38));
            if SetWindowRgn(h, region, 1) == 0 {
                DeleteObject(region);
            }
            DwmSetWindowAttribute(
                h,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&2i32 as *const i32).cast(),
                4,
            );
            if p.scanning {
                SetTimer(h, 20, 250, None);
            }
            if p.page == Page::Smart && update::state().0 {
                SetTimer(h, 21, 350, None);
            }
            if p.page == Page::Alias {
                let edit = CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    wide(&p.input).as_ptr(),
                    WS_VISIBLE | WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    px(39),
                    px(104),
                    px(320),
                    px(24),
                    h,
                    101 as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                p.font = CreateFontW(
                    -px(16),
                    0,
                    0,
                    0,
                    500,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    wide("Microsoft YaHei UI").as_ptr(),
                );
                p.brush = CreateSolidBrush(rgb(if paint::dark() { 0x2b3039 } else { 0xffffff }));
                SendMessageW(edit, WM_SETFONT, p.font as usize, 1);
                SendMessageW(edit, 0x00c5, 32, 0);
                SendMessageW(edit, 0x00b1, 0, -1);
                SetFocus(edit);
            }
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_TIMER if w == 21 => {
            let mut wait = update::state().0;
            if let Page::Health(i) = p.page {
                STATE.with(|s| {
                    if let Ok(b) = s.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let id = &p.rows[i].4;
                            if st.monitor.pending(id) {
                                wait = true
                            } else {
                                if let Some(r) = st.rows.iter().find(|r| r.4 == *id) {
                                    p.rows[i] = r.clone();
                                }
                                if p.msg == "正在刷新此账号…" {
                                    p.msg = "已完成查询".into()
                                }
                            }
                        }
                    }
                })
            }
            if !wait {
                KillTimer(h, 21);
            }
            InvalidateRect(h, null(), 0);
            return 1;
        }
        WM_TIMER if w == 20 && p.scanning => {
            if !matches!(p.page, Page::Remove(_) | Page::Health(_)) && p.press == Action::None {
                STATE.with(|s| {
                    if let Ok(b) = s.try_borrow() {
                        if let Some(st) = b.as_ref().filter(|s| !s.busy) {
                            KillTimer(h, 20);
                            p.scan_result(st);
                            InvalidateRect(h, null(), 0);
                        }
                    }
                })
            }
            return 1;
        }
        WM_CTLCOLOREDIT => {
            let dc = w as HDC;
            let night = paint::dark();
            SetBkColor(dc, rgb(if night { 0x2b3039 } else { 0xffffff }));
            SetTextColor(dc, rgb(if night { 0xf6f8fa } else { 0x20242c }));
            return p.brush as isize;
        }
        WM_PAINT => {
            draw(h, p);
            return 1;
        }
        WM_ERASEBKGND => return 1,
        WM_CLOSE => a = Action::Close,
        WM_COMMAND => match w as u16 {
            1 => a = Action::Save,
            2 => a = Action::Close,
            101 if w >> 16 == 0x300 => {
                InvalidateRect(h, null(), 0);
                return 1;
            }
            _ => return 0,
        },
        WM_MOUSEWHEEL if matches!(p.page, Page::Accounts | Page::Hidden | Page::Widget) => {
            a = if (w >> 16) as i16 > 0 {
                Action::Prev
            } else {
                Action::Next
            }
        }
        WM_MOUSEMOVE => {
            let hit = p.hit(l);
            if hit != p.hover {
                p.hover = hit;
                InvalidateRect(h, null(), 0);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            if p.hover != Action::None {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            return 1;
        }
        WM_SETCURSOR if p.hover != Action::None => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        0x02A3 => {
            p.hover = Action::None;
            InvalidateRect(h, null(), 0);
            return 1;
        }
        WM_LBUTTONDOWN => {
            p.press = p.hit(l);
            if p.press == Action::None && ((l >> 16) as i16 as i32) * 96 / p.dpi < 63 {
                drop(state);
                SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                return 1;
            }
            SetCapture(h);
            InvalidateRect(h, null(), 0);
            return 1;
        }
        WM_LBUTTONUP => {
            let down = std::mem::take(&mut p.press);
            ReleaseCapture();
            if p.hit(l) == down {
                a = down
            }
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => {
            p.press = Action::None;
            InvalidateRect(h, null(), 0);
            return 1;
        }
        _ => return 0,
    }
    if let Err(msg) = p.act(h, a) {
        p.msg = msg.into();
    }
    InvalidateRect(h, null(), 0);
    1
}

struct Canvas<'a> {
    surface: &'a render::Surface,
    bg: u32,
    box_bg: u32,
    fg: u32,
    muted: u32,
    blue: u32,
    line: u32,
    red: u32,
    green: u32,
    hover: Action,
    down: Action,
    controls: Vec<(Area, Action)>,
}
impl Canvas<'_> {
    unsafe fn rect(&self, Area(x, y, w, h): Area, rad: i32, color: u32) {
        self.surface.rect(x, y, w, h, rad, color)
    }
    unsafe fn label(
        &self,
        x: i32,
        y: i32,
        w: i32,
        sz: i32,
        weight: i32,
        color: u32,
        center: bool,
        s: &str,
    ) {
        self.surface.text(x, y, w, sz, weight, color, center, s)
    }
    unsafe fn title(&self, x: i32, y: i32, w: i32, s: &str) {
        self.label(x, y, w, 14, 600, self.fg, false, s)
    }
    unsafe fn hint(&self, x: i32, y: i32, w: i32, s: &str) {
        self.label(x, y, w, 12, 400, self.muted, false, s)
    }
    unsafe fn button(&mut self, area: Area, a: Action, name: &str, color: u32, bg: u32, sz: i32) {
        let Area(x, y, w, h) = area;
        let enabled = a != Action::None;
        let intensity = if !enabled {
            0.
        } else if a == self.down {
            0.23
        } else if a == self.hover {
            0.105
        } else {
            0.
        };
        let surface = mix(
            bg,
            if color == 0xffffff { 0x000000 } else { color },
            intensity,
        );
        self.rect(area, 9, surface);
        self.label(
            x,
            y + h / 2,
            w,
            sz,
            if sz >= 16 { 400 } else { 600 },
            color,
            true,
            name,
        );
        if enabled {
            self.controls.push((area, a));
        }
    }
    unsafe fn toggle(&mut self, y: i32, txt: &str, detail: &str, on: bool, a: Action) {
        let area = Area(29, y - 24, 450, 48);
        if self.hover == a || self.down == a {
            self.rect(
                area,
                10,
                mix(
                    self.box_bg,
                    self.blue,
                    if self.down == a { 0.11 } else { 0.05 },
                ),
            );
        }
        self.controls.push((area, a));
        self.title(43, y - 9, 340, txt);
        self.hint(43, y + 11, 366, detail);
        self.rect(
            Area(422, y - 11, 40, 23),
            12,
            if on {
                if self.box_bg == 0xffffff {
                    0x149c7c
                } else {
                    0x22ad87
                }
            } else {
                mix(self.line, self.muted, 0.3)
            },
        );
        self.rect(Area(if on { 441 } else { 425 }, y - 8, 17, 17), 9, 0xffffff);
    }
    unsafe fn segment(&mut self, x: i32, y: i32, w: i32, items: &[(&str, Action, bool)]) {
        self.rect(Area(x, y, w, 34), 10, self.line);
        let n = items.len() as i32;
        for (i, (label, a, sel)) in items.iter().enumerate() {
            let i = i as i32;
            self.button(
                Area(x + 3 + i * (w - 6) / n, y + 3, (w - 6) / n, 28),
                *a,
                label,
                if *sel { self.fg } else { self.muted },
                if *sel { self.box_bg } else { self.line },
                12,
            )
        }
    }
    unsafe fn header(&mut self, p: &Panel) {
        let width = p.size().0;
        self.surface.leaf(37, 37, 14);
        self.label(
            60,
            37,
            214,
            17,
            700,
            self.fg,
            false,
            if p.page == Page::Alias {
                "编辑别名"
            } else {
                "QuotaLeaf"
            },
        );
        self.button(
            Area(width - 54, 21, 30, 30),
            Action::Close,
            "×",
            self.muted,
            self.bg,
            19,
        );
        if p.page != Page::Alias {
            self.segment(
                198,
                20,
                241,
                &[
                    (
                        "常规",
                        Action::Page(Page::General),
                        matches!(p.page, Page::General | Page::Widget),
                    ),
                    (
                        "账号管理",
                        Action::Page(Page::Accounts),
                        !matches!(p.page, Page::General | Page::Widget | Page::Smart),
                    ),
                    ("高级", Action::Page(Page::Smart), p.page == Page::Smart),
                ],
            );
        }
    }
    unsafe fn general(&mut self, p: &Panel) {
        self.rect(Area(24, 69, 460, 224), 15, self.box_bg);
        self.title(43, 91, 137, "显示方式");
        self.segment(209,74,256,&[
            ("悬停显示",Action::ClickOnly(false),!p.prefs.click_only),
            ("点击显示",Action::ClickOnly(true),p.prefs.click_only),
        ]);
        self.title(43, 127, 137, "面板样式");
        self.segment(209,110,256,&[
            ("Mini",Action::Mini(true),p.prefs.mini),
            ("完整面板",Action::Mini(false),!p.prefs.mini),
        ]);
        self.title(43, 163, 120, "自动刷新");
        let items = [1, 5, 15, 30, 60].map(|n| {
            (
                match n {
                    1 => "1 分",
                    5 => "5 分",
                    15 => "15 分",
                    30 => "30 分",
                    _ => "60 分",
                },
                Action::Interval(n),
                p.prefs.interval == n,
            )
        });
        self.segment(175, 146, 290, &items);
        self.title(43, 199, 137, "任务栏显示");
        self.segment(
            209,
            182,
            256,
            &[
                ("应用图标", Action::Mode(false), !p.prefs.widget),
                ("小组件", Action::Mode(true), p.prefs.widget),
            ],
        );
        if p.prefs.widget {
            self.title(43, 235, 124, "任务栏小组件");
            self.button(
                Area(209, 218, 256, 34),
                Action::Page(Page::Widget),
                "样式与账号  ›",
                self.blue,
                self.line,
                13,
            );
        } else {
            self.title(43, 235, 124, "托盘圆环");
            let ring = p.prefs.ring;
            self.segment(
                209,
                218,
                256,
                &[
                    ("5 小时", Action::Ring(0), ring == 0),
                    ("7 天", Action::Ring(1), ring == 1),
                    ("静态图标", Action::Ring(2), ring == 2),
                ],
            );
        }
        self.title(43, 271, 145, "完整面板布局");
        self.segment(
            209,
            254,
            256,
            &[
                ("轻盈列表", Action::Layout(false), !p.prefs.focus_layout),
                ("当前账号优先", Action::Layout(true), p.prefs.focus_layout),
            ],
        );
        self.rect(Area(24, 297, 460, 154), 15, self.box_bg);
        self.toggle(
            323,
            "低额度提醒",
            "剩余额度低于 10% 时通知一次",
            p.prefs.low,
            Action::Low,
        );
        self.rect(Area(43, 348, 420, 1), 0, self.line);
        self.toggle(
            374,
            "额度恢复提醒",
            "查询确认额度重置后通知",
            p.prefs.recovered,
            Action::Reset,
        );
        self.rect(Area(43, 399, 420, 1), 0, self.line);
        self.toggle(
            425,
            "开机自动启动",
            "登录 Windows 后在系统托盘运行",
            p.auto,
            Action::Startup,
        );
    }
    unsafe fn widget(&mut self, p: &Panel) {
        let prefs = &p.prefs;
        self.title(28, 88, 155, "任务栏显示");
        self.segment(
            209,
            71,
            275,
            &[
                ("应用图标", Action::Mode(false), !prefs.widget),
                ("小组件", Action::Mode(true), prefs.widget),
            ],
        );
        for (i, label) in [
            "极简双环",
            "圆环 + 百分比",
            "圆环 + 别名",
            "双行数据",
            "紧凑胶囊",
            "纯数字",
        ]
        .iter()
        .enumerate()
        {
            let chosen = prefs.style == i;
            self.button(
                Area(
                    24 + 156 * (i % 3) as i32,
                    117 + 37 * (i / 3) as i32,
                    148,
                    31,
                ),
                Action::Style(i),
                label,
                if chosen { 0xffffff } else { self.fg },
                if chosen { 0x1266c8 } else { self.box_bg },
                13,
            );
        }
        let selected = widget::selected(&p.rows, prefs);
        self.title(
            28,
            211,
            210,
            &format!("显示账号  ·  已选 {}", selected.len()),
        );
        self.button(
            Area(360, 198, 124, 26),
            Action::DefaultAccounts,
            "恢复默认选择",
            self.blue,
            self.bg,
            12,
        );
        if p.rows.is_empty() {
            self.hint(33, 261, 430, "添加账号后即可在这里选择")
        }
        for (i, r) in p.rows.iter().enumerate().skip(p.first).take(5) {
            let y = 232 + (i - p.first) as i32 * 37;
            let chosen = selected.contains(&i);
            let name = if prefs.private {
                format!("账号 {:02}", i + 1)
            } else {
                r.display(&p.aliases)
            };
            let act = Action::Select(i);
            let bg = if p.press == act {
                mix(self.box_bg, self.blue, 0.18)
            } else if p.hover == act || chosen {
                mix(self.box_bg, self.blue, 0.08)
            } else {
                self.box_bg
            };
            let area = Area(24, y, 460, 33);
            self.rect(area, 9, bg);
            self.controls.push((area, act));
            self.label(
                32,
                y + 16,
                29,
                16,
                600,
                if chosen { self.blue } else { self.muted },
                true,
                if chosen { "✓" } else { "○" },
            );
            self.label(69, y + 16, 106, 13, 600, self.fg, false, &r.0);
            self.label(181, y + 16, 230, 13, 500, self.fg, false, &name);
            if r.4 == p.active && r.0 == "Codex" {
                self.label(417, y + 16, 54, 12, 600, self.blue, true, "当前")
            }
        }
        self.pager(p);
        self.button(
            Area(267, 424, 34, 28),
            Action::Shift(-16),
            "−",
            self.blue,
            self.line,
            16,
        );
        self.label(
            302,
            438,
            145,
            12,
            500,
            self.muted,
            true,
            &format!("向左偏移  {} px", prefs.shift),
        );
        self.button(
            Area(450, 424, 34, 28),
            Action::Shift(16),
            "+",
            self.blue,
            self.line,
            16,
        );
    }
    unsafe fn smart(&mut self, p: &Panel) {
        self.rect(Area(24, 76, 460, 144), 16, self.box_bg);
        self.toggle(
            112,
            "自适应刷新",
            "低额度和重置前后加快，失败后逐步降低频率",
            p.prefs.adaptive,
            Action::Adaptive,
        );
        self.rect(Area(43, 148, 420, 1), 0, self.line);
        self.toggle(
            184,
            "隐私模式",
            "隐藏别名、模型、小组件和托盘读数，暂停通知",
            p.prefs.private,
            Action::Private,
        );
        self.rect(Area(24, 234, 460, 143), 16, self.box_bg);
        self.toggle(
            270,
            "GitHub 自动更新",
            "每天检查稳定版，校验后安装，重启组件生效",
            p.prefs.updates,
            Action::Updates,
        );
        self.rect(Area(43, 305, 420, 1), 0, self.line);
        let (busy, msg, available) = update::state();
        self.title(43, 328, 250, &format!("QuotaLeaf  v{}", update::VERSION));
        self.hint(
            43,
            352,
            310,
            if msg.is_empty() {
                "来源  ·  fengqiYangwhu / QuotaLeaf"
            } else {
                &msg
            },
        );
        self.button(
            Area(354, 324, 108, 34),
            if busy || update::installed() {
                Action::None
            } else {
                Action::Check(available)
            },
            if busy {
                "请稍候"
            } else if update::installed() {
                "已安装"
            } else if available {
                "安装更新"
            } else {
                "检查更新"
            },
            self.blue,
            mix(self.box_bg, self.blue, 0.1),
            13,
        );
        self.hint(
            29,
            405,
            449,
            "断网时保留上次有效读数，缓存由 Windows 加密。",
        );
        self.hint(
            29,
            429,
            449,
            "在「账号管理」点击左侧双环，查看授权状态或单独设置刷新。",
        );
    }
    unsafe fn health(&mut self, p: &Panel, i: usize) {
        let r = &p.rows[i];
        let id = &r.4;
        let (mut health, pending) = STATE.with(|s| {
            s.try_borrow()
                .ok()
                .and_then(|b| {
                    b.as_ref().map(|st| {
                        (
                            st.monitor.health.get(id).cloned().unwrap_or_default(),
                            st.monitor.pending(id),
                        )
                    })
                })
                .unwrap_or_default()
        });
        if p.demo {
            health.last = data::now() - 123;
            health.next =
                data::now() + health.delay(&p.prefs, id, std::slice::from_ref(r), data::now());
            health.expires = data::now() + 72000;
        }
        let title = if p.prefs.private {
            format!("账号 {:02}", i + 1)
        } else {
            r.display(&p.aliases)
        };
        self.label(
            26,
            94,
            326,
            17,
            600,
            self.fg,
            false,
            &format!("{}  ·  {}", r.0, title),
        );
        self.button(
            Area(373, 76, 111, 34),
            if pending {
                Action::None
            } else {
                Action::One(i)
            },
            if pending {
                "刷新中…"
            } else {
                "仅刷新此号"
            },
            self.blue,
            mix(self.bg, self.blue, 0.10),
            13,
        );
        self.rect(Area(24, 126, 460, 192), 15, self.box_bg);
        let state = if pending {
            "正在查询"
        } else if health.status.is_empty() {
            if p.demo {
                "正常"
            } else {
                "等待检测"
            }
        } else {
            health.status
        };
        let exp = if health.expires > 0 {
            let diff = health.expires - data::now();
            if diff <= 0 {
                "访问令牌已到期".into()
            } else if diff < 3600 {
                format!("访问令牌约 {} 分钟后到期", diff / 60 + 1)
            } else {
                format!("访问令牌约 {} 小时后到期", diff / 3600)
            }
        } else {
            "未提供到期时间".into()
        };
        let kind = if r.0 == "Codex" {
            if r.6 == 0 {
                "本机登录"
            } else if r.5 {
                "可续期"
            } else {
                "临时授权"
            }
        } else if r.4.contains(":local-") || r.0 == "Antigravity" {
            "官方客户端"
        } else {
            "手动来源"
        };
        let cache = if r.7 != [0; 2] { " · 含缓存" } else { "" };
        let next = if pending {
            "刷新中".into()
        } else if health.next == 0 {
            "等待调度".into()
        } else {
            format!(
                "约 {} 分钟后",
                ((health.next - data::now() + 59) / 60).max(1)
            )
        };
        for (j, (k, v)) in [
            ("查询状态", format!("{state}{cache}")),
            ("凭据", format!("{kind} · {exp}")),
            (
                "上次成功",
                format!(
                    "{} · 连续失败 {} 次",
                    monitor::age(health.last),
                    health.failures
                ),
            ),
            ("下次刷新", next),
        ]
        .iter()
        .enumerate()
        {
            let y = 150 + j as i32 * 47;
            if j != 0 {
                self.rect(Area(42, y - 23, 422, 1), 0, self.line)
            }
            self.hint(43, y, 103, k);
            self.label(
                158,
                y,
                310,
                13,
                600,
                if j == 0 {
                    if health.failures > 0 {
                        self.red
                    } else {
                        self.green
                    }
                } else {
                    self.fg
                },
                false,
                v,
            );
        }
        self.rect(Area(24, 331, 460, 111), 15, self.box_bg);
        self.title(43, 356, 160, "独立刷新间隔");
        self.hint(179, 356, 298, "固定间隔优先于自适应刷新");
        let rate = p.prefs.rates[id].as_u64().unwrap_or(0);
        let options = [
            (0, "跟随"),
            (1, "1 分"),
            (5, "5 分"),
            (15, "15 分"),
            (30, "30 分"),
            (60, "60 分"),
        ]
        .map(|(n, t)| (t, Action::Rate(i, n), rate == n));
        self.segment(42, 382, 424, &options);
    }
    unsafe fn accounts(&mut self, p: &Panel) {
        self.label(
            26,
            95,
            200,
            16,
            600,
            self.fg,
            false,
            &format!("监控账号  ·  {}", p.rows.len()),
        );
        if !p.prefs.removed.is_empty() {
            self.button(
                Area(180, 78, 78, 34),
                Action::Page(Page::Hidden),
                "已移除",
                self.muted,
                self.line,
                12,
            );
        }
        self.button(
            Area(264, 78, 92, 34),
            Action::Command(201),
            "检测本机",
            self.blue,
            mix(self.bg, self.blue, 0.09),
            13,
        );
        self.button(
            Area(362, 78, 122, 34),
            Action::Page(Page::Add),
            "＋ 添加账号",
            0xffffff,
            0x0062ce,
            13,
        );
        self.rect(Area(24, 125, 460, 295), 15, self.box_bg);
        if p.rows.is_empty() {
            self.label(
                40,
                264,
                428,
                15,
                600,
                self.fg,
                true,
                if p.scanning {
                    "正在检测本机登录…"
                } else {
                    "暂无监控账号"
                },
            );
            self.label(
                40,
                292,
                428,
                12,
                400,
                self.muted,
                true,
                if p.scanning {
                    "检测完成后，已登录的账号会自动加入"
                } else {
                    "选择「添加账号」开始登录，或重新检测本机"
                },
            );
        }
        for (i, r) in p.rows.iter().enumerate().skip(p.first).take(5) {
            let y = 125 + 59 * (i - p.first) as i32;
            if i > p.first {
                self.rect(Area(39, y, 430, 1), 0, self.line)
            }
            let detail = Action::Page(Page::Health(i));
            self.controls.push((Area(28, y + 4, 48, 51), detail));
            let bg = if self.hover == detail {
                mix(self.box_bg, self.blue, 0.10)
            } else {
                self.box_bg
            };
            self.rect(Area(33, y + 8, 44, 44), 12, bg);
            let now = data::now();
            let vals = [0, 1].map(|k| paint::remaining(r, k, now));
            let tones = [0, 1].map(|k| {
                if r.7[k] > 0 {
                    self.muted
                } else if vals[k].is_some_and(|v| v < 10.) {
                    self.red
                } else {
                    [self.green, self.blue][k]
                }
            });
            self.surface
                .rings(55, y + 30, 18, vals, tones, self.line, bg, None);
            let editable = !p.prefs.private && !r.4.is_empty();
            let name = if p.prefs.private {
                format!("账号 {:02}", i + 1)
            } else {
                r.display(&p.aliases)
            };
            if self.hover == Action::Rename(i) {
                self.rect(
                    Area(77, y + 5, 171, 49),
                    8,
                    mix(self.box_bg, self.blue, 0.09),
                )
            }
            self.title(
                83,
                y + 20,
                if self.hover == Action::Rename(i) {
                    122
                } else {
                    162
                },
                &name,
            );
            if editable {
                self.controls
                    .push((Area(77, y + 5, 171, 49), Action::Rename(i)));
                if self.hover == Action::Rename(i) {
                    self.label(209, y + 20, 36, 12, 500, self.blue, true, "编辑")
                }
            }
            let active = !r.4.is_empty() && r.4 == p.active;
            let linked = r.4.contains(":local-") || (r.0 == "Codex" && r.6 == 0);
            let context = if r.7 != [0; 2] {
                "上次有效值"
            } else if r.0 == "Claude Code" && linked && r.2.iter().all(Option::is_none) {
                r.1.rsplit(" · ").next().unwrap_or("暂无额度")
            } else if r.2.iter().all(Option::is_none) {
                "暂无额度"
            } else if active && linked {
                "本机当前"
            } else if active {
                "当前"
            } else if linked || (r.0 == "Antigravity" && r.6 == 1) {
                "已登录"
            } else if r.0 == "Codex" {
                if r.5 {
                    "可续期"
                } else if !r.4.is_empty() {
                    "临时授权"
                } else {
                    "未登录"
                }
            } else {
                "已启用"
            };
            self.hint(83, y + 41, 179, &format!("{} · {}", r.0, context));
            let (auth, label) = match r.0.as_str() {
                "Codex" if r.6 == 0 => (10, "独立登录"),
                "Codex" => (10 + r.6 as i32, "重新授权"),
                "Antigravity" => (100 + r.6 as i32, "重新授权"),
                "Claude Code" if linked => (400 + r.6 as i32, "重新登录"),
                _ if linked || p.demo => (201, "重新检测"),
                _ => (5, "凭据"),
            };
            self.button(
                Area(253, y + 14, 76, 31),
                Action::Command(auth),
                label,
                self.blue,
                mix(self.blue, self.box_bg, 0.92),
                12,
            );
            for (x, up, txt, enabled) in [
                (335, true, "↑", i > 0),
                (370, false, "↓", i + 1 < p.rows.len()),
            ] {
                self.button(
                    Area(x, y + 14, 31, 31),
                    if enabled {
                        Action::Move(i, up)
                    } else {
                        Action::None
                    },
                    txt,
                    if enabled { self.fg } else { self.muted },
                    if enabled { self.bg } else { self.box_bg },
                    16,
                );
            }
            self.button(
                Area(406, y + 14, 64, 31),
                Action::Page(Page::Remove(i)),
                "移除",
                self.red,
                self.box_bg,
                12,
            );
        }
        self.pager(p);
    }
    unsafe fn pager(&mut self, p: &Panel) {
        if p.list_len() > 5 {
            self.button(
                Area(25, 425, 66, 26),
                Action::Prev,
                "上一页",
                self.blue,
                self.bg,
                12,
            );
            self.label(
                96,
                438,
                78,
                12,
                500,
                self.muted,
                true,
                &format!("{} / {}", p.first / 5 + 1, p.list_len().div_ceil(5)),
            );
            self.button(
                Area(178, 425, 66, 26),
                Action::Next,
                "下一页",
                self.blue,
                self.bg,
                12,
            );
        }
    }
    unsafe fn add(&mut self, p: &Panel) {
        self.label(26, 87, 250, 18, 700, self.fg, false, "添加账号");
        self.button(
            Area(376, 72, 108, 32),
            Action::Command(201),
            "检测本机",
            self.blue,
            mix(self.bg, self.blue, 0.09),
            13,
        );
        self.hint(
            26,
            116,
            455,
            "选择服务，在官方页面或客户端完成登录，账号会自动加入。",
        );
        let tones = [self.green, self.blue, 0xd57249, 0x8170e7, 0x487acb, self.fg];
        for (i, name) in connect::PROVIDERS.iter().enumerate() {
            let x = 24 + (i % 2) as i32 * 235;
            let y = 139 + (i / 2) as i32 * 86;
            let installed = p.installed[i];
            let linked = p.rows.iter().any(|r| r.0 == *name);
            let act = Action::Command(if installed {
                connect::LOGIN[i]
            } else {
                300 + i as i32
            });
            let button = if !installed {
                "安装指引"
            } else if linked && i <= 2 {
                "登录其他账号"
            } else if i == 3 {
                if linked {
                    "客户端内 /auth"
                } else {
                    "打开客户端"
                }
            } else if linked {
                "重新登录"
            } else {
                "官方登录"
            };
            let area = Area(x, y, 225, 76);
            let highlight = if self.down == act {
                0.18
            } else if self.hover == act {
                0.08
            } else {
                0.
            };
            let surface = mix(self.box_bg, self.blue, highlight);
            self.rect(area, 14, surface);
            let tone = tones[i];
            self.rect(Area(x + 14, y + 19, 38, 38), 12, mix(surface, tone, 0.12));
            self.label(
                x + 14,
                y + 38,
                38,
                16,
                700,
                tone,
                true,
                ["C", "A", "Cl", "G", "Co", "Cu"][i],
            );
            self.label(x + 64, y + 26, 135, 15, 600, self.fg, false, name);
            self.label(
                x + 64,
                y + 50,
                138,
                12,
                500,
                if installed { self.blue } else { self.muted },
                false,
                button,
            );
            self.label(
                x + 194,
                y + 38,
                21,
                19,
                400,
                self.muted,
                true,
                if installed { "›" } else { "↗" },
            );
            self.controls.push((area, act));
        }
        self.hint(26, 427, 245, "已有 Codex 授权文件？");
        self.button(
            Area(319, 410, 165, 34),
            Action::Command(7),
            "导入 auth.json",
            self.blue,
            self.line,
            13,
        );
    }
    unsafe fn hidden(&mut self, p: &Panel) {
        self.label(26, 95, 350, 17, 600, self.fg, false, "已移除的监控项");
        self.rect(Area(24, 125, 460, 295), 15, self.box_bg);
        for (i, k) in p.prefs.removed.iter().enumerate().skip(p.first).take(5) {
            let y = 155 + (i - p.first) as i32 * 59;
            let label = if p.prefs.private {
                format!("账号 {:02}", i + 1)
            } else if let Some(n) = k.strip_prefix("codex-") {
                format!("Codex · 账号 {n}")
            } else if k.starts_with("Codex:") {
                format!(
                    "Codex · {}",
                    p.aliases[k]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("本机登录")
                )
            } else if let Some(n) = k.strip_prefix("agy:") {
                format!("Antigravity · {n}")
            } else {
                k.split(':').next().unwrap_or("账号").into()
            };
            self.title(43, y, 278, &label);
            self.button(
                Area(366, y - 16, 97, 32),
                Action::Restore(i),
                "恢复监控",
                self.blue,
                self.bg,
                13,
            );
        }
        self.pager(p);
    }
    unsafe fn remove(&mut self, p: &Panel, i: usize) {
        let r = &p.rows[i];
        self.rect(Area(24, 85, 460, 325), 16, self.box_bg);
        self.label(50, 140, 408, 18, 600, self.fg, true, "移除这个监控账号？");
        self.label(
            50,
            187,
            408,
            16,
            600,
            self.blue,
            true,
            &format!(
                "{} · {}",
                r.0,
                if p.prefs.private {
                    format!("账号 {:02}", i + 1)
                } else {
                    r.display(&p.aliases)
                }
            ),
        );
        self.label(
            50,
            231,
            408,
            13,
            400,
            self.muted,
            true,
            "移除后不再查询额度，也不再发送相关通知。",
        );
        self.label(
            50,
            256,
            408,
            13,
            400,
            self.muted,
            true,
            "保留的登录可以在「已移除」中恢复监控。",
        );
        if r.0 == "Codex" && r.6 > 0 && !r.4.is_empty() && r.4 != p.active {
            self.toggle(
                326,
                "同时删除组件内的登录文件",
                "删除后需再次授权，不影响本机当前登录",
                p.forget,
                Action::Forget,
            );
        } else {
            self.label(
                50,
                325,
                408,
                13,
                400,
                self.muted,
                true,
                "本机登录和外部凭据将保留。",
            );
        }
    }
    unsafe fn editor(&mut self, p: &Panel, h: HWND) {
        self.label(
            25,
            71,
            345,
            13,
            500,
            self.muted,
            false,
            &format!("{}  ·  仅在本机显示", p.provider),
        );
        self.rect(Area(24, 91, 350, 48), 12, self.blue);
        self.rect(Area(26, 93, 346, 44), 10, self.box_bg);
        self.hint(26, 158, 263, "留空可恢复默认名称");
        self.label(
            300,
            158,
            72,
            12,
            500,
            self.muted,
            true,
            &format!("{} / 32", GetWindowTextLengthW(GetDlgItem(h, 101))),
        );
        self.button(
            Area(199, 186, 80, 36),
            Action::Close,
            "取消",
            self.fg,
            self.line,
            13,
        );
        self.button(
            Area(287, 186, 87, 36),
            Action::Save,
            "保存",
            0xffffff,
            0x0062ce,
            13,
        );
    }
    unsafe fn footer(&mut self, p: &Panel) {
        let msg = if !p.msg.is_empty() {
            &p.msg
        } else if p.demo {
            "演示模式 · 不保存改动"
        } else {
            match p.page {
                Page::Widget if p.prefs.private => "隐私模式已隐藏小组件",
                Page::Widget if !p.prefs.widget => "切换到小组件模式即可显示所选账号",
                Page::Widget
                    if !p.rows.is_empty() && widget::selected(&p.rows, &p.prefs).is_empty() =>
                {
                    "未找到已选账号，请重新选择或恢复默认"
                }
                Page::Widget => "外环 5 小时 · 内环 7 天 · 其他服务按实际额度显示",
                Page::General => "更改将自动保存",
                Page::Accounts if p.prefs.private => "隐私模式 · 点双环查看凭据与刷新",
                Page::Accounts => "点双环查看凭据与刷新，点名称编辑别名",
                Page::Health(_) => "到期时间仅供参考，重新授权请返回账号管理",
                Page::Add => "未安装客户端时可先查看官方安装指引",
                _ => "",
            }
        };
        let color = if p.msg.is_empty() {
            self.muted
        } else {
            self.blue
        };
        self.label(
            26,
            479,
            if matches!(p.page, Page::Remove(_)) {
                245
            } else {
                346
            },
            12,
            400,
            color,
            false,
            msg,
        );
        match p.page {
            Page::Remove(i) => {
                self.button(
                    Area(287, 461, 80, 36),
                    Action::Page(Page::Accounts),
                    "取消",
                    self.fg,
                    self.line,
                    13,
                );
                self.button(
                    Area(376, 461, 108, 36),
                    Action::Confirm(i),
                    "确认移除",
                    0xffffff,
                    0xd83d4e,
                    13,
                );
            }
            Page::Widget => self.button(
                Area(385, 461, 99, 36),
                Action::Page(Page::General),
                "返回",
                self.blue,
                self.line,
                13,
            ),
            Page::Health(_) | Page::Add | Page::Hidden => self.button(
                Area(385, 461, 99, 36),
                Action::Page(Page::Accounts),
                "返回",
                self.blue,
                self.line,
                13,
            ),
            _ => self.button(
                Area(385, 461, 99, 36),
                Action::Save,
                "完成",
                0xffffff,
                0x0062ce,
                13,
            ),
        }
    }
}
unsafe fn draw(h: HWND, p: &mut Panel) {
    let mut ps = zeroed();
    let target = BeginPaint(h, &mut ps);
    let mut area: RECT = zeroed();
    GetClientRect(h, &mut area);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, area.right, area.bottom);
    let last = SelectObject(dc, bmp);
    let (box_bg, fg, muted, line, blue, green, red) = paint::palette();
    let bg = if box_bg == 0xffffff {
        0xf2f5f9
    } else {
        0x20242c
    };
    render::Surface::frame(dc, area.right, area.bottom, p.dpi, |surface| {
        let mut c = Canvas {
            surface,
            bg,
            box_bg,
            fg,
            muted,
            blue,
            line,
            green,
            red,
            controls: vec![],
            hover: p.hover,
            down: p.press,
        };
        c.rect(Area(0, 0, p.size().0 + 1, p.size().1 + 1), 0, bg);
        c.header(p);
        match p.page {
            Page::General => c.general(p),
            Page::Widget => c.widget(p),
            Page::Smart => c.smart(p),
            Page::Health(i) => c.health(p, i),
            Page::Accounts => c.accounts(p),
            Page::Alias => c.editor(p, h),
            Page::Add => c.add(p),
            Page::Remove(i) => c.remove(p, i),
            Page::Hidden => c.hidden(p),
        }
        if p.page != Page::Alias {
            c.footer(p)
        }
        p.controls = c.controls;
    });
    BitBlt(target, 0, 0, area.right, area.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, last);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

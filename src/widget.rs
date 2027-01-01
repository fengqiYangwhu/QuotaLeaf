//! A no-activate popup over the primary taskbar. Explorer owns all of its own windows.
use super::*;
use data::Row;
use paint::{mix, rgb};
use prefs::Prefs;
const WIDTH: [i32; 6] = [34, 74, 103, 68, 56, 48];

pub fn selected(rows: &[Row], pref: &Prefs) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.4.is_empty() && r.0 != "QuotaLeaf" && seen.insert(&r.4))
        .map(|(i, _)| pref.pool_index(rows, i, "widget"))
        .collect();
    if !pref.selection.is_empty() {
        return unique
            .into_iter()
            .filter(|&i| pref.selection.contains(&rows[i].4))
            .collect();
    }
    let codex: Vec<_> = unique
        .iter()
        .copied()
        .filter(|&i| rows[i].0 == "Codex")
        .take(2)
        .collect();
    if codex.is_empty() {
        unique.into_iter().take(1).collect()
    } else {
        codex
    }
}
#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Layout {
    x: i32,
    y: i32,
    cell: i32,
    height: i32,
    count: usize,
    dpi: i32,
}
impl Layout {
    fn width(self) -> i32 {
        self.cell * self.count as i32
    }
}
fn layout(
    task: RECT,
    screen: RECT,
    notify: Option<i32>,
    dpi: i32,
    style: usize,
    shift: i32,
    n: usize,
) -> Option<Layout> {
    let px = |v: i32| (v * dpi + 48) / 96;
    let height = task.bottom - task.top;
    let left = task.left.max(screen.left);
    let right = task.right.min(screen.right);
    if n == 0
        || height < px(24)
        || height > right - left
        || task.top < screen.top
        || task.bottom > screen.bottom
    {
        return None;
    }
    let cell = px(WIDTH[style]);
    let edge = notify
        .filter(|&x| x >= left + cell && x < right)
        .unwrap_or(right - px(300))
        - px(5);
    let count = n.min(((edge - left).min((right - left) * 2 / 5) / cell).max(0) as usize);
    if count == 0 {
        return None;
    }
    let h = (height - px(2)).min(px(36));
    Some(Layout {
        x: (edge - px(shift) - cell * count as i32).max(left),
        y: task.top + (height - h) / 2,
        cell,
        height: h,
        count,
        dpi,
    })
}
unsafe fn covering(screen: RECT, task: HWND) -> bool {
    let h = GetForegroundWindow();
    if h.is_null() || h == task || h == GetShellWindow() || IsIconic(h) != 0 {
        return false;
    }
    let mut r = zeroed();
    if GetWindowRect(h, &mut r) == 0
        || r.left > screen.left
        || r.right < screen.right
        || r.top > screen.top
        || r.bottom < screen.bottom
    {
        return false;
    }
    let mut class = [0; 64];
    let len = GetClassNameW(h, class.as_mut_ptr(), 64) as usize;
    !matches!(
        String::from_utf16_lossy(&class[..len]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd"
    )
}
unsafe fn position(h: HWND, p: &Prefs, n: usize, bounds: &mut avoid::Bounds) -> Option<Layout> {
    let task = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
    let mut rect = zeroed();
    if task.is_null() || IsWindowVisible(task) == 0 || GetWindowRect(task, &mut rect) == 0 {
        return None;
    }
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(task, MONITOR_DEFAULTTOPRIMARY), &mut info) == 0
        || covering(info.rcMonitor, task)
    {
        return None;
    }
    let notify = FindWindowExW(task, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
    let mut r = zeroed();
    let edge = (!notify.is_null()
        && IsWindowVisible(notify) != 0
        && GetWindowRect(notify, &mut r) != 0
        && r.right > r.left)
        .then_some(r.left);
    let mut next = layout(
        rect,
        info.rcMonitor,
        edge,
        GetDpiForWindow(task).max(96) as i32,
        p.style,
        p.shift,
        n,
    )?;
    if p.avoid_icons {
        let gap = (5 * next.dpi + 48) / 96;
        let right = edge.unwrap_or(rect.right - (300 * next.dpi + 48) / 96) - gap;
        let areas = bounds.areas(h, task);
        if !areas.is_empty() {
            (next.x, next.count) = avoid::fit(
                rect.left.max(info.rcMonitor.left),
                right.min(info.rcMonitor.right),
                next.x,
                next.cell,
                next.count,
                gap,
                areas,
            )?;
        }
    }
    Some(next)
}
pub struct Bar {
    pub bounds: avoid::Bounds,
    pub h: HWND,
    pub focus: Option<String>,
    running: bool,
    layout: Option<Layout>,
    items: Vec<usize>,
    start: usize,
    expires: i64,
}
impl Bar {
    pub unsafe fn new() -> Self {
        let cls = wide("QuotaLeafWidget");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            cls.as_ptr(),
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
        Self {
            bounds: Default::default(),
            h,
            focus: None,
            running: false,
            layout: None,
            items: vec![],
            start: 0,
            expires: 0,
        }
    }
    pub unsafe fn contains(&self, pt: POINT) -> bool {
        let mut r = zeroed();
        self.layout.is_some() && GetWindowRect(self.h, &mut r) != 0 && PtInRect(&r, pt) != 0
    }
    unsafe fn hide(&mut self) {
        if self.layout.take().is_some() {
            ShowWindow(self.h, SW_HIDE);
        }
    }
}
impl State {
    pub unsafe fn sync_widget(&mut self, dirty: bool) {
        let b = &mut self.widget;
        if b.h.is_null() {
            return;
        }
        let on = self.prefs.widget && !self.prefs.private && !self.events.sleeping();
        if on != b.running {
            b.running = on;
            b.bounds.register(self.tray.hWnd, on);
            if on {
                // Explorer can auto-hide or move without a shell event.
                SetTimer(
                    self.tray.hWnd,
                    7,
                    if b.bounds.shell == 0 { 1500 } else { 3000 },
                    None,
                );
            } else {
                KillTimer(self.tray.hWnd, 7);
                b.focus = None;
                b.hide();
            }
        }
        if !on {
            return;
        }
        if dirty {
            b.items = selected(&self.rows, &self.prefs);
        }
        let Some(next) = position(self.tray.hWnd, &self.prefs, b.items.len(), &mut b.bounds) else {
            b.hide();
            return;
        };
        b.start = b.start.min(b.items.len() - next.count);
        let moved = b.layout != Some(next) || IsWindowVisible(b.h) == 0;
        if moved {
            b.layout = Some(next);
            let round = next.height.min(20 * next.dpi / 96);
            let region = CreateRoundRectRgn(0, 0, next.width() + 1, next.height + 1, round, round);
            if SetWindowRgn(b.h, region, 0) == 0 {
                DeleteObject(region);
            }
        }
        // Explorer can raise the taskbar when it receives a click. Restore the
        // widget only when the taskbar is actually covering it.
        let over = WindowFromPoint(POINT {
            x: next.x + next.width() / 2,
            y: next.y + next.height / 2,
        });
        if moved
            || (over != b.h
                && !over.is_null()
                && GetAncestor(over, GA_ROOT)
                    == FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()))
        {
            SetWindowPos(
                b.h,
                HWND_TOPMOST,
                next.x,
                next.y,
                next.width(),
                next.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let now = data::now();
        if dirty || moved || (b.expires > 0 && b.expires <= now) {
            b.expires = b
                .items
                .iter()
                .filter_map(|&i| self.rows.get(i))
                .flat_map(|r| r.2.iter().flatten())
                .map(|m| m.1)
                .filter(|&t| t > now)
                .min()
                .unwrap_or(0);
            InvalidateRect(b.h, null(), 0);
        }
    }
    unsafe fn widget_event(&mut self, msg: u32, w: usize, l: isize) {
        if self.modal
            || self.web.hold()
            || self.prefs.private
            || !self.prefs.widget
            || (msg == WM_MOUSEMOVE && (self.prefs.click_only || self.popup.visible()))
        {
            return;
        }
        let h = self.tray.hWnd;
        let Some(g) = self.widget.layout else { return };
        if msg == WM_RBUTTONUP {
            self.menu(h);
            return;
        }
        if msg == WM_LBUTTONUP {
            traymenu::close(self);
        }
        if msg == WM_MOUSEWHEEL {
            let b = &mut self.widget;
            b.start = if (w >> 16) as i16 > 0 {
                b.start.saturating_sub(1)
            } else {
                (b.start + 1).min(b.items.len() - g.count)
            };
            InvalidateRect(b.h, null(), 0);
            let mut pt = zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(b.h, &mut pt);
            self.widget_event(WM_MOUSEMOVE, 0, pt.x as isize);
            return;
        }
        let col = ((l as i16 as i32) / g.cell) as usize;
        if col >= g.count {
            return;
        }
        let idx = self.widget.items[self.widget.start + col];
        let Some(row) = self.rows.get(idx) else {
            return;
        };
        let same = self.widget.focus.as_ref() == Some(&row.4);
        if msg == WM_LBUTTONUP && (self.pinned || self.click_panel()) && same {
            self.close(h);
            return;
        }
        if msg == WM_MOUSEMOVE && (self.pinned || (same && self.shown)) {
            return;
        }
        let target = row.4.clone();
        if msg == WM_LBUTTONUP {
            self.cancel_hover(h);
            self.leave = None;
        }
        self.pinned = msg == WM_LBUTTONUP && !self.prefs.click_only;
        if !same {
            self.mini_page = 0;
        }
        self.widget.focus = Some(target);
        self.offset = self
            .layout()
            .offset_for(idx)
            .min(self.rows.len() - self.visible());
        self.anchor = POINT {
            x: g.x + col as i32 * g.cell + g.cell / 2,
            y: g.y + g.height / 2,
        };
        if msg == WM_LBUTTONUP {
            self.adjust_polling(h);
            self.place(h);
        } else {
            let left = g.x + col as i32 * g.cell;
            self.begin_hover(
                h,
                RECT {
                    left,
                    top: g.y,
                    right: left + g.cell,
                    bottom: g.y + g.height,
                },
                hover::Origin::Widget,
            );
        }
    }
}
unsafe extern "system" fn window(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_CLOSE => return 0,
        WM_PAINT => {
            let mut ps = zeroed();
            let target = BeginPaint(h, &mut ps);
            STATE.with(|cell| {
                if let Ok(state) = cell.try_borrow() {
                    if let Some(s) = state.as_ref() {
                        draw(target, s)
                    }
                }
            });
            EndPaint(h, &ps);
        }
        WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL => {
            STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(s) = state.as_mut() {
                        s.widget_event(m, w, l)
                    }
                }
            });
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
fn value(row: &Row, k: usize, now: i64) -> Option<f64> {
    let m = row.2[k].as_ref()?;
    (row.7[k] == 0 && (m.1 == 0 || m.1 > now)).then_some(m.0)
}
pub(super) unsafe fn rings(
    dc: HDC,
    cx: i32,
    cy: i32,
    r: i32,
    values: [Option<f64>; 2],
    colors: [u32; 2],
    track: u32,
    bg: u32,
    marker: Option<u32>,
) {
    let scale = r as f64 / 13.;
    for y in -r..=r {
        for x in -r..=r {
            let (a, b) = (x as f64, y as f64);
            let d = a.hypot(b) / scale;
            let angle = a.atan2(-b).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
            let k = usize::from(d < 9.);
            let coverage = (0.5 + scale * (1.38 - (d - [11., 7.][k]).abs())).clamp(0., 1.);
            if let Some(dot) = marker.filter(|_| d < 2.3) {
                SetPixelV(dc, cx + x, cy + y, rgb(dot));
            }
            if coverage > 0. {
                let c = match values[k] {
                    Some(v) if 100. * angle < v => colors[k],
                    None if (angle * 20.) as i32 % 2 == 0 => bg,
                    _ => track,
                };
                SetPixelV(dc, cx + x, cy + y, rgb(mix(bg, c, coverage)));
            }
        }
    }
}
unsafe fn draw(target: HDC, s: &State) {
    let b = &s.widget;
    let Some(g) = b.layout else { return };
    if s.prefs.private || !s.prefs.widget {
        return;
    }
    let dc = CreateCompatibleDC(target);
    let bitmap = CreateCompatibleBitmap(target, g.width(), g.height);
    let previous = SelectObject(dc, bitmap);
    let (bg, fg, track, green, blue, red) = if s.dark() {
        (0x22252b, 0xf8f9fb, 0x50565e, 0x3cdab1, 0x81baff, 0xff8077)
    } else {
        (0xf6f8fb, 0x1b2433, 0xd6dfe8, 0x006950, 0x165dbe, 0xb32923)
    };
    render::Surface::frame(dc, g.width(), g.height, 96, |surface| {
        let fill = |left, top, right, bottom, color| {
            surface.rect(left, top, right - left, bottom - top, 0, color)
        };
        fill(0, 0, g.width(), g.height, bg);
        let px = |v: i32| (v * g.dpi + 48) / 96;
        let cy = g.height / 2;
        let text = |left, right, center, size, color, txt: &str| {
            surface.text(left, center, right - left, px(size), 600, color, true, txt)
        };
        let now = data::now();
        for (j, &i) in b.items.iter().skip(b.start).take(g.count).enumerate() {
            let Some(r) = s.rows.get(i) else { continue };
            let x = j as i32 * g.cell;
            let end = x + g.cell;
            let active = r.0 == "Codex" && r.4 == s.active;
            let vals = [value(r, 0, now), value(r, 1, now)];
            let colors = [0, 1].map(|k| match vals[k] {
                Some(v) if v < 10. => red,
                None => mix(fg, bg, 0.35),
                _ => [green, blue][k],
            });
            let pct = |k: usize| {
                vals[k].map_or_else(
                    || "—".into(),
                    |v| format!("{}%", if v < 10. { v.floor() } else { v.round() }),
                )
            };
            if j > 0 {
                fill(x, cy - px(8), x + px(1), cy + px(8), track)
            }
            let style = s.prefs.style;
            if style <= 2 {
                surface.rings(
                    x + px(17),
                    cy,
                    px(13).min(cy - 1),
                    vals,
                    colors,
                    track,
                    bg,
                    active.then_some(blue),
                );
            } else if active {
                fill(
                    x + g.cell / 2 - px(6),
                    g.height - px(2),
                    x + g.cell / 2 + px(6),
                    g.height,
                    blue,
                )
            }
            match style {
                1 => text(
                    x + px(31),
                    end - px(3),
                    cy,
                    14,
                    if colors[0] == red { red } else { fg },
                    &pct(0),
                ),
                2 => text(x + px(31), end - px(5), cy, 13, fg, &r.display(&s.aliases)),
                3 => {
                    for k in 0..2 {
                        let y = cy + (2 * k as i32 - 1) * cy / 2;
                        text(
                            x,
                            end,
                            y,
                            if cy < px(15) { 10 } else { 12 },
                            colors[k],
                            &format!("{}  {}", r.3[k], pct(k)),
                        );
                    }
                }
                4 => {
                    let h = px(11).min(cy - 2);
                    surface.rect(
                        x + px(4),
                        cy - h,
                        g.cell - 2 * px(4),
                        2 * h,
                        h,
                        mix(bg, colors[0], 0.13),
                    );
                    text(x, end, cy, 13, colors[0], &pct(0));
                }
                5 => text(
                    x,
                    end,
                    cy,
                    15,
                    if colors[0] == red { red } else { fg },
                    &pct(0),
                ),
                _ => {}
            }
        }
        if b.start > 0 {
            fill(0, cy - px(5), px(2), cy + px(5), blue)
        }
        if b.start + g.count < b.items.len() {
            fill(g.width() - px(2), cy - px(5), g.width(), cy + px(5), blue)
        }
    });
    BitBlt(target, 0, 0, g.width(), g.height, dc, 0, 0, SRCCOPY);
    SelectObject(dc, previous);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn mode_migration_and_selection() {
        let mut p = Prefs::parse(&json!({"dual":true,"style":7}));
        assert!(p.widget);
        assert_eq!(p.style, 1);
        assert!(!Prefs::parse(&json!({"dual":true,"widget":false})).widget);
        assert!(!Prefs::parse(&json!({})).widget);
        let mut rows = data::demo();
        assert_eq!(selected(&rows, &p), vec![0, 1]);
        assert_eq!(selected(&rows[2..], &p), vec![0]);
        rows.push(rows[2].clone());
        p.selection = vec![rows[2].4.clone(), rows[0].4.clone()];
        assert_eq!(selected(&rows, &p), vec![0, 2]);
        rows.swap(2, 0);
        assert_eq!(selected(&rows, &p), vec![0, 2]);
        p.selection = vec!["gone".into()];
        assert!(selected(&rows, &p).is_empty());
    }
    #[test]
    fn stale_is_not_zero() {
        let mut r = data::demo().remove(0);
        r.2[0] = Some(data::Meter(0., 21));
        assert_eq!(value(&r, 0, 20), Some(0.));
        assert_eq!(value(&r, 0, 21), None);
        r.7[0] = 10;
        assert_eq!(value(&r, 0, 20), None);
    }
    #[test]
    fn win11_and_win10_taskbars() {
        for dpi in [96, 120, 144, 192] {
            let px = |v: i32| v * dpi / 96;
            let screen = RECT {
                left: 0,
                top: 0,
                right: px(1920),
                bottom: px(1080),
            };
            for height in [40, 48] {
                let bar = RECT {
                    top: screen.bottom - px(height),
                    ..screen
                };
                for style in 0..6 {
                    let g = layout(bar, screen, Some(px(1700)), dpi, style, 0, 3).unwrap();
                    assert_eq!(g.count, 3);
                    assert!(g.y >= bar.top && g.y + g.height <= bar.bottom);
                    assert!(g.x + g.width() < px(1700));
                    let fallback = layout(bar, screen, None, dpi, style, 8000, 50).unwrap();
                    assert_eq!(fallback.x, 0);
                    assert!(fallback.width() <= screen.right * 2 / 5);
                }
                let hidden = RECT {
                    top: screen.bottom - 2,
                    bottom: screen.bottom + px(height) - 2,
                    ..bar
                };
                assert!(layout(hidden, screen, None, dpi, 0, 0, 1).is_none());
            }
        }
    }
}

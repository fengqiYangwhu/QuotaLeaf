//! Standalone native Mini panel. The browser is needed only for settings.
use super::*;
use data::Row;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
const WIDTH: i32 = 366;
const LINE: i32 = 57;
const TOP: i32 = 42;
const BOTTOM: i32 = 37;
const MAX_ROWS: usize = 3;

// All providers store UNIX seconds. Use the timezone rule for the target date,
// including DST changes between the last successful read and the actual reset.
fn local_time(unix: i64) -> Option<SYSTEMTIME> {
    if unix <= 0 {
        return None;
    }
    let ticks = (unix as u64)
        .checked_add(11_644_473_600)?
        .checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut utc = zeroed();
        let mut local = zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTimeEx(null(), &utc, &mut local) == 0
        {
            return None;
        }
        Some(local)
    }
}
fn clock(t: SYSTEMTIME) -> String {
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}
fn dated(t: SYSTEMTIME) -> String {
    format!("{:02}/{:02} {}", t.wMonth, t.wDay, clock(t))
}
pub(super) fn stamp(unix: i64) -> Option<String> {
    local_time(unix).map(dated)
}
fn remaining_time(seconds: i64) -> String {
    let minutes = seconds.saturating_add(59) / 60;
    if seconds < 60 {
        format!("{} 秒", seconds)
    } else if minutes >= 1440 {
        format!(
            "{}天{}时{}分",
            minutes / 1440,
            minutes / 60 % 24,
            minutes % 60
        )
    } else if minutes >= 60 {
        format!("{}小时{}分", minutes / 60, minutes % 60)
    } else {
        format!("{} 分钟", minutes)
    }
}
fn clock_delay(seconds: i64) -> i64 {
    if seconds <= 60 {
        1
    } else {
        (seconds - 1) % 60 + 1
    }
}
fn refresh_text(at: i64, now: i64, focused: bool) -> String {
    let left = at.saturating_sub(now);
    let title = if focused {
        "此账号刷新"
    } else {
        "下次自动刷新"
    };
    if left <= 0 {
        return if focused {
            "此账号即将刷新"
        } else {
            "即将自动刷新"
        }
        .into();
    }
    if left >= 3600 {
        format!(
            "{title}  {}:{:02}:{:02}",
            left / 3600,
            left / 60 % 60,
            left % 60
        )
    } else {
        format!("{title}  {:02}:{:02}", left / 60, left % 60)
    }
}

// The discovery timer can run before any quota request. Only count down real
// account deadlines. All pools of one account share the same schedule.
#[derive(Debug, PartialEq, Eq)]
enum Poll {
    Waiting(i64, bool),
    Running(bool),
    Idle,
}
fn poll_state(busy: bool, focused: bool, pending: bool, next: Option<i64>) -> Poll {
    if pending || (busy && !focused) {
        Poll::Running(focused)
    } else if let Some(at) = next {
        Poll::Waiting(at, focused)
    } else {
        Poll::Idle
    }
}
fn demo_deadline(start: i64, delay: i64, now: i64) -> i64 {
    start + ((now - start).max(0) / delay + 1) * delay
}
fn next_refresh(s: &State, rows: &[usize], now: i64) -> Poll {
    let focused = match s.hovered {
        Hit::One(i) | Hit::Switch(i) if rows.contains(&i) => Some(s.rows[i].4.as_str()),
        _ => None,
    };
    let next = s
        .rows
        .iter()
        .filter(|r| {
            !r.4.is_empty() && focused.is_none_or(|id| r.4 == id) && !s.monitor.pending(&r.4)
        })
        .filter_map(|r| {
            if s.demo {
                Some(demo_deadline(
                    s.checked,
                    monitor::Health::default().delay(
                        &s.prefs,
                        &r.4,
                        std::slice::from_ref(r),
                        s.checked,
                    ),
                    now,
                ))
            } else {
                s.monitor.health.get(&r.4).map(|v| v.next)
            }
        })
        .filter(|&at| at > 0)
        .min();
    poll_state(
        s.busy,
        focused.is_some(),
        focused.is_some_and(|id| s.monitor.pending(id)),
        next.map(|at| at.max(s.events.retry)),
    )
}
fn time_text(r: &Row, k: usize, now: i64, pending: bool, countdown: bool) -> String {
    if countdown && r.7[k] == 0 {
        if let Some(m) = &r.2[k] {
            if m.1 > now {
                return remaining_time(m.1 - now);
            }
        }
    }
    reset(r, k, now, pending)
}
fn reset(r: &Row, k: usize, now: i64, pending: bool) -> String {
    if r.7[k] > 0 {
        return local_time(r.7[k])
            .map(|t| {
                format!(
                    "缓存 {:02}/{:02} {:02}:{:02}",
                    t.wMonth, t.wDay, t.wHour, t.wMinute
                )
            })
            .unwrap_or_else(|| "缓存".into());
    }
    match &r.2[k] {
        None => if pending { "查询中" } else { "暂无数据" }.into(),
        Some(m) if m.1 > 0 && m.1 <= now => if pending { "刷新中" } else { "待刷新" }.into(),
        Some(m) => stamp(m.1).unwrap_or_else(|| "重置未知".into()),
    }
}

fn visible(rows: &[Row], target: &str, active: &str) -> Vec<usize> {
    let mut chosen = Vec::with_capacity(MAX_ROWS);
    let mut ids = std::collections::HashSet::new();
    // Choose accounts first. Apply the saved pool only to the Mini surface.
    let first = [target, active]
        .into_iter()
        .filter(|id| !id.is_empty())
        .filter_map(|id| rows.iter().position(|r| r.4 == id));
    for i in first.chain(0..rows.len()) {
        let r = &rows[i];
        if r.0 != "QuotaLeaf" && !r.4.is_empty() && ids.insert(&r.4) {
            chosen.push(i);
        }
    }
    chosen
}
fn items(s: &State) -> Vec<usize> {
    visible(&s.rows, s.widget.focus.as_deref().unwrap_or(""), &s.active)
        .into_iter()
        .map(|i| s.prefs.pool_index(&s.rows, i, "mini"))
        .collect()
}
fn page(s: &State) -> (Vec<usize>, usize) {
    let all = items(s);
    let pages = all.len().div_ceil(MAX_ROWS).max(1);
    let first = s.mini_page.min(pages - 1) * MAX_ROWS;
    (all.into_iter().skip(first).take(MAX_ROWS).collect(), pages)
}
#[derive(PartialEq)]
pub(super) struct Anchor {
    login: String,
    slot: usize,
    position: usize,
    count: usize,
}
fn anchor(rows: &[Row], page: &[usize], hovered: Hit) -> Option<Anchor> {
    let (Hit::One(i) | Hit::Switch(i)) = hovered else {
        return None;
    };
    let row = rows.get(i)?;
    Some(Anchor {
        login: row.4.clone(),
        slot: row.6,
        position: page.iter().position(|&j| j == i)?,
        count: page.len(),
    })
}
pub(super) fn hover_anchor(s: &State) -> Option<Anchor> {
    if !s.mini_open || !matches!(s.hovered, Hit::One(_) | Hit::Switch(_)) {
        return None;
    }
    anchor(&s.rows, &page(s).0, s.hovered)
}
pub(super) fn check_hover(s: &mut State, before: Option<Anchor>) {
    if !s.mini_open {
        return;
    }
    // A pending press can belong to a different row after a rescan. Retain
    // only a hover that still refers to the same login at the same position.
    s.down = Hit::None;
    if before.is_none() || before != hover_anchor(s) {
        s.hovered = Hit::None;
    }
}
fn footer(n: usize) -> i32 {
    TOP + LINE * n.max(1) as i32
}
fn row_hovered(hovered: Hit, index: usize) -> bool {
    matches!(hovered,Hit::One(j)|Hit::Switch(j) if j==index)
}
pub(super) fn press(target: Hit, hovered: Hit) -> Hit {
    // The switch button only exists on the highlighted row. In particular,
    // never switch from a stale press after a refresh reordered the rows.
    match target {
        Hit::Switch(i) if !row_hovered(hovered, i) => Hit::None,
        _ => target,
    }
}
pub fn hit(s: &State, x: i32, y: i32) -> Hit {
    let (rows, pages) = page(s);
    if !(0..WIDTH).contains(&x) || y < 0 {
        return Hit::None;
    }
    if y < TOP {
        return match x {
            270..=312 => Hit::Pin,
            313..=357 => Hit::Menu,
            _ => Hit::None,
        };
    }
    let bottom = footer(rows.len());
    if y >= bottom {
        return if y >= bottom + BOTTOM {
            Hit::None
        } else if x >= 297 {
            Hit::Refresh
        } else if x >= 230 && pages > 1 {
            Hit::Next
        } else {
            Hit::None
        };
    }
    let Some(&i) = rows.get(((y - TOP) / LINE) as usize) else {
        return Hit::None;
    };
    if (111..159).contains(&x)
        && (7..31).contains(&((y - TOP) % LINE))
        && webbridge::can_switch(&s.rows[i], &s.active)
        && s.job.is_none()
        && !s.login_complete
    {
        Hit::Switch(i)
    } else {
        Hit::One(i)
    }
}
pub unsafe fn scroll(h: HWND, s: &mut State, up: bool) {
    let (_, pages) = page(s);
    s.mini_page = (s.mini_page + if up { pages - 1 } else { 1 }) % pages;
    s.hovered = Hit::None;
    s.down = Hit::None;
    show(h, s);
}
// Repaint at the next visible label change, never on a fixed background tick.
pub unsafe fn arm_clock(h: HWND, s: &mut State) {
    KillTimer(h, 3);
    let now = data::now();
    let (rows, _) = page(s);
    let refresh = (!s.events.paused()
        && s.job.is_none()
        && matches!(next_refresh(s, &rows, now), Poll::Waiting(at, _) if at > now))
    .then_some(now + 1);
    s.mini_label_due = rows
        .iter()
        .map(|&i| &s.rows[i])
        .flat_map(|r| r.2.iter().zip(r.7))
        .filter_map(|(m, cached)| m.as_ref().filter(|m| cached == 0 && m.1 > now).map(|m| m.1))
        .map(|at| {
            if s.prefs.time_style != "clock" {
                now + clock_delay(at - now)
            } else {
                at
            }
        })
        .min();
    let next = s.mini_label_due.into_iter().chain(refresh).min();
    if let Some(at) = next {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let delay = (at as u128 * 1000)
            .saturating_sub(ms)
            .clamp(10, 2_147_483_647);
        SetTimer(h, 3, delay as u32, None);
    }
}
pub unsafe fn tick(h: HWND, s: &mut State) {
    let full = s.mini_label_due.is_some_and(|at| at <= data::now());
    arm_clock(h, s);
    if full {
        InvalidateRect(h, null(), 0);
    } else {
        let mut rc = zeroed();
        if GetClientRect(h, &mut rc) != 0 {
            rc.top = footer(page(s).0.len()) * s.dpi / 96;
            InvalidateRect(h, &rc, 0);
        }
    }
}
pub unsafe fn show(h: HWND, s: &mut State) {
    let monitor = MonitorFromPoint(s.anchor, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return;
    }
    let r = info.rcWork;
    let mut xd = 96;
    let mut yd = 96;
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut xd, &mut yd);
    let (rows, pages) = page(s);
    s.mini_page = s.mini_page.min(pages - 1);
    let height = footer(rows.len()) + BOTTOM;
    arm_clock(h, s);
    s.dpi = (xd as i32)
        .min((r.right - r.left - 16) * 96 / WIDTH)
        .min((r.bottom - r.top - 16) * 96 / height)
        .max(72);
    let scale = |v: i32| (v * s.dpi + 47) / 96;
    let w = scale(WIDTH);
    let ht = scale(height);
    let edge = scale(8);
    let left = (s.anchor.x - w / 2)
        .min(r.right - w - edge)
        .max(r.left + edge);
    let top = (s.anchor.y - ht - edge)
        .min(r.bottom - ht - edge)
        .max(r.top + edge);
    let region = CreateRoundRectRgn(0, 0, w + 1, ht + 1, scale(36), scale(36));
    if SetWindowRgn(h, region, 0) == 0 {
        DeleteObject(region);
    }
    SetWindowPos(
        h,
        HWND_TOPMOST,
        left,
        top,
        w,
        ht,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    InvalidateRect(h, null(), 0);
}

pub unsafe fn paint(v: &render::Surface, s: &State, dirty_top: i32) {
    let dark = s.dark();
    let (bg, ink, dim, track, green, blue, red) = if dark {
        (
            0x1b2637, 0xf2f6ff, 0xb6c6d9, 0x404f65, 0x50dbb4, 0x78afff, 0xff9991,
        )
    } else {
        (
            0xf6f9fd, 0x182138, 0x536279, 0xdde7ef, 0x0db68b, 0x428afb, 0xb82f2a,
        )
    };
    let (rows, pages) = page(s);
    let now = data::now();
    let bottom = footer(rows.len());
    let line = paint::mix(bg, track, 0.75);
    let accent = if dark { 0x99c4ff } else { 0x2059af };
    let tint = paint::mix(bg, blue, if dark { 0.18 } else { 0.10 });
    v.rect(0, 0, WIDTH + 1, bottom + BOTTOM + 1, 0, bg);
    v.leaf(24, 22, 10);
    v.text(41, 22, 92, 16, 650, ink, false, "QuotaLeaf");
    // Short feedback belongs in the header. Keep the poll timer visible
    // while pinning, changing privacy or completing a refresh.
    let short_note = !s.notice_error
        && !s.notice.is_empty()
        && !s.busy
        && !s.events.offline
        && s.job.is_none()
        && v.measure(&s.notice, 12, 500) <= 134;
    let message = if short_note {
        s.notice.as_str()
    } else {
        "Mini"
    };
    v.text(
        133,
        23,
        137,
        12,
        500,
        if short_note { accent } else { dim },
        false,
        message,
    );
    for (hit, x, icon) in [(Hit::Pin, 292, "\u{e718}"), (Hit::Menu, 335, "\u{e713}")] {
        let on = hit == Hit::Pin && s.pinned;
        if on || s.hovered == hit {
            v.rect(x - 16, 8, 32, 28, 10, tint);
        }
        v.text(
            x - 16,
            22,
            32,
            16,
            500,
            if on { accent } else { dim },
            true,
            icon,
        );
    }
    v.rect(15, bottom, WIDTH - 30, 1, 0, line);
    let poll = next_refresh(s, &rows, now);
    let status = if let Some(job) = s.job {
        job.into()
    } else if s.events.offline && s.busy {
        "正在重试连接…".into()
    } else if s.events.offline {
        "网络离线 · 可点刷新重试".into()
    } else if !short_note && !s.notice.is_empty() && (!s.busy || s.notice_error) {
        s.notice.clone()
    } else {
        match poll {
            Poll::Waiting(at, focused) => refresh_text(at, now, focused),
            Poll::Running(true) => "正在刷新此账号…".into(),
            Poll::Running(false) => "正在刷新…".into(),
            Poll::Idle => "尚无刷新计划".into(),
        }
    };
    let symbol = if s.events.offline || s.notice_error {
        "\u{e7ba}"
    } else if s.busy && !matches!(poll, Poll::Waiting(..)) {
        "\u{e72c}"
    } else {
        "\u{e823}"
    };
    v.text(13, bottom + 18, 20, 13, 400, dim, true, symbol);
    v.text(
        37,
        bottom + 17,
        191,
        12,
        450,
        if s.notice_error { red } else { dim },
        false,
        &status,
    );
    if pages > 1 {
        if s.hovered == Hit::Next {
            v.rect(231, bottom + 4, 61, 26, 9, tint);
        }
        v.text(
            230,
            bottom + 17,
            64,
            12,
            550,
            accent,
            true,
            &format!("{} / {}  ›", s.mini_page + 1, pages),
        );
    }
    if s.hovered == Hit::Refresh {
        v.rect(296, bottom + 4, 58, 26, 9, tint);
    }
    v.text(
        295,
        bottom + 17,
        60,
        12,
        600,
        accent,
        true,
        if s.busy { "刷新中" } else { "刷新" },
    );
    // BeginPaint clips the copy to the invalid region. Skip the expensive
    // ring geometry and account text on footer-only clock ticks.
    if dirty_top >= bottom * s.dpi / 96 {
        return;
    }
    if rows.is_empty() {
        v.text(
            23,
            TOP + LINE / 2,
            300,
            14,
            500,
            dim,
            false,
            if s.busy {
                "正在检测本机账号…"
            } else {
                "还没有监控账号"
            },
        );
    }
    for (pos, i) in rows.into_iter().enumerate() {
        let r = &s.rows[i];
        let y = TOP + pos as i32 * LINE + LINE / 2;
        if pos != 0 {
            v.rect(
                62,
                y - LINE / 2,
                WIDTH - 82,
                1,
                0,
                paint::mix(bg, track, 0.75),
            );
        }
        let hovered = row_hovered(s.hovered, i);
        if hovered {
            v.rect(7, y - LINE / 2 + 1, WIDTH - 14, LINE - 2, 12, tint);
        }
        let current = r.0 == "Codex" && r.4 == s.active;
        let values = [0, 1].map(|k| paint::remaining(r, k, now));
        let colors = [0, 1].map(|k| {
            if r.7[k] > 0 {
                dim
            } else if values[k].is_some_and(|x| x < 10.) {
                red
            } else {
                [green, blue][k]
            }
        });
        v.rings(
            34,
            y,
            17,
            values,
            colors,
            track,
            bg,
            current.then_some(green),
        );
        let name = if s.prefs.private {
            let mut seen = std::collections::HashSet::new();
            let n = s.rows[..=i]
                .iter()
                .filter(|row| row.0 == r.0 && !row.4.is_empty() && seen.insert(&row.4))
                .count();
            format!("账号 {n}")
        } else {
            r.display(&s.aliases)
        };
        let switch =
            hovered && webbridge::can_switch(r, &s.active) && s.job.is_none() && !s.login_complete;
        v.text(
            60,
            y - 9,
            if switch { 49 } else { 100 },
            15,
            600,
            ink,
            false,
            &name,
        );
        if switch {
            let hot = s.hovered == Hit::Switch(i);
            v.rect(
                111,
                y - 21,
                48,
                24,
                10,
                if hot {
                    accent
                } else {
                    paint::mix(bg, blue, 0.19)
                },
            );
            v.text(
                111,
                y - 9,
                48,
                12,
                600,
                if hot { bg } else { accent },
                true,
                "切换",
            );
        }
        let sub = if current {
            format!("{} · 当前", r.0)
        } else if !s.prefs.private && !r.pool().is_empty() {
            format!("AG · {}", r.pool())
        } else {
            r.0.clone()
        };
        v.text(60, y + 11, 105, 11, 450, dim, false, &sub);
        for k in 0..2 {
            let cached = r.7[k] > 0;
            let low = values[k].is_some_and(|x| x < 10.) && !cached;
            let label = match r.3[k] {
                "5h" => "5 小时",
                "7d" => "7 天",
                s => s,
            };
            let x = 163 + k as i32 * 96;
            v.text(x, y - 9, 43, 11, 500, dim, true, label);
            let pct = values[k]
                .map(|n| format!("{}%", if n < 10. { n.floor() } else { n.round() }))
                .unwrap_or_else(|| "—".into());
            v.text(
                x + 40,
                y - 9,
                51,
                18,
                600,
                if cached {
                    dim
                } else if low {
                    red
                } else {
                    ink
                },
                true,
                &pct,
            );
            v.text(
                x,
                y + 11,
                94,
                11,
                450,
                dim,
                true,
                &time_text(
                    r,
                    k,
                    now,
                    s.monitor.pending(&r.4),
                    s.prefs.time_style != "clock",
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hover_stays_only_on_same_login_slot_and_position() {
        let mut rows = data::demo();
        let before = anchor(&rows, &[0, 1, 2], Hit::Switch(1));
        rows[0].2 = [None, None];
        assert!(before == anchor(&rows, &[0, 1, 2], Hit::Switch(1)));
        assert!(before != anchor(&rows, &[1, 0, 2], Hit::Switch(1)));
        rows[1].6 += 1;
        assert!(before != anchor(&rows, &[0, 1, 2], Hit::Switch(1)));
        rows[1].6 -= 1;
        rows[1].4 = "replacement".into();
        assert!(before != anchor(&rows, &[0, 1, 2], Hit::Switch(1)));
    }
    #[test]
    fn only_the_pending_row_shows_a_busy_label() {
        assert_eq!(
            poll_state(true, true, false, Some(321)),
            Poll::Waiting(321, true)
        );
        assert_eq!(poll_state(true, true, true, None), Poll::Running(true));
        assert_eq!(
            poll_state(true, false, false, Some(321)),
            Poll::Running(false)
        );
        assert_eq!(poll_state(false, false, false, None), Poll::Idle);
        assert_eq!(demo_deadline(100, 60, 159), 160);
        assert_eq!(demo_deadline(100, 60, 160), 220);
        assert_eq!(demo_deadline(100, 60, 701), 760);
    }
    #[test]
    fn require_visible_switch_on_the_same_row() {
        let target = Hit::Switch(1);
        assert_eq!(press(target, Hit::None), Hit::None);
        assert_eq!(press(target, Hit::One(0)), Hit::None);
        assert_eq!(press(target, Hit::One(1)), target);
        assert_eq!(press(target, target), target);
        assert_eq!(press(Hit::One(1), Hit::None), Hit::One(1));
    }
    #[test]
    fn next_poll_uses_elapsed_seconds_without_rolling_over() {
        assert_eq!(refresh_text(399, 100, false), "下次自动刷新  04:59");
        assert_eq!(refresh_text(101, 100, true), "此账号刷新  00:01");
        assert_eq!(refresh_text(3700, 100, true), "此账号刷新  1:00:00");
        assert_eq!(refresh_text(99, 100, false), "即将自动刷新");
        assert_eq!(remaining_time(3 * 86400 + 7 * 3600 + 30 * 60), "3天7时30分");
    }
    #[test]
    fn countdown_changes_at_exact_boundaries_and_stops_on_expiry() {
        assert_eq!(clock_delay(121), 1);
        assert_eq!(clock_delay(120), 60);
        assert_eq!(clock_delay(59), 1);
        let mut row = data::demo().remove(0);
        row.2[0] = Some(data::Meter(12., 160));
        assert_eq!(time_text(&row, 0, 100, false, true), "1 分钟");
        assert_eq!(time_text(&row, 0, 101, false, true), "59 秒");
        assert_eq!(time_text(&row, 0, 160, false, true), "待刷新");
        row.7[0] = 101;
        assert!(time_text(&row, 0, 160, false, true).starts_with("缓存"));
    }
    #[test]
    fn timestamps_use_each_quota_window_and_expire_independently() {
        let mut r = data::demo().remove(0);
        let now = 1_800_000_000;
        r.2 = [
            Some(data::Meter(42., now + 1)),
            Some(data::Meter(60., now + 86_403)),
        ];
        assert_eq!(reset(&r, 0, now, false), stamp(now + 1).unwrap());
        assert_eq!(reset(&r, 1, now, false), stamp(now + 86_403).unwrap());
        assert_ne!(reset(&r, 0, now, false), reset(&r, 1, now, false));
        assert_eq!(reset(&r, 0, now + 1, false), "待刷新");
        assert_eq!(reset(&r, 0, now + 1, true), "刷新中");
        assert_eq!(paint::remaining(&r, 0, now + 1), None);
        r.7[0] = now - 10;
        assert!(reset(&r, 0, now + 1, false).starts_with("缓存 "));
        r.2[1] = Some(data::Meter(0., 0));
        assert_eq!(reset(&r, 1, now, false), "重置未知");
        assert_eq!(stamp(i64::MAX), None);
    }
    #[test]
    fn prioritizes_pointer_then_current_and_skips_duplicate_pools() {
        let mut r = data::demo();
        r.insert(1, r[0].clone());
        assert_eq!(visible(&r, &r[4].4, &r[2].4), [4, 2, 0, 3]);
        assert_eq!(visible(&r, "", ""), [0, 2, 3, 4]);
        assert_eq!(visible(&r, "missing", &r[0].4), [0, 2, 3, 4]);
        assert!(visible(&[data::empty_row()], "", "").is_empty());
    }
}

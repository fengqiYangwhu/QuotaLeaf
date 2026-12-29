use super::*;
use windows_sys::Win32::{Graphics::Gdi::*, System::Registry::*};
pub unsafe fn dark() -> bool {
    // Preview only. Never change the desktop theme.
    static PREVIEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *PREVIEW.get_or_init(|| {
        std::env::args().any(|s| s == "--demo") && std::env::args().any(|s| s == "--dark")
    }) {
        return true;
    }
    let mut value = 1u32;
    RegGetValueW(
        HKEY_CURRENT_USER,
        wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
        wide("AppsUseLightTheme").as_ptr(),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut value as *mut u32).cast(),
        &mut 4,
    );
    value == 0
}
pub fn rgb(v: u32) -> u32 {
    v.swap_bytes() >> 8
}
pub fn mix(a: u32, b: u32, f: f64) -> u32 {
    let mut result = 0;
    for shift in [0, 8, 16] {
        let x = ((a >> shift) & 255) as f64;
        let y = ((b >> shift) & 255) as f64;
        result |= ((x + (y - x) * f).round() as u32) << shift
    }
    result
}
pub unsafe fn icon(value: Option<i32>) -> HICON {
    let mut bits = [0u8; 4096];
    let mask = [0u8; 128];
    for y in 0..32 {
        for x in 0..32 {
            let a = x as f64 - 15.5;
            let b = y as f64 - 15.5;
            let d = a.hypot(b);
            let i = (y * 32 + x) * 4;
            let angle = a.atan2(-b).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
            let alpha = (3.3 - (d - 11.6).abs()).clamp(0., 1.);
            let hue = match value {
                Some(p) if angle >= p as f64 / 100. => 0x8391a5,
                Some(0..=9) => 0xff644c,
                Some(10..=24) => 0xfba52b,
                Some(_) => 0x10c294,
                None if a > 0. && b < 0. => 0x76c4ff,
                None => 0x1dd5b3,
            };
            let intensity = if hue == 0x8391a5 { 0.58 } else { 1. };
            let opacity = if d < 3.0 && value.is_none() {
                1.
            } else {
                alpha * intensity
            };
            for j in 0..3 {
                bits[i + j] = (((hue >> (8 * j)) & 255) as f64 * opacity) as u8;
            }
            bits[i + 3] = (255. * opacity) as u8;
        }
    }
    CreateIcon(null_mut(), 32, 32, 1, 32, mask.as_ptr(), bits.as_ptr())
}
pub fn palette() -> (u32, u32, u32, u32, u32, u32, u32) {
    if unsafe { dark() } {
        (
            0x222427, 0xf6f8fa, 0xb2bbc7, 0x3a3d42, 0x73b8ff, 0x5fdfbc, 0xff968e,
        )
    } else {
        (
            0xffffff, 0x20242c, 0x596371, 0xe8ebef, 0x0062ce, 0x007259, 0xb13027,
        )
    }
}

pub unsafe fn brand(dc: HDC, x: i32, y: i32, r: i32, bg: u32, track: u32, green: u32, blue: u32) {
    widget::rings(
        dc,
        x,
        y,
        r,
        [Some(78.), Some(53.)],
        [green, blue],
        track,
        bg,
        None,
    )
}

pub(super) fn remaining(row: &data::Row, k: usize, now: i64) -> Option<f64> {
    let m = row.2[k].as_ref()?;
    (row.7[k] > 0 || m.1 == 0 || m.1 > now).then_some(m.0)
}
fn percentage(v: Option<f64>, cached: bool) -> String {
    match v {
        Some(x) if !cached && x < 10. => format!("↓ {}%", x.floor()),
        Some(x) => format!("{x:.0}%"),
        None => "—".into(),
    }
}
fn reset_text(row: &data::Row, k: usize, t: i64, pending: bool) -> String {
    if pending && k == 0 {
        return if row.7[k] > 0 {
            "缓存 · 刷新中"
        } else {
            "刷新中…"
        }
        .into();
    }
    if row.7[k] > 0 {
        return format!("缓存 {}", monitor::age(row.7[k]));
    }
    let Some(m) = &row.2[k] else {
        return "—".into();
    };
    if m.1 == 0 {
        return "—".into();
    }
    let dt = m.1 - t;
    if dt <= 0 {
        "待刷新".into()
    } else if dt >= 86400 {
        format!("{}d {}h", dt / 86400, dt % 86400 / 3600)
    } else if dt >= 3600 {
        format!("{}h {}m", dt / 3600, dt % 3600 / 60)
    } else {
        format!("{}m", (dt + 59) / 60)
    }
}
pub unsafe fn draw(h: HWND, s: &State) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let scale = if s.dpi <= 120 { 2 } else { 1 };
    let (w, height) = (rc.right * scale, rc.bottom * scale);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, w, height);
    let last = SelectObject(dc, bmp);
    let px = |n: i32| (n * s.dpi * scale + 48) / 96;
    let (bg, fg, dim, line, blue, green, red) = palette();
    let (mint, sky) = if bg == 0xffffff {
        (0x149c7c, 0x4588e6)
    } else {
        (0x4dd7b0, 0x78aeff)
    };
    let box_at = |x: i32, y: i32, width: i32, ht: i32, r: i32, c: u32| {
        let brush = CreateSolidBrush(rgb(c));
        let region = CreateRoundRectRgn(
            px(x),
            px(y),
            px(x + width) + 1,
            px(y + ht) + 1,
            px(r * 2),
            px(r * 2),
        );
        FillRgn(dc, region, brush);
        DeleteObject(region);
        DeleteObject(brush);
    };
    box_at(0, 0, 396, s.height() + 2, 0, bg);
    SetBkMode(dc, TRANSPARENT as i32);
    let text =
        |x: i32, y: i32, width: i32, size: i32, bold: bool, color: u32, center: bool, txt: &str| {
            let sym = txt.starts_with(|c: char| ('\u{e700}'..='\u{efff}').contains(&c));
            let face = if sym {
                "Segoe MDL2 Assets"
            } else if txt.is_ascii() || txt.starts_with('↓') {
                "Segoe UI"
            } else {
                "Microsoft YaHei UI"
            };
            let font = CreateFontW(
                -px(size),
                0,
                0,
                0,
                if bold { 700 } else { 400 },
                0,
                0,
                0,
                1,
                0,
                0,
                4,
                0,
                wide(face).as_ptr(),
            );
            let old = SelectObject(dc, font);
            SetTextColor(dc, rgb(color));
            let mut r = RECT {
                left: px(x),
                top: px(y - 15),
                right: px(x + width),
                bottom: px(y + 15),
            };
            DrawTextW(
                dc,
                wide(txt).as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | DT_NOPREFIX
                    | if center { DT_CENTER } else { 0 },
            );
            SelectObject(dc, old);
            DeleteObject(font);
        };
    let pill = |hit: Hit, x: i32, cy: i32, width: i32, ht: i32, base: f64| {
        let alpha = if hit == s.down {
            0.17
        } else if hit == s.hovered {
            0.11
        } else {
            base
        };
        if alpha > 0. {
            box_at(x, cy - ht / 2, width, ht, 9, mix(bg, blue, alpha))
        }
    };
    let action = |hit: Hit, x: i32, y: i32, width: i32, icon: &str, label: &str, on: bool| {
        pill(hit, x, y, width, 34, if on { 0.06 } else { 0. });
        let color = if on || s.hovered == hit { blue } else { dim };
        let start = x + (width - 21 - label.chars().count() as i32 * 13) / 2;
        text(start, y, 17, 15, false, color, true, icon);
        text(start + 21, y, width - 20, 13, false, color, false, label);
    };
    brand(dc, px(31), px(29), px(13), bg, line, mint, sky);
    text(52, 29, 94, 17, true, fg, false, "QuotaLeaf");
    let model = s.model.replacen("最近会话 · ", "最近 · ", 1);
    text(
        147,
        29,
        156,
        12,
        false,
        dim,
        false,
        if s.prefs.private {
            "隐私模式"
        } else {
            &model
        },
    );
    action(
        Hit::Pin,
        304,
        29,
        78,
        "\u{e718}",
        if s.pinned { "已固定" } else { "固定" },
        s.pinned,
    );
    let common = s.rows.iter().all(|r| r.3 == ["5h", "7d"]);
    text(20, 65, 172, 12, false, dim, false, "账号");
    for k in 0..2 {
        let x = QUOTAS + k * 78 + 39;
        let label = if common {
            ["5 小时", "7 天"]
        } else {
            ["额度一", "额度二"]
        };
        let width = if common { [40, 30] } else { [38, 38] };
        let start = x - width[k as usize] / 2 - 6;
        box_at(start, 62, 7, 7, 4, [mint, sky][k as usize]);
        text(start + 12, 65, 54, 12, false, dim, false, label[k as usize]);
    }
    let t = data::now();
    for (i, r) in s.rows.iter().skip(s.offset).take(s.visible()).enumerate() {
        let y = HEADER + i as i32 * ROW;
        let cy = y + ROW / 2;
        let idx = s.offset + i;
        box_at(18, y, 358, 1, 0, line);
        if r.0 == "QuotaLeaf" {
            text(20, cy, 230, 14, true, fg, false, &r.1);
            pill(Hit::Menu, 260, cy, 112, 34, 0.07);
            text(260, cy, 112, 13, true, blue, true, "＋ 添加账号");
            continue;
        }
        if s.widget.focus.as_ref() == Some(&r.4) && !s.prefs.private {
            box_at(5, y + 15, 3, 44, 2, blue);
        }
        let codex = r.0 == "Codex";
        let edited = s.hovered == Hit::Alias(idx) && !s.prefs.private;
        let end = if codex { SWITCH } else { QUOTAS };
        pill(Hit::Alias(idx), 55, cy, end - 55, 56, 0.);
        pill(Hit::One(idx), QUOTAS, cy, 158, 56, 0.);
        let vals = [0, 1].map(|k| remaining(r, k, t));
        let tones = [0, 1].map(|k| {
            if r.7[k] > 0 {
                dim
            } else if vals[k].is_some_and(|v| v < 10.) {
                red
            } else {
                [mint, sky][k]
            }
        });
        widget::rings(dc, px(35), px(cy), px(17), vals, tones, line, bg, None);

        let label = if s.prefs.private {
            format!("账号 {:02}", idx + 1)
        } else {
            r.display(&s.aliases)
        };
        let detail =
            if !s.prefs.private && (r.0 == "Antigravity" || r.2.iter().all(Option::is_none)) {
                r.1.split_once(" · ")
                    .map(|(_, detail)| format!("{} · {detail}", r.0))
            } else {
                None
            };
        text(62, cy - 11, end - 66, 15, true, fg, false, &label);
        let subtitle = detail.as_deref().unwrap_or(&r.0);
        text(
            62,
            cy + 11,
            end - 66,
            12,
            false,
            if edited { blue } else { dim },
            false,
            if edited {
                "点击编辑别名"
            } else {
                subtitle
            },
        );
        if codex {
            if !r.4.is_empty() && r.4 == s.active {
                text(166, cy, 16, 13, false, green, true, "\u{e73e}");
                text(184, cy, 36, 12, false, green, false, "当前");
            } else if s.active.is_empty() || r.6 == 0 || r.4.is_empty() {
                text(SWITCH, cy, 55, 12, false, dim, true, "未知");
            } else {
                pill(Hit::Switch(idx), 166, cy, 48, 30, 0.078);
                text(166, cy, 48, 12, true, blue, true, "切换");
            }
        }
        let pending = s.monitor.pending(&r.4);
        for k in 0..2 {
            let x = QUOTAS + k as i32 * 78;
            let val = percentage(vals[k], r.7[k] > 0);
            let tm = reset_text(r, k, t, pending);
            let color = if r.7[k] > 0 || vals[k].is_none() {
                dim
            } else if tones[k] == red {
                red
            } else {
                fg
            };
            if !common {
                text(x, cy - 20, 78, 11, false, dim, true, r.3[k]);
            }
            text(
                x,
                if common { cy - 10 } else { cy },
                78,
                18,
                true,
                color,
                true,
                &val,
            );
            text(
                x,
                if common { cy + 12 } else { cy + 20 },
                78,
                12,
                false,
                dim,
                true,
                &tm,
            );
        }
    }
    let footer = s.height() - FOOTER;
    box_at(0, footer, 394, 1, 0, line);
    let info = if let Some(m) = s.job {
        m.into()
    } else if !s.notice.is_empty() {
        s.notice.clone()
    } else if let Hit::One(i) = s.hovered {
        if let Some(r) = s.rows.get(i) {
            if let Some(h) = s.monitor.health.get(&r.4) {
                format!("{} · {} · 单独刷新", h.status, monitor::age(h.last))
            } else {
                "点击刷新此账号".into()
            }
        } else {
            String::new()
        }
    } else if matches!(s.hovered, Hit::Alias(_)) {
        "点击名称设置别名".into()
    } else if matches!(s.hovered, Hit::Switch(_)) {
        "切换本机 Codex 登录".into()
    } else if s.busy {
        "刷新中…".into()
    } else if s.rows.len() > s.visible() {
        format!(
            "{}–{} / {}  ·  滚轮翻页",
            s.offset + 1,
            s.offset + s.visible(),
            s.rows.len()
        )
    } else {
        if t - s.checked < 60 {
            format!("{} 项  ·  刚刚检查", s.rows.len())
        } else {
            format!(
                "{} 项  ·  {} 分钟前检查",
                s.rows.len(),
                (t - s.checked).max(0) / 60
            )
        }
    };
    text(
        19,
        footer + 25,
        226,
        12,
        false,
        if s.job.is_some() || !s.notice.is_empty() {
            blue
        } else {
            dim
        },
        false,
        &info,
    );
    action(
        Hit::Refresh,
        248,
        footer + 25,
        70,
        "\u{e72c}",
        if s.busy { "刷新中" } else { "刷新" },
        s.busy,
    );
    action(Hit::Menu, 319, footer + 25, 65, "\u{e713}", "设置", false);
    if scale == 1 {
        BitBlt(target, 0, 0, w, height, dc, 0, 0, SRCCOPY);
    } else {
        SetStretchBltMode(target, HALFTONE);
        SetBrushOrgEx(target, 0, 0, null_mut());
        StretchBlt(
            target, 0, 0, rc.right, rc.bottom, dc, 0, 0, w, height, SRCCOPY,
        );
    }
    SelectObject(dc, last);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_low_and_cached_are_distinct() {
        let mut row = data::demo().remove(0);
        row.2[0] = Some(data::Meter(9.8, 100));
        assert_eq!(percentage(remaining(&row, 0, 90), false), "↓ 9%");
        assert_eq!(percentage(remaining(&row, 0, 100), false), "—");
        assert_eq!(reset_text(&row, 0, 100, false), "待刷新");
        row.7[0] = 85;
        assert_eq!(remaining(&row, 0, 110), Some(9.8));
        assert!(reset_text(&row, 0, 110, false).starts_with("缓存"));
        assert_eq!(percentage(Some(0.), false), "↓ 0%");
        assert_eq!(percentage(Some(10.), false), "10%");
    }
}

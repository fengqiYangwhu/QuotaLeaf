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
            0x2b3039, 0xf5f7fc, 0xb4c0d1, 0x3a424f, 0x96bfff, 0x78e9c7, 0xff9c89,
        )
    } else {
        (
            0xffffff, 0x182133, 0x536075, 0xe0e6ee, 0x2058b6, 0x006b55, 0xb03721,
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
    let mut dirty = zeroed();
    if s.mini_open {
        GetUpdateRect(h, &mut dirty, 0);
    }
    buffered(h, s.dpi, |v| {
        if s.mini_open {
            mini::paint(v, s, dirty.top)
        } else {
            popup(v, s)
        }
    });
}
pub unsafe fn buffered(h: HWND, dpi: i32, draw: impl FnMut(&render::Surface)) {
    let mut ps = zeroed();
    let target = BeginPaint(h, &mut ps);
    let mut rc = zeroed();
    GetClientRect(h, &mut rc);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, rc.right, rc.bottom);
    let last = SelectObject(dc, bmp);
    render::Surface::frame(dc, rc.right, rc.bottom, dpi, draw);
    BitBlt(target, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, last);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}
unsafe fn popup(v: &render::Surface, s: &State) {
    let (card, fg, dim, line, blue, green, red) = palette();
    let (bg, mint, sky, track, tint) = if card == 0xffffff {
        (0xf7f9fc, 0x0bb18a, 0x3186f2, 0xe2e9ef, 0xe7f3ee)
    } else {
        (0x22262e, 0x38d9a7, 0x5ca7ff, 0x424955, 0x243e38)
    };
    let l = s.layout();
    let footer = l.height() - FOOTER;
    let t = data::now();
    let text =
        |x, y, w, z, weight, c, center, txt: &str| v.text(x, y, w, z, weight, c, center, txt);
    let pill = |hit, x, cy, w, h, base| {
        let a = if s.down == hit {
            0.16
        } else if s.hovered == hit {
            0.09
        } else {
            base
        };
        if a > 0. {
            v.rect(x, cy - h / 2, w, h, 9, mix(bg, blue, a))
        }
    };
    let tag = |x, y| {
        v.rect(x, y - 10, 50, 20, 10, tint);
        text(x + 4, y, 13, 11, 500, green, true, "\u{e73e}");
        text(x + 18, y, 30, 11, 500, green, true, "当前");
    };
    v.rect(0, 0, WIDTH + 1, l.height() + 1, 0, bg);
    v.leaf(33, 32, 13);
    text(53, 32, 92, 18, 650, fg, false, "QuotaLeaf");
    v.rect(149, 24, 1, 16, 0, line);
    let model = s.model.replacen("最近会话 · ", "最近 · ", 1);
    text(
        159,
        32,
        122,
        12,
        400,
        dim,
        false,
        if s.prefs.private {
            "隐私模式"
        } else {
            &model
        },
    );
    pill(Hit::Layout, 286, 32, 32, 32, 0.);
    let icon = if s.hovered == Hit::Layout { blue } else { dim };
    if s.prefs.focus_layout {
        for y in [26, 31, 36] {
            v.rect(294, y, 3, 2, 1, icon);
            v.rect(299, y, 11, 2, 1, icon)
        }
    } else {
        v.rect(294, 25, 16, 8, 2, icon);
        v.rect(294, 35, 16, 1, 0, icon);
        v.rect(294, 38, 16, 1, 0, icon);
    }
    for (hit, x, glyph, on) in [
        (Hit::Pin, 338, "\u{e718}", s.pinned),
        (Hit::Menu, 374, "\u{e713}", false),
    ] {
        pill(hit, x - 16, 32, 32, 32, if on { 0.08 } else { 0. });
        text(
            x - 16,
            32,
            32,
            16,
            400,
            if on || s.hovered == hit { blue } else { dim },
            true,
            glyph,
        );
    }
    let common = s.rows.iter().all(|r| r.3 == ["5h", "7d"]);
    let legend = |cx: i32, y: i32, k: usize, name: &str| {
        let width = match name {
            "5h" => 38,
            "7d" => 28,
            _ => 36,
        };
        let start = cx - width / 2 - 5;
        v.rect(start, y - 3, 7, 7, 4, [mint, sky][k]);
        text(
            start + 11,
            y,
            52,
            12,
            500,
            dim,
            false,
            match name {
                "5h" => "5 小时",
                "7d" => "7 天",
                s => s,
            },
        );
    };
    if l.hero.is_none() {
        text(25, 79, 170, 12, 500, dim, false, "账号");
        for k in 0..2 {
            legend(
                261 + 86 * k as i32,
                79,
                k,
                if common {
                    ["5h", "7d"][k]
                } else {
                    ["额度一", "额度二"][k]
                },
            )
        }
    }
    let items = l.hero.map(|i| (i, HEADER)).into_iter().chain(l.items());
    for (idx, top) in items {
        let r = &s.rows[idx];
        let hero = l.hero == Some(idx);
        let small = l.hero.is_some() && !hero;
        let cy = top + if hero { 76 } else { l.row_height() / 2 };
        if r.0 == "QuotaLeaf" {
            text(22, cy, 233, 14, 600, fg, false, &r.1);
            pill(Hit::Menu, 260, cy, 122, 34, 0.07);
            text(260, cy, 122, 13, 600, blue, true, "＋ 添加账号");
            continue;
        }
        if top > l.first_y() {
            let x = if small { 24 } else { 73 };
            v.rect(x, top, 385 - x, 1, 0, line)
        }
        let vals = [0, 1].map(|k| remaining(r, k, t));
        let tones = [0, 1].map(|k| {
            if r.7[k] > 0 {
                dim
            } else if vals[k].is_some_and(|p| p < 10.) {
                red
            } else {
                [mint, sky][k]
            }
        });
        let codex = r.0 == "Codex";
        let edited = s.hovered == Hit::Alias(idx) && !s.prefs.private;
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
        let subtitle = detail.as_deref().unwrap_or(&r.0);
        if hero {
            v.rect(15, top + 2, 378, 152, 18, mix(bg, fg, 0.045));
            v.rect(15, top, 378, 152, 18, line);
            v.rect(16, top + 1, 376, 150, 17, card);
            pill(Hit::Alias(idx), 26, top + 26, 236, 34, 0.);
            text(
                34,
                top + 26,
                182,
                16,
                600,
                if edited { blue } else { fg },
                false,
                &label,
            );
            text(
                45 + v.measure(&label, 16, 600).min(182),
                top + 27,
                65,
                13,
                400,
                dim,
                false,
                "Codex",
            );
            tag(323, top + 26);
            pill(Hit::One(idx), 24, top + 96, 360, 92, 0.);
            v.rings(77, top + 96, 40, vals, tones, track, card, None);
            v.leaf(77, top + 96, 12);
        } else {
            let left = if small { 24 } else { 73 };
            let end = if codex { SWITCH } else { QUOTAS };
            pill(Hit::Alias(idx), left - 6, cy, end - left + 4, 56, 0.);
            pill(Hit::One(idx), QUOTAS, cy, 173, 56, 0.);
            if !small {
                v.rings(43, cy, 20, vals, tones, track, bg, None)
            }
            text(
                left,
                cy - 11,
                end - left - 4,
                if small { 15 } else { 16 },
                600,
                if edited { blue } else { fg },
                false,
                &label,
            );
            text(left, cy + 12, end - left - 4, 12, 400, dim, false, subtitle);
            if codex {
                if !r.4.is_empty() && r.4 == s.active {
                    tag(SWITCH, cy - 11)
                } else if s.active.is_empty() || r.6 == 0 || r.4.is_empty() {
                    text(SWITCH, cy - 11, 53, 12, 400, dim, true, "未知")
                } else {
                    pill(Hit::Switch(idx), SWITCH, cy - 11, 56, 30, 0.);
                    text(SWITCH + 3, cy - 11, 18, 13, 400, blue, true, "\u{e8ab}");
                    text(SWITCH + 21, cy - 11, 31, 12, 500, blue, true, "切换");
                }
            }
        }
        if s.widget.focus.as_ref() == Some(&r.4) && !s.prefs.private {
            v.rect(6, cy - 19, 3, 38, 2, sky)
        }
        let pending = s.monitor.pending(&r.4);
        for k in 0..2 {
            let val = percentage(vals[k], r.7[k] > 0);
            let tm = if s.prefs.time_style == "clock" && r.7[k] == 0 && !pending {
                r.2[k]
                    .as_ref()
                    .filter(|m| m.1 > t)
                    .and_then(|m| mini::stamp(m.1))
                    .map(|mut text| {
                        text.truncate(11);
                        text
                    })
                    .unwrap_or_else(|| reset_text(r, k, t, pending))
            } else {
                reset_text(r, k, t, pending)
            };
            let c = if r.7[k] > 0 || vals[k].is_none() {
                dim
            } else if tones[k] == red {
                red
            } else {
                fg
            };
            let x = QUOTAS + 86 * k as i32;
            if hero {
                let cx = 192 + 124 * k as i32;
                legend(cx, top + 62, k, r.3[k]);
                text(cx - 57, top + 95, 114, 30, 600, c, true, &val);
                text(cx - 57, top + 127, 114, 12, 400, dim, true, &tm);
            } else if small {
                let label = r.3[k];
                let tw = v.measure(label, 11, 500).min(31);
                let vw = (v.measure(&val, 16, 600) - 3).clamp(18, 53);
                let left = x + (86 - tw - vw - 5) / 2;
                text(left, cy - 9, tw + 2, 11, 500, dim, false, label);
                text(left + tw + 5, cy - 10, vw + 5, 16, 600, c, false, &val);
                text(x, cy + 11, 84, 12, 400, dim, true, &tm);
            } else {
                if !common {
                    text(x, cy - 24, 86, 11, 500, dim, true, r.3[k])
                }
                text(
                    x,
                    if common { cy - 12 } else { cy },
                    86,
                    21,
                    600,
                    c,
                    true,
                    &val,
                );
                text(
                    x,
                    if common { cy + 14 } else { cy + 23 },
                    86,
                    12,
                    400,
                    dim,
                    true,
                    &tm,
                );
            }
        }
    }
    v.rect(0, footer, WIDTH, 1, 0, line);
    let info = if let Some(m) = s.job {
        m.into()
    } else if !s.notice.is_empty() {
        s.notice.clone()
    } else if s.hovered == Hit::Layout {
        if s.prefs.focus_layout {
            "切换到轻盈列表"
        } else {
            "切换到当前账号优先"
        }
        .into()
    } else if s.hovered == Hit::Pin {
        if s.pinned {
            "取消固定"
        } else {
            "固定面板"
        }
        .into()
    } else if s.hovered == Hit::Menu {
        "设置与账号管理".into()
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
        "点击名称编辑别名".into()
    } else if matches!(s.hovered, Hit::Switch(_)) {
        "切换本机 Codex 登录".into()
    } else if s.busy {
        "刷新中…".into()
    } else if l.hero.is_some() && s.rows.len() > s.visible() {
        format!("另有 {} 个账号 · 滚轮翻页", s.rows.len() - s.visible())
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
        21,
        footer + 26,
        265,
        12,
        400,
        if s.job.is_some() || !s.notice.is_empty() {
            blue
        } else {
            dim
        },
        false,
        &info,
    );
    pill(Hit::Refresh, 293, footer + 26, 98, 34, 0.);
    let c = if s.busy || s.hovered == Hit::Refresh {
        blue
    } else {
        dim
    };
    text(301, footer + 26, 22, 14, 400, c, true, "\u{e72c}");
    text(
        325,
        footer + 26,
        63,
        13,
        500,
        c,
        true,
        if s.busy { "刷新中" } else { "刷新全部" },
    );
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

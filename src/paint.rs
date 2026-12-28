use super::*;
use windows_sys::Win32::{Graphics::Gdi::*, System::Registry::*};
pub unsafe fn dark() -> bool {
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
unsafe fn ring(dc: HDC, cx: i32, cy: i32, r: i32, f: f64, col: u32, track: u32, bg: u32) {
    for y in -r..=r {
        for x in -r..=r {
            let dx = x as f64;
            let dy = y as f64;
            let radius = r as f64 * 0.79;
            let opacity = (0.5 + r as f64 * 0.165 - (dx.hypot(dy) - radius).abs()).clamp(0., 1.);
            if opacity > 0. {
                let angle = dx.atan2(-dy).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
                SetPixelV(
                    dc,
                    cx + x,
                    cy + y,
                    rgb(mix(bg, if angle < f { col } else { track }, opacity)),
                );
            }
        }
    }
}
pub unsafe fn icon(value: Option<i32>, number: usize, current: bool) -> HICON {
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
            let accent = if number == 2 { 0x9875ff } else { 0x10c294 };
            let dot = current && (a - 10.).hypot(b - 10.) <= 4.;
            let digit = number > 0
                && (10..22).contains(&x)
                && (9..23).contains(&y)
                && [
                    [0b010, 0b110, 0b010, 0b010, 0b111],
                    [0b111, 0b001, 0b111, 0b100, 0b111],
                ][number - 1][(y - 9) * 5 / 14]
                    & (4 >> ((x - 10) / 4))
                    != 0;
            let hue = match value {
                _ if dot => 0x2699ff,
                Some(0..=9) if digit => 0xff644c,
                Some(10..=24) if digit => 0xfba52b,
                Some(_) if digit => accent,
                None if number > 0 => 0x8391a5,
                Some(p) if angle >= p as f64 / 100. => 0x8391a5,
                Some(0..=9) => 0xff644c,
                Some(10..=24) => 0xfba52b,
                Some(_) => accent,
                None if a > 0. && b < 0. => 0x76c4ff,
                None => 0x1dd5b3,
            };
            let intensity = if hue == 0x8391a5 { 0.58 } else { 1. };
            let opacity = if digit || dot || (number == 0 && d < 3.0 && value.is_none()) {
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
#[test]
fn tray_icons_render_upright() {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let bmp = CreateBitmap(32, 32, 1, 32, null());
        let old = SelectObject(dc, bmp);
        for number in [1, 2] {
            let h = icon(Some(75), number, true);
            assert!(!h.is_null());
            assert_ne!(DrawIconEx(dc, 0, 0, h, 32, 32, 0, null_mut(), DI_NORMAL), 0);
            let dot = GetPixel(dc, 26, 26);
            DestroyIcon(h);
            assert_eq!(dot, rgb(0x2699ff));
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
}
pub unsafe fn draw(h: HWND, s: &State) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, rc.right, rc.bottom);
    let last = SelectObject(dc, bmp);
    let px = |v: i32| (v * s.dpi + 48) / 96;
    let night = dark();
    let (bg, fg, dim, line, blue) = if night {
        (0x22242b, 0xf6f7fc, 0xadb6c6, 0x373b45, 0x79baff)
    } else {
        (0xfafbfe, 0x1a2231, 0x637085, 0xe1e6ee, 0x076ad7)
    };
    let fill = |r: RECT, c| {
        let b = CreateSolidBrush(rgb(c));
        FillRect(dc, &r, b);
        DeleteObject(b);
    };
    fill(rc, bg);
    SetBkMode(dc, TRANSPARENT as i32);
    let text = |x, y, w: i32, z: i32, bold: bool, c, txt: &str| {
        let font = CreateFontW(
            -px(z),
            0,
            0,
            0,
            if bold { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let old = SelectObject(dc, font);
        SetTextColor(dc, rgb(c));
        let mut r = RECT {
            left: px(x),
            top: px(y - 12),
            right: px(x + w),
            bottom: px(y + 12),
        };
        DrawTextW(
            dc,
            wide(txt).as_ptr(),
            -1,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    };
    let divider = |y| {
        fill(
            RECT {
                left: px(18),
                top: px(y),
                right: px(377),
                bottom: px(y) + 1,
            },
            line,
        )
    };
    let pill = |hit: Hit, x: i32, y: i32, w: i32, base: u32, default: f64| {
        let opacity = if hit != Hit::None && s.down == hit {
            0.28
        } else if hit != Hit::None && s.hovered == hit {
            0.16
        } else {
            default
        };
        if opacity > 0. {
            let brush = CreateSolidBrush(rgb(mix(bg, base, opacity)));
            let half = if matches!(hit, Hit::Alias(_)) { 26 } else { 14 };
            let region =
                CreateRoundRectRgn(px(x), px(y - half), px(x + w), px(y + half), px(18), px(18));
            FillRgn(dc, region, brush);
            DeleteObject(region);
            DeleteObject(brush);
        }
    };
    text(18, 20, 155, 18, true, fg, "QuotaLeaf");
    text(
        18,
        43,
        168,
        11,
        false,
        dim,
        if s.prefs.private {
            "隐私模式"
        } else {
            &s.model
        },
    );
    let common = s.rows.iter().all(|r| r.3 == ["5h", "7d"]);
    if common {
        text(191, 32, 95, 12, false, dim, "5 小时");
        text(287, 32, 45, 12, false, dim, "7 天");
    } else {
        text(191, 32, 110, 12, false, dim, "剩余 / 重置");
    }
    pill(
        Hit::Pin,
        328,
        32,
        57,
        blue,
        if s.pinned { 0.09 } else { 0. },
    );
    text(
        if s.pinned { 338 } else { 344 },
        32,
        54,
        12,
        true,
        blue,
        if s.pinned { "已固定" } else { "固定" },
    );
    let t = data::now();
    for (i, r) in s.rows.iter().skip(s.offset).take(s.visible()).enumerate() {
        let y = 62 + i as i32 * 65;
        divider(y);
        let index = i + s.offset;
        if r.0 == "QuotaLeaf" {
            text(18, y + 32, 228, 14, true, fg, &r.1);
            pill(Hit::Menu, 264, y + 32, 111, blue, 0.09);
            text(283, y + 32, 96, 13, true, blue, "＋ 添加账号");
            continue;
        }
        let hit = Hit::Alias(index);
        let badge = s.icons.iter().flatten().find(|r| r.row == Some(index));
        if let Some(icon) = badge {
            if s.focus_icon == icon.number && !s.prefs.private {
                let color = if icon.number == 1 { 0x10b58c } else { 0x9271f4 };
                let brush = CreateSolidBrush(rgb(color));
                let region =
                    CreateRoundRectRgn(px(6), px(y + 13), px(10), px(y + 52), px(4), px(4));
                FillRgn(dc, region, brush);
                DeleteObject(region);
                DeleteObject(brush);
            }
        }
        let editable = !s.prefs.private && !r.4.is_empty();
        let codex = r.0 == "Codex";
        let alias = s.aliases[&r.4].as_str().filter(|n| !n.is_empty());
        if editable && s.hovered == hit {
            pill(hit, 9, y + 32, if codex { 112 } else { 169 }, blue, 0.)
        }
        let label = if s.prefs.private {
            format!("账号 {:02}", index + 1)
        } else if let Some(a) = alias {
            if r.0 == "Antigravity" || (r.0 == "Claude Code" && r.2.iter().all(Option::is_none)) {
                format!("{a} · {}", r.1.split_once(" · ").map(|t| t.1).unwrap_or(""))
            } else {
                a.to_owned()
            }
        } else {
            r.1.clone()
        };
        text(18, y + 21, if codex { 99 } else { 158 }, 15, true, fg, &r.0);
        if let Some(icon) = badge.filter(|_| !s.prefs.private) {
            text(
                70,
                y + 21,
                22,
                14,
                true,
                if icon.number == 1 {
                    if night {
                        0x54dfbc
                    } else {
                        0x008968
                    }
                } else {
                    if night {
                        0xb4a1ff
                    } else {
                        0x7255cf
                    }
                },
                if icon.number == 1 { "①" } else { "②" },
            );
        }
        text(
            18,
            y + 44,
            if codex { 104 } else { 166 },
            12,
            false,
            if editable && s.hovered == hit {
                blue
            } else {
                dim
            },
            &label,
        );
        if editable {
            text(
                if badge.is_some() {
                    94
                } else if codex {
                    75
                } else {
                    122
                },
                y + 21,
                26,
                13,
                false,
                if s.hovered == hit { blue } else { dim },
                "✎",
            );
        }
        if codex {
            let current = r.4 == s.active;
            let unknown = s.active.is_empty() || (r.6 == 0 && !current);
            let c = if current {
                if night {
                    0x4ae8bc
                } else {
                    0x008566
                }
            } else if unknown {
                dim
            } else {
                blue
            };
            pill(
                if current || unknown {
                    Hit::None
                } else {
                    Hit::Switch(index)
                },
                125,
                y + 32,
                51,
                c,
                0.09,
            );
            text(
                138,
                y + 32,
                42,
                12,
                true,
                c,
                if current {
                    "当前"
                } else if unknown {
                    "未知"
                } else {
                    "切换"
                },
            );
        }
        if s.hovered == Hit::One(index) {
            pill(Hit::One(index), 184, y + 32, 202, blue, 0.08)
        }
        let tone = match r.0.as_str() {
            "Antigravity" => blue,
            "Claude Code" => {
                if night {
                    0xffaf89
                } else {
                    0xc95b36
                }
            }
            "Codex" if (i + s.offset) % 2 == 0 => {
                if night {
                    0x54dfbc
                } else {
                    0x008968
                }
            }
            _ => {
                if night {
                    0xb4a1ff
                } else {
                    0x7255cf
                }
            }
        };
        for j in 0..2 {
            let x = 191 + j as i32 * 96;
            let (mut val, mut tm, mut frac) = ("—".into(), "—".into(), 0.);
            if let Some(data::Meter(p, reset)) = r.2[j].as_ref() {
                let dt = *reset - t;
                if *reset == 0 || dt > 0 || r.7[j] > 0 {
                    val = format!("{:.0}%", p);
                    frac = *p / 100.;
                }
                if *reset > 0 {
                    tm = if dt <= 0 {
                        "待刷新".into()
                    } else if dt >= 86400 {
                        format!("{}d {}h", dt / 86400, dt % 86400 / 3600)
                    } else if dt >= 3600 {
                        format!("{}h {}m", dt / 3600, dt % 3600 / 60)
                    } else {
                        format!("{}m", (dt + 59) / 60)
                    };
                }
            }
            if s.monitor.pending(&r.4) && j == 0 {
                tm = if r.7[j] > 0 {
                    "缓存 · 刷新中"
                } else {
                    "刷新中…"
                }
                .into()
            } else if r.7[j] > 0 {
                tm = format!("缓存 {}", monitor::age(r.7[j]))
            }
            let col = if r.7[j] > 0 {
                dim
            } else if frac < 0.10 {
                if night {
                    0xff967a
                } else {
                    0xd74d34
                }
            } else {
                tone
            };
            ring(dc, px(x + 10), px(y + 23), px(10), frac, col, line, bg);
            text(
                x + 26,
                y + 22,
                61,
                16,
                true,
                if r.7[j] > 0 { dim } else { fg },
                &val,
            );
            let lower = if common {
                tm
            } else {
                format!("{} · {}", r.3[j], tm)
            };
            text(x, y + 44, 98, 12, false, dim, &lower);
        }
    }
    let footer = s.height() - 42;
    divider(footer);
    let info = if let Some(m) = s.job {
        m.into()
    } else if let Hit::One(i) = s.hovered {
        if let Some(r) = s.rows.get(i) {
            if let Some(h) = s.monitor.health.get(&r.4) {
                format!("{} · {} · 点击刷新此账号", h.status, monitor::age(h.last))
            } else {
                "点击刷新此账号".into()
            }
        } else {
            String::new()
        }
    } else if !s.notice.is_empty() {
        s.notice.clone()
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
        18,
        footer + 21,
        248,
        12,
        false,
        if s.job.is_some() || !s.notice.is_empty() {
            blue
        } else {
            dim
        },
        &info,
    );
    pill(
        Hit::Refresh,
        271,
        footer + 21,
        55,
        blue,
        if s.busy { 0.09 } else { 0. },
    );
    pill(Hit::Menu, 330, footer + 21, 54, blue, 0.);
    text(
        if s.busy { 278 } else { 285 },
        footer + 21,
        48,
        13,
        false,
        blue,
        if s.busy { "刷新中" } else { "刷新" },
    );
    text(344, footer + 21, 44, 13, false, blue, "设置");
    BitBlt(target, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, last);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

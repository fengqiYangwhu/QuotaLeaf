use super::*;
use data::{Meter, Row};
use serde_json::{json, Value};
use std::path::PathBuf;
use windows_sys::Win32::System::Registry::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub interval: u32,
    pub adaptive: bool,
    pub private: bool,
    pub cache: bool,
    pub theme: &'static str,
    pub updates: bool,
    pub rates: Value,
    pub low: bool,
    pub recovered: bool,
    pub ring: usize,
    pub widget: bool,
    pub focus_layout: bool,
    pub mini: bool,
    pub click_only: bool,
    pub dwell: u32,
    pub time_style: &'static str,
    pub economy: bool,
    pub avoid_icons: bool,
    pub pools: Value,
    pub style: usize,
    pub selection: Vec<String>,
    pub shift: i32,
    pub order: Vec<String>,
    pub removed: Vec<String>,
}
impl Prefs {
    pub fn parse(v: &Value) -> Self {
        let strings = |name: &str| {
            v[name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        Self {
            focus_layout: v["layout"] == "focus",
            mini: v["mini"] == true,
            click_only: v["clickOnly"] == true,
            dwell: match v["dwell"].as_u64() {
                Some(n @ (200 | 400 | 600 | 800)) => n as u32,
                _ => 400,
            },
            time_style: match v["timeStyle"].as_str() {
                Some("clock") => "clock",
                _ => "countdown",
            },
            economy: v["economy"] == true,
            avoid_icons: v["avoidIcons"] != false,
            pools: if v["pools"].is_object() {
                v["pools"].clone()
            } else {
                json!({})
            },
            widget: v["widget"].as_bool().unwrap_or(v["dual"] == true),
            style: v["style"].as_u64().filter(|x| *x < 6).unwrap_or(1) as usize,
            selection: strings("selection"),
            shift: v["shift"].as_i64().unwrap_or(0).clamp(0, 8000) as i32,
            adaptive: v["adaptive"] != false,
            private: v["private"] == true,
            cache: v["cache"] != false,
            theme: match v["theme"].as_str() {
                Some("深色") => "深色",
                Some("浅色") => "浅色",
                _ => "系统",
            },
            updates: v["updates"] == true,
            rates: if v["rates"].is_object() {
                v["rates"].clone()
            } else {
                json!({})
            },
            interval: match v["interval"].as_u64() {
                Some(n @ (1 | 5 | 15 | 30 | 60)) => n as u32,
                _ => 5,
            },
            low: v["low"] != false,
            recovered: v["recovered"] != false,
            ring: match v["ring"].as_u64() {
                Some(1) => 1,
                Some(2) => 2,
                _ => 0,
            },
            order: strings("order"),
            removed: strings("removed"),
        }
    }
    pub fn load() -> Self {
        Self::parse(&data::read(data::root().join("preferences.json")))
    }
    pub fn save(&self) -> local::Outcome<()> {
        let value = json!({
            "layout": if self.focus_layout { "focus" } else { "list" },
            "mini":self.mini, "clickOnly":self.click_only,
            "dwell":self.dwell, "timeStyle":self.time_style, "economy":self.economy,
            "pools":self.pools,"avoidIcons":self.avoid_icons,
            "theme":self.theme, "cache":self.cache, "widget":self.widget, "style":self.style,
            "selection":self.selection,"shift":self.shift,"adaptive":self.adaptive,
            "private":self.private,"updates":self.updates,"rates":self.rates,
            "interval":self.interval,"low":self.low,"recovered":self.recovered,
            "ring":self.ring,"order":self.order,"removed":self.removed
        });
        local::write_atomic(
            &data::root().join("preferences.json"),
            &serde_json::to_vec_pretty(&value).unwrap(),
        )
    }
    pub fn pool_index(&self, rows: &[Row], i: usize, surface: &str) -> usize {
        let r = &rows[i];
        if r.0 != "Antigravity" {
            return i;
        }
        let Some(wanted) = self.pools[&r.4][surface].as_str().filter(|s| !s.is_empty()) else {
            return i;
        };
        rows.iter()
            .position(|v| v.4 == r.4 && v.pool() == wanted)
            .unwrap_or(i)
    }
    pub fn sort(&self, rows: &mut Vec<Row>) {
        rows.retain(|r| !self.removed.contains(&r.uid()));
        rows.sort_by_key(|r| {
            self.order
                .iter()
                .position(|id| *id == r.uid())
                .unwrap_or(usize::MAX)
        });
        if rows.is_empty() {
            rows.push(data::empty_row());
        }
    }
    pub fn tray_value(&self, rows: &[Row], active: &str, now: i64) -> Option<(usize, i32)> {
        if self.private || self.ring > 1 || active.is_empty() {
            return None;
        }
        let row = rows.iter().find(|r| r.0 == "Codex" && r.4 == active)?;
        if row.7[self.ring] > 0 {
            return None;
        }
        let m = row.2[self.ring].as_ref()?;
        if m.1 > 0 && m.1 <= now {
            return None;
        }
        Some((
            self.ring,
            if m.0 < 10. {
                m.0.floor() as i32
            } else {
                m.0.round() as i32
            },
        ))
    }
}
impl Row {
    pub fn pool(&self) -> &str {
        if self.0 != "Antigravity" {
            return "";
        }
        self.1
            .split_once(" · ")
            .map(|(_, p)| p)
            .filter(|p| *p != "查询失败")
            .unwrap_or("")
    }
    pub fn uid(&self) -> String {
        if self.0 == "Codex" && self.6 > 0 {
            format!("codex-{}", self.6)
        } else {
            self.4.clone()
        }
    }
    pub fn display(&self, aliases: &Value) -> String {
        aliases[&self.4]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.1.split(" · ").next().unwrap_or(&self.1).to_owned())
    }
}
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn startup() -> bool {
    unsafe {
        let mut bytes = [0u16; 2048];
        let mut len = std::mem::size_of_val(&bytes) as u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide("QuotaLeaf").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            bytes.as_mut_ptr().cast(),
            &mut len,
        ) == 0
    }
}
pub fn set_startup(enabled: bool) -> local::Outcome<()> {
    let exe = std::env::current_exe().map_err(|_| "无法获取程序路径")?;
    let data = wide(&format!("\"{}\"", exe.display()));
    unsafe {
        let mut key = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        ) != 0
        {
            return Err("无法访问启动设置");
        }
        let code = if enabled {
            RegSetValueExW(
                key,
                wide("QuotaLeaf").as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, wide("QuotaLeaf").as_ptr())
        };
        RegCloseKey(key);
        if code == 0 || (!enabled && code == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err("无法更新启动设置")
        }
    }
}
fn path() -> PathBuf {
    data::root().join("alerts.json")
}
pub struct Alerts {
    seen: Value,
}
impl Alerts {
    pub fn empty() -> Self {
        Self { seen: json!({}) }
    }
    pub fn load() -> Self {
        let mut seen = data::read(path());
        if !seen.is_object() {
            seen = json!({})
        }
        Self { seen }
    }
    fn advance(&mut self, key: &str, m: &Meter, now: i64) -> Option<bool> {
        let Meter(left, end) = *m;
        if (end > 0 && end <= now) || !(0.0..=100.).contains(&left) {
            return None;
        }
        let prev = &self.seen[key];
        let old_end = prev["end"].as_i64().unwrap_or(0);
        let past = prev["left"].as_f64();
        let low = left < 10.;
        let cycle = old_end > 0 && now >= old_end && end > old_end;
        let reset = cycle && past.is_some_and(|n| n < 100.)
            || (old_end == 0 && past.is_some_and(|n| n < 10.) && !low);
        let warned = prev["warned"] == true && !cycle && !(old_end == 0 && !low);
        self.seen[key] = json!({"end":end,"left":left,"warned":warned||low});
        if low && !warned {
            Some(false)
        } else if reset && !low {
            Some(true)
        } else {
            None
        }
    }
    pub fn observe(&mut self, rows: &[Row], cfg: &Prefs, aliases: &Value) -> Vec<String> {
        let mut messages = Vec::new();
        let before = self.seen.clone();
        for r in rows.iter().filter(|r| !r.4.is_empty()) {
            let pool = if r.0 == "Antigravity" {
                r.1.split(" · ").nth(1).unwrap_or("")
            } else {
                ""
            };
            for j in 0..2 {
                if r.7[j] > 0 {
                    continue;
                }
                let Some(m) = &r.2[j] else { continue };
                let Some(reset) =
                    self.advance(&format!("{}:{pool}:{}", r.4, r.3[j]), m, data::now())
                else {
                    continue;
                };
                if (reset && cfg.recovered) || (!reset && cfg.low) {
                    let remaining = if m.0 < 1. && m.0 > 0. {
                        "<1".into()
                    } else {
                        format!("{}", m.0.floor() as i32)
                    };
                    messages.push(format!(
                        "{} {} {} {}{} · 剩余 {}%",
                        r.0,
                        r.display(aliases),
                        pool,
                        r.3[j],
                        if reset { " 已恢复" } else { " 额度不足" },
                        remaining
                    ))
                }
            }
        }
        if before != self.seen {
            let _ = local::write_atomic(&path(), &serde_json::to_vec(&self.seen).unwrap());
        }
        messages
    }
}
fn put(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let n = dst.len() - 1;
    for (out, ch) in dst.iter_mut().take(n).zip(s.encode_utf16()) {
        *out = ch
    }
    if (0xd800..=0xdbff).contains(&dst[n - 1]) {
        dst[n - 1] = 0
    }
}
impl State {
    pub unsafe fn update_icon(&mut self, force: bool) {
        self.sync_widget(true);
        let value = if self.prefs.widget {
            None
        } else {
            self.prefs.tray_value(&self.rows, &self.active, data::now())
        };
        if !force && self.ring_value == value {
            return;
        }
        let icon = paint::icon(value.map(|(_, p)| p));
        if icon.is_null() {
            return;
        }
        let old = self.tray.hIcon;
        self.tray.hIcon = icon;
        if Shell_NotifyIconW(NIM_MODIFY, &self.tray) != 0 {
            self.ring_value = value;
            DestroyIcon(old);
        } else {
            self.tray.hIcon = old;
            DestroyIcon(icon);
        }
    }
    pub unsafe fn alerts(&mut self) {
        if self.demo {
            return;
        }
        let messages = self.alerts.observe(&self.rows, &self.prefs, &self.aliases);
        if self.prefs.private || messages.is_empty() {
            return;
        }
        let mut n = self.tray;
        n.uFlags = NIF_INFO;
        n.dwInfoFlags = NIIF_INFO;
        put(&mut n.szInfoTitle, "QuotaLeaf · 额度提醒");
        let mut body = messages
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        if messages.len() > 3 {
            body.push_str(&format!("\n另有 {} 条更新", messages.len() - 3))
        }
        put(&mut n.szInfo, &body);
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_pool_choices_survive_reordering_and_missing_model() {
        let mut rows = data::demo();
        let mut second = rows[2].clone();
        second.1 = "账号 01 · Argon".into();
        let mut p = Prefs::parse(&json!({}));
        p.pools[&second.4] = json!({"mini":"Argon","widget":"Gemini"});
        rows.push(second);
        assert_eq!(p.pool_index(&rows, 2, "mini"), 4);
        assert_eq!(p.pool_index(&rows, 2, "widget"), 2);
        rows.swap(2, 4);
        assert_eq!(p.pool_index(&rows, 2, "widget"), 4);
        rows.pop();
        assert_eq!(p.pool_index(&rows, 2, "widget"), 2);
        assert_eq!(p.pools[&rows[2].4]["widget"], "Gemini");
    }
    #[test]
    fn open_trigger_and_panel_style_are_independent() {
        let old = Prefs::parse(&json!({"layout":"focus"}));
        assert_eq!(old.time_style, "countdown");
        assert_eq!(
            Prefs::parse(&json!({"timeStyle":"auto"})).time_style,
            "countdown"
        );
        assert_eq!(
            Prefs::parse(&json!({"timeStyle":"clock"})).time_style,
            "clock"
        );
        assert!(!old.mini && !old.click_only && old.focus_layout);
        for mini in [false, true] {
            for click in [false, true] {
                let p = Prefs::parse(&json!({"mini":mini,"clickOnly":click}));
                assert_eq!((p.mini, p.click_only), (mini, click));
            }
        }
    }
    #[test]
    fn once_per_window_and_ignore_stale() {
        let mut a = Alerts { seen: json!({}) };
        assert_eq!(a.advance("a", &Meter(10., 100), 1), None);
        assert_eq!(a.advance("a", &Meter(9., 100), 2), Some(false));
        assert_eq!(a.advance("a", &Meter(4., 100), 9), None);
        assert_eq!(a.advance("b", &Meter(0., 100), 9), Some(false));
        assert_eq!(a.advance("a", &Meter(100., 100), 101), None);
        assert_eq!(a.advance("a", &Meter(96., 200), 101), Some(true));
        assert_eq!(a.advance("a", &Meter(96., 200), 102), None);
        assert_eq!(a.advance("a", &Meter(9., 200), 110), Some(false));
    }
    #[test]
    fn privacy_and_legacy_defaults() {
        let rows = data::demo();
        let old = Prefs::parse(&json!({"interval":15}));
        assert!(old.adaptive && !old.private && !old.updates);
        assert!(old.cache);
        assert_eq!(old.theme, "系统");
        let custom = Prefs::parse(&json!({"theme":"深色","cache":false}));
        assert_eq!(custom.theme, "深色");
        assert!(!custom.cache);
        let p = Prefs::parse(&json!({"private":true,"rates":{"id":5}}));
        assert_eq!(p.rates["id"], 5);
        assert!(p.tray_value(&rows, &rows[0].4, data::now()).is_none());
        let mut a = Alerts { seen: json!({}) };
        let mut row = rows[0].clone();
        row.7 = [1, 1];
        row.2[0] = Some(Meter(1., 0));
        assert!(a.observe(&[row], &old, &Value::Null).is_empty());
        assert_eq!(a.seen, json!({}));
    }
    #[test]
    fn order_preserves_login_slots() {
        let mut rows = data::demo();
        let first = rows[0].uid();
        let second = rows[1].uid();
        let cfg = Prefs::parse(&json!({"order":[second,first],"interval":1}));
        cfg.sort(&mut rows);
        assert_eq!(rows[0].6, 2);
        assert_eq!(
            cfg.tray_value(&rows, &rows[1].4, data::now()),
            Some((0, 82))
        );
        assert_eq!(cfg.interval, 1);
        assert_eq!(Prefs::parse(&json!({"interval":0})).interval, 5)
    }
}

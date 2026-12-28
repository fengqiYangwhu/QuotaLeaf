use crate::{
    data::{self, Meter, Row, Source},
    local,
    prefs::Prefs,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
#[derive(Default, Clone)]
pub struct Health {
    pub last: i64,
    pub next: i64,
    pub failures: u32,
    pub status: &'static str,
    pub expires: i64,
}
impl Health {
    pub fn delay(&self, p: &Prefs, id: &str, rows: &[Row], now: i64) -> i64 {
        let override_min = p.rates[id]
            .as_i64()
            .filter(|v| matches!(v, 1 | 5 | 15 | 30 | 60));
        let base = override_min.unwrap_or(p.interval as i64) * 60;
        if !p.adaptive || override_min.is_some() {
            return base;
        }
        if self.failures > 0 {
            return if matches!(self.status, "授权过期" | "访问受限" | "请求频繁") {
                base.max(900)
            } else {
                (60i64 << self.failures.min(6)).min(3600).max(base)
            };
        }
        let mut wait = base;
        if self.expires > now {
            wait = wait.min(self.expires - now + 10)
        }
        for m in rows.iter().flat_map(|r| {
            r.2.iter()
                .zip(r.7)
                .filter_map(|(m, t)| if t == 0 { m.as_ref() } else { None })
        }) {
            if m.0 > 0. && m.0 < 15. {
                wait = wait.min(60)
            }
            if m.1 > now {
                wait = wait.min(m.1 - now + 10)
            }
        }
        wait.max(15)
    }
}
fn expiry(id: &str, slot: usize) -> i64 {
    if id.starts_with("Claude Code:local-") {
        return data::read(crate::connect::claude_dir(slot).join(".credentials.json"))
            ["claudeAiOauth"]["expiresAt"]
            .as_i64()
            .filter(|v| *v > 0)
            .unwrap_or_default()
            / 1000;
    }
    if id == "Gemini CLI:local-0" {
        return data::read(crate::connect::gemini_home().join("oauth_creds.json"))["expiry_date"]
            .as_i64()
            .filter(|v| *v > 0)
            .unwrap_or_default()
            / 1000;
    }
    if !id.starts_with("Codex:") {
        return 0;
    }
    let file = if slot == 0 {
        local::live_home().join("auth.json")
    } else {
        local::slot(slot)
    };
    let v = data::read(file);
    if local::key(&v) != id {
        return 0;
    }
    v["tokens"]["access_token"]
        .as_str()
        .and_then(token_expiry)
        .unwrap_or(0)
}
// The unsigned exp field is a display hint only. Authorization is checked by the CLI.
fn token_expiry(t: &str) -> Option<i64> {
    use windows_sys::Win32::Security::Cryptography::*;
    let raw = t.split('.').nth(1)?;
    if raw.len() > 32768
        || !raw
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return None;
    }
    let mut b = raw.replace('-', "+").replace('_', "/");
    while b.len() % 4 != 0 {
        b.push('=')
    }
    let mut out = vec![0; b.len()];
    let mut size = out.len() as u32;
    if unsafe {
        CryptStringToBinaryW(
            crate::wide(&b).as_ptr(),
            b.len() as u32,
            CRYPT_STRING_BASE64,
            out.as_mut_ptr(),
            &mut size,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return None;
    }
    serde_json::from_slice::<Value>(&out[..size as usize]).ok()?["exp"]
        .as_i64()
        .filter(|v| *v > 0 && *v < 253402300800)
}
pub fn age(t: i64) -> String {
    if t == 0 {
        return "暂无记录".into();
    }
    match (data::now() - t).max(0) / 60 {
        0 => "刚刚".into(),
        n @ 1..60 => format!("{n} 分前"),
        n @ 60..1440 => format!("{} 小时前", n / 60),
        n => format!("{} 天前", n / 1440),
    }
}
fn encode(r: &Row, now: i64) -> Value {
    let values = [0, 1].map(|j| {
        r.2[j]
            .as_ref()
            .map(|m| json!([m.0, m.1, if r.7[j] > 0 { r.7[j] } else { now }]))
    });
    json!({"name":r.0,"label":r.1,"meters":values,"slot":r.6,"renew":r.5})
}
fn decode(id: &str, v: &Value) -> Option<Row> {
    let name = v["name"].as_str()?;
    if !crate::connect::PROVIDERS.contains(&name) {
        return None;
    }
    let mut r = data::extra(name, v["label"].as_str()?, &Value::Null);
    r.4 = id.into();
    r.6 = v["slot"].as_u64()? as usize;
    r.5 = v["renew"] == true;
    for j in 0..2 {
        let a = &v["meters"][j];
        if let (Some(n), Some(end), Some(when)) = (a[0].as_f64(), a[1].as_i64(), a[2].as_i64()) {
            if (0.0..=100.).contains(&n)
                && when > 0
                && when <= data::now() + 60
                && end >= 0
                && end < 253402300800
            {
                r.2[j] = Some(Meter(n, end));
                r.7[j] = when
            }
        }
    }
    r.2.iter().any(Option::is_some).then_some(r)
}
fn cache_path() -> std::path::PathBuf {
    data::root().join("usage.dpapi")
}
#[derive(Default)]
pub struct Monitor {
    pub health: HashMap<String, Health>,
    pub active: HashSet<String>,
    pub queue: VecDeque<Source>,
    pub order: Vec<String>,
    cache: HashMap<String, Vec<Value>>,
    pub scan: i64,
    pub failed_save: bool,
}
impl Monitor {
    pub fn load() -> Self {
        let cache = std::fs::read(cache_path())
            .ok()
            .and_then(|b| local::protect(&b, false).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            cache,
            ..Self::default()
        }
    }
    pub fn save(&mut self) {
        self.failed_save = local::protect(&serde_json::to_vec(&self.cache).unwrap(), true)
            .and_then(|b| local::write_atomic(&cache_path(), &b))
            .is_err()
    }
    pub fn cached(&self, id: &str) -> Vec<Row> {
        self.cache
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(|v| decode(id, v))
            .collect()
    }
    pub fn pending(&self, id: &str) -> bool {
        self.active.contains(id) || self.queue.iter().any(|q| q.id == id)
    }
    pub fn schedule(
        &mut self,
        rows: &mut Vec<Row>,
        p: &Prefs,
        only: Option<&str>,
        auto: bool,
    ) -> bool {
        let now = data::now();
        let Some(jobs) = data::sources(p, true) else {
            return false;
        };
        if only.is_none() {
            self.scan = now;
            self.order = jobs.iter().map(|q| q.id.clone()).collect();
            self.cache.retain(|k, _| self.order.contains(k));
            self.health.retain(|k, _| self.order.contains(k));
            rows.retain(|r| self.order.contains(&r.4));
            self.queue.retain(|q| self.order.contains(&q.id));
        }
        for q in jobs {
            if only.is_some_and(|id| id != q.id) || self.pending(&q.id) {
                continue;
            }
            if auto && self.health.get(&q.id).is_some_and(|h| h.next > now) {
                continue;
            }
            if !rows.iter().any(|r| r.4 == q.id) {
                let old = self.cached(&q.id);
                if old.first().is_some_and(|r| r.uid() == q.uid) {
                    rows.extend(old)
                }
            }
            if only.is_some() {
                self.queue.push_front(q)
            } else {
                self.queue.push_back(q)
            }
        }
        if rows.is_empty() {
            let mut empty = data::empty_row();
            if !self.queue.is_empty() || !self.active.is_empty() {
                empty.1 = "检测本机登录中…".into()
            }
            rows.push(empty)
        }
        true
    }
    pub fn merge(
        &mut self,
        id: String,
        mut rows: Vec<Row>,
        p: &Prefs,
        now: i64,
        expires: i64,
    ) -> Vec<Row> {
        let old = self.cached(&id);
        let live = rows.iter().any(|r| r.2.iter().any(Option::is_some));
        let status = rows
            .first()
            .map(|r| r.1.rsplit(" · ").next().unwrap_or(""))
            .unwrap_or("");
        let status = match status {
            "访问受限" => "访问受限",
            "授权过期" => "授权过期",
            "请求频繁" => "请求频繁",
            "网络不可用" => "网络不可用",
            _ if live => "正常",
            _ if expires > 0 && expires <= now => "授权过期",
            _ if rows.is_empty() => "登录未确认",
            _ => "未获取额度",
        };
        if rows.is_empty() && old.is_empty() {
            self.health.insert(
                id,
                Health {
                    next: now + p.interval as i64 * 60,
                    ..Health::default()
                },
            );
            return rows;
        }
        if !live && !old.is_empty() {
            let source = rows.first().map(|r| (r.5, r.6));
            rows = old;
            if let Some((b, slot)) = source {
                for r in &mut rows {
                    r.5 = b;
                    r.6 = slot;
                }
            }
        } else if live {
            for r in &mut rows {
                if let Some(prev) = old
                    .iter()
                    .find(|x| x.0 == r.0 && (r.0 != "Antigravity" || x.1 == r.1))
                {
                    for j in 0..2 {
                        if r.2[j].is_none() {
                            r.2[j] = prev.2[j].clone();
                            r.7[j] = prev.7[j]
                        }
                    }
                }
            }
            self.cache
                .insert(id.clone(), rows.iter().map(|r| encode(r, now)).collect());
        }
        let h = self.health.entry(id.clone()).or_default();
        h.status = status;
        h.expires = expires;
        if live {
            h.last = now;
            h.failures = 0
        } else {
            h.last = rows.iter().flat_map(|r| r.7).max().unwrap_or(0);
            h.failures = h.failures.saturating_add(1)
        }
        h.next = now + h.delay(p, &id, &rows, now);
        rows
    }
}
use crate::{PostMessageW, State, DONE, HWND, RESULT};
impl State {
    pub unsafe fn schedule(&mut self, h: HWND, only: Option<&str>, auto: bool) {
        if self.demo {
            return;
        }
        if self.job.is_some() {
            self.queued = true;
            return;
        }
        if !self
            .monitor
            .schedule(&mut self.rows, &self.prefs, only, auto)
        {
            self.notify(h, "配置格式错误，已保留读数");
            return;
        }
        self.prefs.sort(&mut self.rows);
        self.offset = self.offset.min(self.rows.len() - self.visible());
        self.pump(h);
        self.update_icon(false);
        if !self.busy && !auto && only.is_none() {
            PostMessageW(h, DONE, 0, 0);
        }
        if self.shown {
            self.place(h)
        }
    }
    pub unsafe fn pump(&mut self, h: HWND) {
        let handle = h as usize;
        while self.monitor.active.len() < 4 {
            let Some(q) = self.monitor.queue.pop_front() else {
                break;
            };
            self.monitor.active.insert(q.id.clone());
            std::thread::spawn(move || {
                let rows = (q.run)();
                let exp = rows.first().map_or(0, |r| expiry(&q.id, r.6));
                RESULT.lock().unwrap().push_back((q.id, rows, exp));
                PostMessageW(handle as HWND, DONE, 0, 0);
            });
        }
        self.busy = !self.monitor.active.is_empty();
    }
    pub unsafe fn accept(&mut self, h: HWND) {
        let results = std::mem::take(&mut *RESULT.lock().unwrap());
        for (id, rows, expires) in results {
            self.monitor.active.remove(&id);
            if !self.monitor.order.contains(&id)
                || rows.iter().any(|r| self.prefs.removed.contains(&r.uid()))
            {
                continue;
            }
            let mut batch = self
                .monitor
                .merge(id.clone(), rows, &self.prefs, data::now(), expires);
            self.rows.retain(|r| r.4 != id && !r.4.is_empty());
            self.rows.append(&mut batch);
        }
        self.pump(h);
        if !self.busy {
            self.monitor.save();
        }
        self.rows
            .sort_by_key(|r| self.monitor.order.iter().position(|id| id == &r.4));
        self.prefs.sort(&mut self.rows);
        self.offset = self.offset.min(self.rows.len() - self.visible());
        self.down = crate::Hit::None;
        self.hovered = crate::Hit::None;
        self.update_icon(false);
        if self.shown {
            self.place(h)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn prefs() -> Prefs {
        Prefs::parse(&json!({}))
    }
    #[test]
    fn offline_restart_and_recovery() {
        let mut m = Monitor::default();
        let r = data::demo().remove(0);
        let id = r.4.clone();
        let p = prefs();
        m.merge(id.clone(), vec![r.clone()], &p, 100, 0);
        let mut m = Monitor {
            cache: m.cache,
            ..Monitor::default()
        };
        let saved = m.merge(id.clone(), vec![], &p, 200, 0);
        assert_eq!(saved[0].7, [100, 100]);
        assert_eq!(saved[0].2[0].as_ref().unwrap().0, 82.);
        assert_eq!(p.tray_value(&saved, &id, 200), None);
        let mut partial = r.clone();
        partial.2[0] = None;
        assert_eq!(
            m.merge(id.clone(), vec![partial], &p, 300, 0)[0].7,
            [100, 0]
        );
        assert_eq!(m.merge(id.clone(), vec![r], &p, 400, 0)[0].7, [0, 0]);
        assert_eq!(m.health[&id].failures, 0);
        assert!(m.cached("another").is_empty());
    }
    #[test]
    fn independent_rates_and_backoff() {
        let mut p = prefs();
        let mut h = Health::default();
        assert_eq!(h.delay(&p, "a", &[], 0), 300);
        p.rates["a"] = json!(15);
        assert_eq!(h.delay(&p, "a", &[], 0), 900);
        let mut r = data::demo().remove(0);
        r.2[0] = Some(Meter(75., 125));
        assert_eq!(h.delay(&p, "b", &[r], 100), 35);
        h.failures = 9;
        assert_eq!(h.delay(&p, "b", &[], 0), 3600);
        assert_eq!(h.delay(&p, "a", &[], 0), 900);
    }
    #[test]
    fn expiry_hint() {
        assert_eq!(token_expiry("h.eyJleHAiOjEyM30.s"), Some(123));
        assert_eq!(token_expiry("opaque"), None);
    }
}

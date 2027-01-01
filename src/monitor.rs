use crate::{
    data::{self, Meter, Row, Source},
    local,
    prefs::Prefs,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub struct Reading {
    id: String,
    rows: Vec<Row>,
    expires: i64,
    retry_online: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Auto,
    Manual,
    CacheOnly,
}
impl Request {
    fn new(auto: bool, offline: bool) -> Self {
        match (auto, offline) {
            (false, _) => Self::Manual,
            (true, true) => Self::CacheOnly,
            (true, false) => Self::Auto,
        }
    }
}
#[derive(Default, Clone)]
pub struct Health {
    pub last: i64,
    pub next: i64,
    pub failures: u32,
    pub status: &'static str,
    pub expires: i64,
    reset: i64,
    retries: u8,
}
impl Health {
    pub fn protected(&self) -> bool {
        matches!(self.status, "授权过期" | "访问受限" | "请求频繁")
    }
    // Bound retries to the exact expired timestamp. Cached readings cannot
    // schedule quota resets and a server that keeps returning stale data
    // cannot create a permanent high-frequency loop.
    fn observe_reset(&mut self, rows: &[Row], now: i64) {
        let stale = live_meters(rows)
            .filter(|m| m.1 > 0 && m.1 <= now && now - m.1 <= 300)
            .map(|m| m.1)
            .max()
            .unwrap_or(0);
        if stale != self.reset {
            self.retries = 0;
            self.reset = stale;
        }
        if stale != 0 {
            self.retries = self.retries.saturating_add(1);
        }
    }
    pub fn delay(&self, p: &Prefs, id: &str, rows: &[Row], now: i64) -> i64 {
        let override_min = p.rates[id]
            .as_i64()
            .filter(|v| matches!(v, 1 | 5 | 15 | 30 | 60));
        let base = override_min.unwrap_or(p.interval as i64) * 60;
        if self.protected() {
            return base.max(900);
        }
        if !p.adaptive || override_min.is_some() {
            return base;
        }
        if self.failures > 0 {
            return (60i64 << self.failures.min(6)).min(3600).max(base);
        }
        let mut wait = base;
        if self.expires > now {
            wait = wait.min(self.expires - now + 10)
        }
        for m in live_meters(rows) {
            if m.0 > 0. && m.0 < 15. {
                wait = wait.min(60)
            }
            if m.1 > now {
                wait = wait.min((m.1 - now).saturating_add(2))
            }
        }
        if self.reset > 0 && self.reset <= now && now - self.reset <= 300 {
            wait = wait.min(match self.retries {
                1 => 15,
                2 => 45,
                _ => wait,
            });
        }
        wait.max(1)
    }
}
fn live_meters(rows: &[Row]) -> impl Iterator<Item = &Meter> {
    rows.iter().flat_map(|r| {
        r.2.iter()
            .zip(r.7)
            .filter_map(|(m, t)| if t == 0 { m.as_ref() } else { None })
    })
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
    pub fn deadline(&self, p: &Prefs) -> i64 {
        let discovery = self.scan + p.interval as i64 * 60;
        self.health
            .iter()
            .filter(|(id, _)| !self.pending(id))
            .map(|(_, v)| v.next)
            .min()
            .map_or(discovery, |next| next.min(discovery))
    }
    pub fn reconnect(&mut self, now: i64) {
        for v in self.health.values_mut() {
            if !v.protected() {
                v.next = now;
            }
        }
    }
    pub fn login_changed(&mut self, id: &str, now: i64) {
        if let Some(h) = self.health.get_mut(id).filter(|v| !v.protected()) {
            h.next = now;
        }
    }
    // A successful switch already queried the target. Reuse only readings
    // for the same monitored login and slot, never an old position in the list.
    fn verified_reading(
        &mut self,
        rows: &mut [Row],
        row: Row,
        p: &Prefs,
        now: i64,
        expires: i64,
    ) -> bool {
        if self.pending(&row.4)
            || p.removed.contains(&row.uid())
            || live_meters(std::slice::from_ref(&row)).next().is_none()
        {
            return false;
        }
        let Some(current) = rows
            .iter_mut()
            .find(|r| r.4 == row.4 && r.6 == row.6 && r.0 == "Codex")
        else {
            return false;
        };
        *current = self
            .merge(row.4.clone(), vec![row], p, now, expires)
            .remove(0);
        true
    }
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
    pub fn clear_cached(&mut self, rows: &mut [Row]) {
        self.cache.clear();
        self.failed_save = false;
        for row in rows {
            for j in 0..2 {
                if row.7[j] > 0 {
                    row.2[j] = None;
                    row.7[j] = 0;
                }
            }
        }
    }
    pub fn pending(&self, id: &str) -> bool {
        self.active.contains(id) || self.queue.iter().any(|q| q.id == id)
    }
    // If the user clicked a stale row, reconcile this same discovery result.
    // Do not force unrelated accounts past their individual refresh intervals.
    fn plan(
        &mut self,
        rows: &mut Vec<Row>,
        p: &Prefs,
        jobs: Vec<Source>,
        only: Option<&str>,
        request: Request,
        now: i64,
    ) -> bool {
        let missing = only.is_some_and(|id| !jobs.iter().any(|q| q.id == id));
        if only.is_none() || missing {
            self.scan = now;
            self.order = jobs.iter().map(|q| q.id.clone()).collect();
            self.cache.retain(|k, _| self.order.contains(k));
            self.health.retain(|k, _| self.order.contains(k));
            rows.retain(|r| self.order.contains(&r.4));
            self.queue.retain(|q| self.order.contains(&q.id));
        }
        for q in jobs {
            if (!missing && only.is_some_and(|id| id != q.id)) || self.pending(&q.id) {
                continue;
            }
            // A native-only Codex login may have acquired its own slot when
            // switching away. Its old row cannot be used for switching back.
            if rows
                .iter()
                .any(|r| r.0 == "Codex" && r.4 == q.id && r.uid() != q.uid)
            {
                self.login_changed(&q.id, now);
            }
            if (request != Request::Manual || missing)
                && self.health.get(&q.id).is_some_and(|h| h.next > now)
            {
                continue;
            }
            if p.cache && !rows.iter().any(|r| r.4 == q.id) {
                let old = self.cached(&q.id);
                if old.first().is_some_and(|r| r.uid() == q.uid) {
                    rows.extend(old)
                }
            }
            if request == Request::CacheOnly {
                continue;
            }
            if only.is_some() && !missing {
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
        missing
    }
    pub fn merge(
        &mut self,
        id: String,
        mut rows: Vec<Row>,
        p: &Prefs,
        now: i64,
        expires: i64,
    ) -> Vec<Row> {
        let old = if p.cache { self.cached(&id) } else { vec![] };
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
        } else if live && p.cache {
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
            h.observe_reset(&rows, now);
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
    pub unsafe fn apply_switch(&mut self, h: HWND, row: Row) {
        let now = data::now();
        let slot = row.6;
        if row.4 == self.active
            && local::info(slot).0 == self.active
            && self.monitor.verified_reading(
                &mut self.rows,
                row,
                &self.prefs,
                now,
                expiry(&self.active, slot),
            )
        {
            self.checked = now;
            if self.prefs.cache {
                self.monitor.save();
            }
            self.update_icon(false);
            if !self.events.paused() {
                self.alerts();
            }
            if self.shown {
                self.place(h);
            }
        } else {
            self.monitor.login_changed(&self.active, now);
        }
    }
    pub unsafe fn schedule(&mut self, h: HWND, only: Option<&str>, auto: bool) {
        if self.demo {
            return;
        }
        if self.events.sleeping() {
            return;
        }
        if self.job.is_some() {
            self.queued = true;
            return;
        }
        let Some(jobs) = data::sources(&self.prefs, true) else {
            self.events.retry = data::now() + 60;
            self.arm_schedule(h);
            // No worker can finish the post-login scan on malformed config.
            if self.login_complete && !self.busy {
                self.login_complete = false;
                self.pending_login = None;
            }
            self.notify_error(h, "配置格式错误，已保留读数");
            return;
        };
        self.events.retry = 0;
        let hover = crate::mini::hover_anchor(self);
        let request = Request::new(auto, self.events.offline);
        let missing = self.monitor.plan(
            &mut self.rows,
            &self.prefs,
            jobs,
            only,
            request,
            data::now(),
        );
        if missing {
            self.notify_error(h, "此账号登录已变更，已重新检测本机账号");
        }
        self.prefs.sort(&mut self.rows);
        crate::mini::check_hover(self, hover);
        self.offset = self.offset.min(self.rows.len() - self.visible());
        self.pump(h);
        self.update_icon(false);
        self.arm_schedule(h);
        if self.events.offline && !self.busy {
            self.notify_error(h, "网络离线 · 可点刷新重试");
        } else if self.events.offline && !auto {
            self.notify(h, "正在重试连接…");
        }
        // A missing single source can leave no worker to post completion.
        if !self.busy && !auto {
            PostMessageW(h, DONE, 0, 0);
        }
        if self.shown {
            self.place(h)
        }
    }
    pub unsafe fn pump(&mut self, h: HWND) {
        let handle = h as usize;
        // Offline automatic scans never enqueue work. Explicit retries,
        // including those beyond the first four workers, must still run.
        if self.events.sleeping() {
            self.monitor.queue.clear();
        }
        while self.monitor.active.len() < 4 {
            let Some(q) = self.monitor.queue.pop_front() else {
                break;
            };
            self.monitor.active.insert(q.id.clone());
            let retry_online = self.events.offline && !q.snapshot;
            std::thread::spawn(move || {
                let rows = (q.run)();
                let exp = rows.first().map_or(0, |r| expiry(&q.id, r.6));
                RESULT.lock().unwrap().push_back(Reading {
                    id: q.id,
                    rows,
                    expires: exp,
                    retry_online,
                });
                PostMessageW(handle as HWND, DONE, 0, 0);
            });
        }
        self.busy = !self.monitor.active.is_empty();
    }
    pub unsafe fn accept(&mut self, h: HWND) {
        let hover = crate::mini::hover_anchor(self);
        let results = std::mem::take(&mut *RESULT.lock().unwrap());
        for Reading {
            id,
            rows,
            expires,
            retry_online,
        } in results
        {
            self.monitor.active.remove(&id);
            if !self.monitor.order.contains(&id)
                || rows.iter().any(|r| self.prefs.removed.contains(&r.uid()))
            {
                continue;
            }
            // Check the unmerged response before the cache can fill gaps.
            if retry_online && live_meters(&rows).next().is_some() {
                self.quota_reachable(h);
            }
            let mut batch = self
                .monitor
                .merge(id.clone(), rows, &self.prefs, data::now(), expires);
            if batch.is_empty() && self.rows.iter().any(|r| r.4 == id) {
                // The login may also change *during* a query. Re-check on the
                // next timer tick, without forcing a full refresh loop.
                self.monitor.scan = 0;
                self.notify_error(h, "无法确认原账号登录，将重新检测");
            }
            self.rows.retain(|r| r.4 != id && !r.4.is_empty());
            self.rows.append(&mut batch);
        }
        self.pump(h);
        self.arm_schedule(h);
        if self.events.offline && !self.busy {
            self.notify_error(h, "暂未连接 · 可点刷新重试");
        }
        if !self.busy && self.prefs.cache {
            self.monitor.save();
        }
        self.rows
            .sort_by_key(|r| self.monitor.order.iter().position(|id| id == &r.4));
        self.prefs.sort(&mut self.rows);
        self.offset = self.offset.min(self.rows.len() - self.visible());
        if self.mini_open {
            crate::mini::check_hover(self, hover);
        } else {
            self.down = crate::Hit::None;
            self.hovered = crate::Hit::None;
        }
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
    fn source(r: &Row) -> Source {
        Source {
            id: r.4.clone(),
            uid: r.uid(),
            snapshot: false,
            run: Box::new(|| unreachable!("planning must not query a client")),
        }
    }
    #[test]
    fn switch_keeps_validated_limits_without_refreshing_unrelated_accounts() {
        let mut rows = data::demo();
        let p = prefs();
        let mut m = Monitor::default();
        for r in &rows {
            m.health.entry(r.4.clone()).or_default().next = 999;
        }
        let id = rows[1].4.clone();
        let limits =
            json!({"primary":{"windowDurationMins":300,"usedPercent":24,"resetsAt":1800000000}});
        let row = data::codex_profile(&limits, &id, 2, true);
        assert!(m.verified_reading(&mut rows, row, &p, 100, 2000));
        let jobs = rows.iter().map(source).collect();
        m.plan(&mut rows, &p, jobs, None, Request::Auto, 100);
        assert!(m.queue.is_empty());
        assert_eq!(rows[1].2[0].as_ref().unwrap().0, 76.);
        assert_eq!(m.health[&id].last, 100);
        assert_eq!(m.health[&id].expires, 2000);
        assert_eq!(m.health[&rows[2].4].next, 999);
        m.login_changed(&id, 110);
        let jobs = rows.iter().map(source).collect();
        m.plan(&mut rows, &p, jobs, None, Request::Auto, 110);
        assert!(m.pending(&id));
        assert_eq!(m.queue.len(), 1);
    }
    #[test]
    fn switch_rejects_stale_slots_pending_queries_and_empty_readings() {
        let mut rows = data::demo();
        let p = prefs();
        let mut m = Monitor::default();
        let mut row = rows[1].clone();
        let id = row.4.clone();
        row.6 += 1;
        assert!(!m.verified_reading(&mut rows, row, &p, 100, 0));
        let mut row = rows[1].clone();
        row.2 = [None, None];
        assert!(!m.verified_reading(&mut rows, row, &p, 100, 0));
        m.active.insert(id.clone());
        let row = rows[1].clone();
        assert!(!m.verified_reading(&mut rows, row, &p, 100, 0));
        let health = m.health.entry(id.clone()).or_default();
        health.status = "请求频繁";
        health.next = 900;
        m.login_changed(&id, 100);
        assert_eq!(m.health[&id].next, 900);
    }
    #[test]
    fn single_refresh_reconciles_replaced_login_without_forcing_other_accounts() {
        let mut rows = data::demo();
        let replacement = rows.remove(1);
        rows.truncate(2);
        let stale = rows[0].4.clone();
        let other = rows[1].4.clone();
        let mut m = Monitor::default();
        m.order = vec![stale.clone(), other.clone()];
        m.queue.push_back(source(&rows[0]));
        m.health.insert(stale.clone(), Health::default());
        m.health.entry(other.clone()).or_default().next = 500;
        let jobs = vec![source(&replacement), source(&rows[1])];
        assert!(m.plan(
            &mut rows,
            &prefs(),
            jobs,
            Some(&stale),
            Request::Manual,
            100
        ));
        assert_eq!(m.scan, 100);
        assert_eq!(m.order, [replacement.4.clone(), other.clone()]);
        assert!(!m.health.contains_key(&stale));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].4, other);
        assert_eq!(m.queue.len(), 1);
        assert!(m.pending(&replacement.4));
    }
    #[test]
    fn last_login_disappearing_leaves_no_pending_work() {
        let mut rows = data::demo();
        rows.truncate(1);
        let old = rows[0].4.clone();
        let mut m = Monitor::default();
        m.order.push(old.clone());
        assert!(m.plan(
            &mut rows,
            &prefs(),
            vec![],
            Some(&old),
            Request::Manual,
            100
        ));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, data::empty_row().1);
        assert!(m.order.is_empty() && m.queue.is_empty() && m.active.is_empty());
    }
    #[test]
    fn valid_single_refresh_stays_targeted_and_does_not_reset_scan() {
        let mut rows = data::demo();
        let id = rows[1].4.clone();
        let mut m = Monitor::default();
        m.scan = 42;
        m.health.entry(id.clone()).or_default().next = 500;
        let jobs = rows.iter().map(source).collect();
        assert!(!m.plan(&mut rows, &prefs(), jobs, Some(&id), Request::Manual, 100));
        assert_eq!(m.scan, 42);
        assert_eq!(m.queue.len(), 1);
        assert!(m.pending(&id));
    }
    #[test]
    fn offline_start_restores_cache_and_allows_manual_retry() {
        let r = data::demo().remove(0);
        let p = prefs();
        let mut m = Monitor::default();
        let mut rows = vec![];
        m.cache.insert(r.4.clone(), vec![encode(&r, 100)]);
        m.plan(
            &mut rows,
            &p,
            vec![source(&r)],
            None,
            Request::new(true, true),
            150,
        );
        assert!(m.queue.is_empty());
        assert_eq!(rows[0].7, [100, 100]);
        assert!(live_meters(&rows).next().is_none());
        m.plan(
            &mut rows,
            &p,
            vec![source(&r)],
            Some(&r.4),
            Request::new(false, true),
            151,
        );
        assert!(m.pending(&r.4));
        m.queue.clear();
        m.plan(
            &mut rows,
            &p,
            vec![source(&r)],
            None,
            Request::new(false, true),
            152,
        );
        assert!(m.pending(&r.4));
        m.queue.clear();
        m.plan(
            &mut rows,
            &p,
            vec![source(&r)],
            None,
            Request::new(true, false),
            153,
        );
        assert!(m.pending(&r.4));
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
    fn disabled_cache_never_replays_readings() {
        let mut m = Monitor::default();
        let r = data::demo().remove(0);
        let id = r.4.clone();
        let mut p = prefs();
        m.merge(id.clone(), vec![r.clone()], &p, 100, 0);
        let mut partial = r.clone();
        partial.2[0] = None;
        let mut rows = m.merge(id.clone(), vec![partial], &p, 200, 0);
        assert_eq!(rows[0].7, [100, 0]);
        p.cache = false;
        m.clear_cached(&mut rows);
        assert_eq!(rows[0].7, [0, 0]);
        assert!(rows[0].2[0].is_none() && rows[0].2[1].is_some());
        m.merge(id.clone(), vec![r], &p, 300, 0);
        assert!(m.cached(&id).is_empty());
        assert!(m.merge(id, vec![], &p, 400, 0).is_empty());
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
        assert_eq!(h.delay(&p, "b", &[r], 100), 27);
        h.failures = 9;
        assert_eq!(h.delay(&p, "b", &[], 0), 3600);
        assert_eq!(h.delay(&p, "a", &[], 0), 900);
    }
    #[test]
    fn reset_retries_are_bounded_and_never_override_throttling() {
        let mut r = data::demo().remove(0);
        let mut h = Health::default();
        let mut p = prefs();
        r.2[0] = Some(Meter(0., 100));
        assert_eq!(h.delay(&p, "a", std::slice::from_ref(&r), 99), 3);
        for (now, expected) in [(102, 15), (117, 45), (162, 300)] {
            h.observe_reset(std::slice::from_ref(&r), now);
            assert_eq!(h.delay(&p, "a", std::slice::from_ref(&r), now), expected);
        }
        r.7[0] = 98;
        assert_eq!(h.delay(&p, "a", &[r], 99), 300);
        h.status = "请求频繁";
        p.rates["a"] = json!(1);
        assert_eq!(h.delay(&p, "a", &[], 100), 900);
    }
    #[test]
    fn only_due_accounts_wake_and_reconnect_respects_limits() {
        let mut m = Monitor::default();
        m.scan = 100;
        m.health.insert(
            "a".into(),
            Health {
                next: 160,
                ..Default::default()
            },
        );
        m.health.insert(
            "b".into(),
            Health {
                next: 900,
                status: "授权过期",
                ..Default::default()
            },
        );
        assert_eq!(m.deadline(&prefs()), 160);
        m.active.insert("a".into());
        assert_eq!(m.deadline(&prefs()), 400);
        m.reconnect(120);
        assert_eq!(m.health["a"].next, 120);
        assert_eq!(m.health["b"].next, 900);
    }
    #[test]
    fn expiry_hint() {
        assert_eq!(token_expiry("h.eyJleHAiOjEyM30.s"), Some(123));
        assert_eq!(token_expiry("opaque"), None);
    }
}

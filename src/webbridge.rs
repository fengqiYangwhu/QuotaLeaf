//! The app owns all identity, login and scheduling state. The local WebView gets
//! only the display projection and per-process handles back to known accounts.
use super::*;
use data::Row;
use prefs::Prefs;
use serde_json::{json, Value};
use std::{
    cell::Cell,
    collections::{hash_map::RandomState, HashSet},
    hash::BuildHasher,
    sync::LazyLock,
};

const STYLES: [&str; 6] = [
    "极简双环",
    "圆环 + 百分比",
    "圆环 + 别名",
    "双行数据",
    "紧凑胶囊",
    "纯数字",
];
const ICONS: [&str; 3] = ["5 小时", "7 天", "静态"];
const THEMES: [&str; 3] = ["系统", "浅色", "深色"];
const CHANGED: &str = "账号已变化，请刷新";
const INVALID: &str = "不支持的操作或参数";
const DEMO: &str = "演示模式不会操作本机账号或外部程序";
static IDS: LazyLock<RandomState> = LazyLock::new(RandomState::new);

pub fn row_id(r: &Row) -> String {
    // Include both the login and slot. A stale click must never act on a
    // different account occupying the same slot after a new local login.
    format!("a{:016x}", IDS.hash_one((&r.4, r.6)))
}
fn hidden_id(uid: &str) -> String {
    format!("h{:016x}", IDS.hash_one(uid))
}
pub(super) fn rows(s: &State) -> impl Iterator<Item = &Row> {
    let mut seen = HashSet::new();
    s.rows
        .iter()
        .filter(move |r| !r.4.is_empty() && r.0 != "QuotaLeaf" && seen.insert(&r.4))
}
fn lookup(s: &State, id: &Value) -> local::Outcome<usize> {
    let id = id.as_str().ok_or(INVALID)?;
    s.rows
        .iter()
        .position(|r| !r.4.is_empty() && r.0 != "QuotaLeaf" && row_id(r) == id)
        .ok_or(CHANGED)
}
fn renewal(r: &Row) -> Option<i32> {
    match r.0.as_str() {
        "Codex" if r.6 <= 20 => Some(10 + r.6 as i32),
        "Antigravity" if (1..=10).contains(&r.6) => Some(100 + r.6 as i32),
        "Claude Code" if r.6 <= 20 && r.4 == connect::source(2, r.6) => Some(400 + r.6 as i32),
        _ => None,
    }
}
pub(super) fn can_switch(r: &Row, active: &str) -> bool {
    r.0 == "Codex" && !active.is_empty() && active != r.4 && (1..=20).contains(&r.6)
}
fn method(r: &Row) -> &'static str {
    match r.0.as_str() {
        "Codex" if r.6 == 0 => "本机登录",
        "Codex" if r.5 => "可续期",
        "Codex" => "临时授权",
        "Antigravity" => "官方客户端",
        _ if r.4.contains(":local-") => "官方客户端",
        _ => "手动来源",
    }
}

fn millis(t: i64) -> i64 {
    if (1..253402300800).contains(&t) {
        t * 1000
    } else {
        0
    }
}
fn meters(r: &Row, private: bool) -> Value {
    let pool = if !private && r.0 == "Antigravity" {
        r.1.split_once(" · ")
            .map(|(_, title)| title)
            .filter(|p| *p != "查询失败")
            .unwrap_or_default()
    } else {
        ""
    };
    let labels = r.3.map(|label| match label {
        "5h" => "5 小时",
        "7d" => "7 天",
        label => label,
    });
    let left = [0, 1].map(|i| match &r.2[i] {
        Some(data::Meter(n, _)) if (0.0..=100.0).contains(n) => {
            if *n < 10. {
                n.floor() as i32
            } else {
                n.round() as i32
            }
        }
        _ => -1,
    });
    let ends = [0, 1].map(|i| r.2[i].as_ref().map_or(0, |m| millis(m.1)));
    json!({"pool":pool,"labels":labels,"left":left,"ends":ends,"cached":r.7.map(millis)})
}

fn account(s: &State, r: &Row, number: usize) -> Value {
    let p = &s.prefs;
    let mut a = meters(r, p.private);
    let extra: Vec<_> = s
        .rows
        .iter()
        .filter(|other| other.4 == r.4)
        .skip(1)
        .map(|other| meters(other, p.private))
        .collect();
    let name = if p.private {
        format!("账号 {number}")
    } else {
        r.display(&s.aliases)
    };
    let alias = if p.private {
        ""
    } else {
        s.aliases[&r.4].as_str().unwrap_or_default()
    };
    let mut health = s.monitor.health.get(&r.4).cloned().unwrap_or_default();
    if s.demo {
        health.status = "正常";
        health.last = s.checked;
        health.next = s.checked + health.delay(p, &r.4, std::slice::from_ref(r), s.checked);
        health.expires = s.checked + 72000;
    }
    let status = if s.monitor.pending(&r.4) {
        "正在查询"
    } else if health.status.is_empty() {
        "等待检测"
    } else {
        health.status
    };
    let last = health.last.max(r.7[0]).max(r.7[1]);
    let can_switch = can_switch(r, &s.active);
    let rate = p.rates[&r.4]
        .as_u64()
        .filter(|v| matches!(v, 1 | 5 | 15 | 30 | 60))
        .unwrap_or(0);
    let detail = json!({
        "miniPool":if p.private {""}else{p.pools[&r.4]["mini"].as_str().unwrap_or("")},
        "widgetPool":if p.private {""}else{p.pools[&r.4]["widget"].as_str().unwrap_or("")},
        "id":row_id(r), "name":name, "alias":alias, "service":r.0, "models":extra,
        "method":method(r), "removed":false, "interval":rate, "source":true,
        "success":millis(last), "attempt":millis(last), "failures":health.failures,
        "next":millis(health.next), "expires":millis(health.expires), "status":status,
        "canSwitch":can_switch, "canRenew":renewal(r).is_some(), "canDelete":can_switch,
    });
    if let (Value::Object(dest), Value::Object(src)) = (&mut a, detail) {
        dest.extend(src);
    }
    a
}
fn hidden(s: &State, uid: &str, number: usize) -> Value {
    let service = match uid.split(':').next().unwrap_or("") {
        "agy" => "Antigravity",
        key if key.starts_with("codex-") => "Codex",
        "demo" => uid.split(':').nth(1).unwrap_or("Codex"),
        key if connect::PROVIDERS.contains(&key) => key,
        _ => "Codex",
    };
    let name = if s.prefs.private {
        format!("账号 {number}")
    } else if let Some(alias) = s.aliases[uid].as_str().filter(|v| !v.is_empty()) {
        alias.into()
    } else if let Some(n) = uid
        .strip_prefix("codex-")
        .and_then(|n| n.parse::<usize>().ok())
    {
        format!("账号 {n:02}")
    } else if let Some(ag) = uid
        .strip_prefix("agy:账号 ")
        .and_then(|n| n.parse::<usize>().ok())
    {
        format!("账号 {ag:02}")
    } else {
        format!("已移除 {number}")
    };
    json!({
        "id":hidden_id(uid), "service":service, "name":name, "alias":"", "method":"",
        "removed":true, "interval":0, "source":false, "status":"未监控",
        "success":0, "attempt":0, "failures":0, "next":0, "expires":0,
        "canSwitch":false, "canDelete":false, "canRenew":false,
        "labels":["",""],"pool":"","left":[-1,-1],"ends":[0,0],"cached":[0,0],"models":[]
    })
}

// Client discovery touches the filesystem. Keep it out of hover painting, and
// never wait for it on the STA thread. Re-detecting invalidates the cached list.
struct Clients {
    result: [bool; 6],
    checked: Option<Instant>,
    probing: bool,
}
static CLIENTS: Mutex<Clients> = Mutex::new(Clients {
    result: [true; 6],
    checked: None,
    probing: false,
});
thread_local! {static DEMO_STARTUP: Cell<bool> = const { Cell::new(false) };}
fn installed(s: &State) -> [bool; 6] {
    if s.demo {
        return [true, true, true, false, true, false];
    }
    let mut tracker = CLIENTS.lock().unwrap();
    if s.web.hold()
        && !tracker.probing
        && tracker.checked.is_none_or(|t| t.elapsed().as_secs() >= 30)
    {
        tracker.probing = true;
        let hwnd = s.tray.hWnd as usize;
        thread::spawn(move || {
            let result = connect::availability();
            *CLIENTS.lock().unwrap() = Clients {
                result,
                checked: Some(Instant::now()),
                probing: false,
            };
            unsafe {
                PostMessageW(hwnd as HWND, webwindow::SYNC, 0, 0);
            }
        });
    }
    tracker.result
}
pub fn snapshot(s: &State) -> Value {
    let p = &s.prefs;
    let mut current = String::new();
    let mut busy = Vec::<String>::new();
    let mut accounts: Vec<Value> = rows(s)
        .enumerate()
        .map(|(i, r)| {
            if r.0 == "Codex" && r.4 == s.active {
                current = row_id(r);
            }
            if s.monitor.pending(&r.4) {
                busy.push(row_id(r));
            }
            account(s, r, i + 1)
        })
        .collect();
    accounts.extend(
        p.removed
            .iter()
            .enumerate()
            .map(|(i, uid)| hidden(s, uid, i + 1)),
    );
    let (checking, update_text, available) = update::state();
    if checking {
        busy.push("check".into());
    }
    if s.busy {
        busy.push("scan".into());
    }
    if let Some(job) = s.job {
        busy.push(
            if job.contains("切换") {
                "switch"
            } else {
                "auth"
            }
            .into(),
        );
    }
    let selected: Vec<_> = widget::selected(&s.rows, p)
        .into_iter()
        .map(|i| row_id(&s.rows[i]))
        .collect();
    let startup = if s.demo {
        DEMO_STARTUP.with(Cell::get)
    } else {
        prefs::startup()
    };
    let model = if p.private { "" } else { &s.model };
    json!({
        "accounts":accounts, "current":current, "focus":p.focus_layout, "theme":p.theme,
        "mini":p.mini, "clickOnly":p.click_only,
        "dwell":p.dwell,"timeStyle":p.time_style,"economy":p.economy,"avoidIcons":p.avoid_icons,
        "offline":s.events.offline,
        "widget":p.widget,"style":STYLES[p.style],"icon":ICONS[p.ring],
        "selected":selected,"offset":p.shift,"interval":p.interval,"privacy":p.private,
        "smart":p.adaptive,"startup":startup,"low":p.low,"recovery":p.recovered,
        "updates":p.updates,"cache":p.cache,"version":update::VERSION,
        "model":model,"busy":busy,"installed":installed(s),"demo":s.demo,
        "updateText":update_text,"updateAvailable":available,"updateInstalled":update::installed(),"notice":s.notice,
        "job":s.job.unwrap_or_default()
    })
}

fn interval(value: &Value, follow: bool) -> local::Outcome<u32> {
    match value.as_u64() {
        Some(0) if follow => Ok(0),
        Some(n @ (1 | 5 | 15 | 30 | 60)) => Ok(n as u32),
        _ => Err(INVALID),
    }
}

fn pref(s: &State, p: &mut Prefs, key: &str, v: &Value) -> local::Outcome<()> {
    let flag = || v.as_bool().ok_or(INVALID);
    match key {
        "theme" => {
            p.theme = THEMES
                .into_iter()
                .find(|t| v.as_str() == Some(*t))
                .ok_or(INVALID)?
        }
        "focus" => p.focus_layout = flag()?,
        "mini" => p.mini = flag()?,
        "clickOnly" => p.click_only = flag()?,
        "dwell" => {
            p.dwell = match v.as_u64() {
                Some(n @ (200 | 400 | 600 | 800)) => n as u32,
                _ => return Err(INVALID),
            }
        }
        "timeStyle" => {
            p.time_style = match v.as_str() {
                Some("clock") => "clock",
                Some("countdown" | "auto") => "countdown",
                _ => return Err(INVALID),
            }
        }
        "economy" => p.economy = flag()?,
        "avoidIcons" => p.avoid_icons = flag()?,
        "widget" => p.widget = flag()?,
        "smart" => p.adaptive = flag()?,
        "privacy" => p.private = flag()?,
        "low" => p.low = flag()?,
        "recovery" => p.recovered = flag()?,
        "updates" => p.updates = flag()?,
        "cache" => p.cache = flag()?,
        "interval" => p.interval = interval(v, false)?,
        "icon" => {
            p.ring = ICONS
                .iter()
                .position(|k| v.as_str() == Some(*k))
                .ok_or(INVALID)?
        }
        "style" => {
            p.style = STYLES
                .iter()
                .position(|k| v.as_str() == Some(*k))
                .ok_or(INVALID)?
        }
        "offset" => p.shift = v.as_u64().filter(|n| *n <= 8000).ok_or(INVALID)? as i32,
        "selected" => {
            let ids = v.as_array().ok_or(INVALID)?;
            if ids.is_empty() || ids.len() > s.rows.len() {
                return Err("请至少保留一个账号");
            }
            let mut keys = Vec::new();
            for id in ids {
                let key = &s.rows[lookup(s, id)?].4;
                if !keys.contains(key) {
                    keys.push(key.clone());
                }
            }
            p.selection = keys;
        }
        _ => return Err(INVALID),
    }
    Ok(())
}
fn save(s: &State, p: &Prefs) -> local::Outcome<()> {
    if !s.demo {
        p.save()?;
    }
    Ok(())
}

unsafe fn commit(h: HWND, s: &mut State, p: Prefs) {
    let before = std::mem::replace(&mut s.prefs, p);
    let p = &s.prefs;
    if !p.cache && before.cache {
        s.monitor.clear_cached(&mut s.rows);
    }
    if p.focus_layout != before.focus_layout
        || p.order != before.order
        || p.removed != before.removed
    {
        p.sort(&mut s.rows);
        s.offset = 0;
        s.down = Hit::None;
        s.hovered = Hit::None;
    }
    if p.rates != before.rates || p.interval != before.interval || p.adaptive != before.adaptive {
        let now = data::now();
        for (id, health) in &mut s.monitor.health {
            if p.interval == before.interval
                && p.adaptive == before.adaptive
                && p.rates[id] == before.rates[id]
            {
                continue;
            }
            let subset: Vec<_> = s.rows.iter().filter(|r| r.4 == *id).cloned().collect();
            health.next = now + health.delay(p, id, &subset, now);
        }
    }
    s.arm_updates(h);
    s.arm_schedule(h);
    native_update(h, s);
}

fn forget(r: &Row) -> local::Outcome<()> {
    // Paths and slot numbers are never accepted from the renderer. Check that
    // this is still the same, non-current, isolated profile before deleting.
    let _guard = data::PROFILE_IO
        .try_write()
        .map_err(|_| "正在查询，请稍后再试")?;
    if !can_switch(r, &local::active()) || local::info(r.6).0 != r.4 {
        return Err(CHANGED);
    }
    let path = local::slot(r.6);
    let root = data::root().canonicalize().map_err(|_| CHANGED)?;
    let target = path.canonicalize().map_err(|_| CHANGED)?;
    let current = local::live_home()
        .join("auth.json")
        .canonicalize()
        .map_err(|_| CHANGED)?;
    if current == target || target != root.join(format!("codex{}", r.6)).join("auth.json") {
        return Err("不能删除当前登录或非独立授权文件");
    }
    std::fs::remove_file(path).map_err(|_| "无法删除本地授权")
}
unsafe fn update_settings(
    h: HWND,
    s: &mut State,
    v: &Value,
    cmd: &str,
) -> local::Outcome<&'static str> {
    let mut p = s.prefs.clone();
    let value = &v["value"];
    let mut erase = None;
    let msg = match cmd {
        "pool" => {
            let r = &s.rows[lookup(s, &v["id"])?];
            let surface = v["surface"]
                .as_str()
                .filter(|v| matches!(*v, "mini" | "widget"))
                .ok_or(INVALID)?;
            let name = value.as_str().ok_or(INVALID)?;
            if p.private
                || r.0 != "Antigravity"
                || (!name.is_empty() && !s.rows.iter().any(|x| x.4 == r.4 && x.pool() == name))
            {
                return Err(CHANGED);
            }
            if !p.pools[&r.4].is_object() {
                p.pools[&r.4] = json!({});
            }
            p.pools[&r.4][surface] = json!(name);
            "显示的模型池已更新"
        }
        "pref" => {
            let key = v["key"].as_str().ok_or(INVALID)?;
            if key == "startup" {
                let on = value.as_bool().ok_or(INVALID)?;
                if s.demo {
                    DEMO_STARTUP.with(|c| c.set(on));
                } else {
                    prefs::set_startup(on)?;
                }
                return Ok("已保存");
            }
            pref(s, &mut p, key, value)?;
            if key == "focus"
                && p.focus_layout
                && !s.rows.iter().any(|r| r.0 == "Codex" && r.4 == s.active)
            {
                "未识别当前 Codex，暂用列表"
            } else {
                ""
            }
        }
        "interval" => {
            let r = &s.rows[lookup(s, &v["id"])?];
            let n = interval(value, true)?;
            let rates = p.rates.as_object_mut().ok_or("独立刷新配置无效")?;
            if n == 0 {
                rates.remove(&r.4);
            } else {
                rates.insert(r.4.clone(), n.into());
            }
            "刷新间隔已保存"
        }
        "move" => {
            let uid = s.rows[lookup(s, &v["id"])?].uid();
            let mut order: Vec<_> = rows(s).map(Row::uid).collect();
            let i = order.iter().position(|k| *k == uid).ok_or(CHANGED)?;
            match v["dir"].as_i64() {
                Some(-1) if i > 0 => order.swap(i, i - 1),
                Some(1) if i + 1 < order.len() => order.swap(i, i + 1),
                _ => return Err(INVALID),
            }
            p.order = order;
            "顺序已保存"
        }
        "remove" => {
            let r = &s.rows[lookup(s, &v["id"])?];
            if v.get("erase").is_some() && v["erase"].as_bool().ok_or(INVALID)? {
                if !can_switch(r, &s.active) {
                    return Err("只能清除非当前账号的独立授权");
                }
                if !s.demo {
                    erase = Some(r);
                }
            }
            let uid = r.uid();
            if p.removed.contains(&uid) {
                return Err(CHANGED);
            }
            p.removed.push(uid);
            p.selection.retain(|k| *k != r.4);
            "已停止监控"
        }
        "restore" => {
            let id = v["id"].as_str().ok_or(INVALID)?;
            let idx = p
                .removed
                .iter()
                .position(|k| hidden_id(k) == id)
                .ok_or(CHANGED)?;
            let uid = p.removed.remove(idx);
            if s.demo {
                let r = data::demo()
                    .into_iter()
                    .find(|r| r.uid() == uid)
                    .ok_or(CHANGED)?;
                s.rows.retain(|r| r.0 != "QuotaLeaf");
                s.rows.push(r);
            }
            "已恢复监控设置，正在检测账号"
        }
        _ => return Err(INVALID),
    };
    if p != s.prefs {
        save(s, &p)?;
        if let Some(r) = erase {
            if let Err(msg) = forget(r) {
                save(s, &s.prefs)?;
                return Err(msg);
            }
        }
        commit(h, s, p);
        if matches!(cmd, "remove" | "restore") && !s.demo {
            if s.busy {
                s.queued = true;
            } else {
                s.refresh(h);
            }
        }
    }
    Ok(msg)
}

unsafe fn run(h: HWND, s: &mut State, v: &Value) -> local::Outcome<&'static str> {
    let cmd = v["cmd"].as_str().ok_or(INVALID)?;
    if cmd == "pref" && v["key"] == "privacy" {
        s.privacy(h, v["value"].as_bool().ok_or(INVALID)?);
        return Ok("");
    }
    if s.job.is_some() || s.login_complete || s.modal {
        return Err("请等待账号操作完成");
    }
    match cmd {
        "alias" => {
            if s.prefs.private {
                return Err("隐私模式已隐藏别名");
            }
            let key = &s.rows[lookup(s, &v["id"])?].4;
            let name = v["value"].as_str().ok_or(INVALID)?.trim();
            if name.encode_utf16().count() > 64 || name.chars().any(char::is_control) {
                return Err("请输入不超过 64 个字符的单行别名");
            }
            if !s.demo {
                local::rename(key, name)?;
            }
            if !s.aliases.is_object() {
                s.aliases = json!({});
            }
            s.aliases[key] = name.into();
            native_update(h, s);
            return Ok("已保存别名");
        }
        "pref" | "interval" | "move" | "remove" | "restore" | "pool" => {
            return update_settings(h, s, v, cmd)
        }
        "switch" => {
            let i = lookup(s, &v["id"])?;
            if !can_switch(&s.rows[i], &s.active) {
                return Err(CHANGED);
            }
            s.click(h, Hit::Switch(i));
        }
        "refresh" => {
            if let Some(id) = v.get("id").filter(|id| !id.is_null()) {
                let i = lookup(s, id)?;
                s.click(h, Hit::One(i));
            } else {
                s.click(h, Hit::Refresh);
            }
        }
        _ if s.demo => return Err(DEMO),
        "scan" => {
            CLIENTS.lock().unwrap().checked = None;
            s.command(h, 201);
        }
        "login" | "install" => {
            let i = v["index"].as_u64().filter(|i| *i < 6).ok_or(INVALID)? as usize;
            if cmd == "install" {
                s.command(h, 300 + i as i32);
                return Ok("请按官方指引安装，完成后重新检测");
            }
            if connect::client(i).is_none() {
                return Err("未找到客户端，请先安装再重新检测");
            }
            s.command(h, connect::LOGIN[i]);
        }
        "import" => s.command(h, 7),
        "renew" => {
            let r = &s.rows[lookup(s, &v["id"])?];
            let id = renewal(r).ok_or("请在对应的官方客户端中重新登录")?;
            s.command(h, id);
        }
        "check" => {
            let install = match v.get("install") {
                None => false,
                Some(value) => value.as_bool().ok_or(INVALID)?,
            };
            if install && !update::state().2 {
                return Err("请先检查可用更新");
            }
            update::check(true, install);
        }
        _ => return Err(INVALID),
    }
    Ok("")
}

pub unsafe fn command(h: HWND, s: &mut State, v: &Value) -> Result<String, String> {
    run(h, s, v).map(str::to_owned).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_session_local_and_track_profile_replacement() {
        let mut r = data::demo().remove(0);
        let id = row_id(&r);
        assert_eq!(row_id(&r.clone()), id);
        assert_ne!(hidden_id(&r.uid()), id);
        assert!(!id.contains(&r.4));
        r.4 = "Codex:another-login".into();
        assert_ne!(row_id(&r), id);
        let id = row_id(&r);
        r.6 = 0;
        assert_ne!(row_id(&r), id);
        assert!(!can_switch(&r, "other"));
        assert_eq!(renewal(&r), Some(10));
        r.6 = 999;
        assert_eq!(renewal(&r), None);
    }

    #[test]
    fn meters_distinguish_missing_cached_and_zero() {
        let mut r = data::demo().remove(2);
        r.2 = [None, Some(data::Meter(0., 500))];
        r.7 = [0, 200];
        let v = meters(&r, false);
        assert_eq!(v["left"], json!([-1, 0]));
        assert_eq!(v["cached"], json!([0, 200_000]));
        assert_eq!(v["ends"], json!([0, 500_000]));
        assert_eq!(v["labels"], json!(["5 小时", "7 天"]));
        assert_eq!(v["pool"], "Gemini");
        let private = meters(&r, true).to_string();
        assert!(!private.contains("Gemini"));
        assert!(!private.contains(&r.4));
    }

    #[test]
    fn validate_interval_and_timestamp() {
        assert!(interval(&json!(0), false).is_err());
        assert_eq!(interval(&json!(0), true), Ok(0));
        assert!(interval(&json!("15"), true).is_err());
        assert!(interval(&json!(600), true).is_err());
        assert_eq!(millis(i64::MAX), 0);
    }
}

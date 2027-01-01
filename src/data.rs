use crate::{connect, local};
use serde_json::Value as V;
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[derive(Clone)]
pub struct Meter(pub f64, pub i64);
#[derive(Clone)]
pub struct Row(
    pub String,
    pub String,
    pub [Option<Meter>; 2],
    pub [&'static str; 2],
    pub String,   // Stable local alias key.
    pub bool,     // Has renewable Codex authorization.
    pub usize,    // Source slot, independent of display order.
    pub [i64; 2], // Last valid reading time for cached meters, zero for live data.
);
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn root() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join("QuotaLeaf")
}
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("USERPROFILE").unwrap())
}
pub fn read(p: PathBuf) -> V {
    fs::read(p)
        .ok()
        .and_then(|v| {
            serde_json::from_slice(v.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&v)).ok()
        })
        .unwrap_or_default()
}
fn stamp(v: &V) -> i64 {
    let n = v
        .as_i64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| {
            v.as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map_or(0, |t| t.timestamp())
        });
    if n > 99999999999 {
        n / 1000
    } else if n < 1000000000 {
        0
    } else {
        n
    }
}
fn meter(left: f64, t: &V) -> Option<Meter> {
    (0.0..=100.).contains(&left).then(|| Meter(left, stamp(t)))
}
fn used(v: &V, u: &str, t: &str) -> Option<Meter> {
    meter(100. - v[u].as_f64()?, &v[t])
}
fn row(name: &str, label: &str) -> Row {
    Row(
        name.into(),
        label.into(),
        [None, None],
        ["5h", "7d"],
        String::new(),
        false,
        0,
        [0; 2],
    )
}
fn codex(v: &V, label: &str) -> Row {
    let mut r = row("Codex", label);
    for k in ["primary", "secondary"] {
        let w = &v[k];
        let i = match w["windowDurationMins"].as_i64() {
            Some(300) => 0,
            Some(10080) => 1,
            _ => continue,
        };
        r.2[i] = used(w, "usedPercent", "resetsAt");
    }
    r
}
pub fn codex_profile(limits: &V, id: &str, slot: usize, renewable: bool) -> Row {
    let mut r = codex(limits, &format!("账号 {slot:02}"));
    r.4 = id.into();
    r.5 = renewable;
    r.6 = slot;
    r
}
fn parse_ag(v: &V, label: &str, rows: &mut Vec<Row>) {
    let groups = &v["command"]["data"]["groups"];
    let start = rows.len();
    for group in groups.as_array().into_iter().flatten() {
        let mut r = row("Antigravity", label);
        r.4 = format!("agy:{label}");
        for b in group["buckets"].as_array().into_iter().flatten() {
            if b["disabled"] == true {
                continue;
            }
            let id = b["id"].as_str().unwrap_or("");
            let idx = match b["window"].as_str() {
                Some("5h") => 0,
                Some("weekly") => 1,
                _ => continue,
            };
            let time = &b["reset_time"];
            if id.starts_with("3p-") && stamp(time) == 0 {
                continue;
            }
            let Some(f) = b["remaining_fraction"].as_f64() else {
                continue;
            };
            r.1 = format!(
                "{} · {}",
                label,
                if id.starts_with("3p-") {
                    "三方"
                } else if id.contains("argon") {
                    "Argon"
                } else {
                    "Gemini"
                }
            );
            r.2[idx] = meter(f * 100., time);
        }
        if r.2.iter().any(Option::is_some) {
            rows.push(r)
        }
    }
    if rows.len() == start {
        let mut r = row("Antigravity", &format!("{label} · 查询失败"));
        r.4 = format!("agy:{label}");
        rows.push(r)
    }
}
pub fn agy_cmd(index: usize) -> Option<Command> {
    let mut cmd = connect::client(1)?;
    if index > 1 {
        let dir = root().join(format!("agy{index}"));
        fs::create_dir_all(&dir).ok()?;
        cmd.env("HOME", &dir)
            .env("USERPROFILE", &dir)
            .env("APPDATA", dir.join("AppData/Roaming"))
            .env("LOCALAPPDATA", dir.join("AppData/Local"));
    }
    Some(cmd)
}
fn query_ag(index: usize) -> Option<V> {
    let mut p = agy_cmd(index)?
        .args(["usage", "--json"])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let output = p.stdout.take()?;
    let read = thread::spawn(move || serde_json::from_reader::<_, V>(output).ok());
    for _ in 0..300 {
        if p.try_wait().ok()?.is_some() {
            return read.join().ok().flatten();
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = p.kill();
    let _ = p.wait();
    None
}
pub fn login_ag(index: usize) -> bool {
    agy_cmd(index).is_some_and(|c| connect::sign_in(c, &["login"])) && connect::signed_ag(index)
}
fn cmd(i: usize) -> Option<Command> {
    let dir = if i == 0 {
        local::live_home()
    } else {
        root().join(format!("codex{}", i))
    };
    fs::create_dir_all(&dir).ok()?;
    let mut c = connect::client(0)?;
    c.current_dir(&dir)
        .env("CODEX_HOME", dir)
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY");
    for (n, _) in env::vars_os() {
        if n.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("QUOTALEAF_")
        {
            c.env_remove(n);
        }
    }
    Some(c)
}
pub fn login(i: usize, id: &str) -> local::Outcome<()> {
    let native = i == 0;
    let i = if native {
        (1..=20)
            .find(|n| !local::slot(*n).exists())
            .ok_or("最多添加 20 个账号")?
    } else {
        i
    };
    let mut c = cmd(i).ok_or("未找到 codex.exe")?;
    let dir = root().join(format!("login-{}-{}", std::process::id(), now()));
    fs::create_dir(&dir).map_err(|_| "无法建立独立登录目录")?;
    c.current_dir(&dir).env("CODEX_HOME", &dir);
    let success = connect::sign_in(c, &["login", "-c", "cli_auth_credentials_store=\"file\""]);
    let outcome = if success && native {
        let source = dir.join("auth.json");
        if id.is_empty() || local::key(&read(source.clone())) != id {
            Err("账号不匹配，已保留原登录")
        } else {
            local::install(i, &source, "")
        }
    } else if success {
        local::install(i, &dir.join("auth.json"), id)
    } else {
        Err("登录未完成，原授权保留")
    };
    let _ = fs::remove_file(dir.join("auth.json"));
    let _ = fs::remove_dir(&dir);
    outcome
}
// Avoid racing official CLI refreshes against a switch or a renewed login.
pub static PROFILE_IO: std::sync::RwLock<()> = std::sync::RwLock::new(());
pub fn query(i: usize) -> Option<V> {
    let _guard = PROFILE_IO.read().ok()?;
    let mut p = cmd(i)?
        .arg("app-server")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut input = p.stdin.take()?;
    let output = p.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let (signed_tx, signed_rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut lines = BufReader::new(output).lines();
        for (id, msg) in [
            (
                1,
                concat!(
                    r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"quotaleaf","version":""#,
                    env!("CARGO_PKG_VERSION"),
                    r#""}}}"#
                ),
            ),
            (
                2,
                r#"{"id":2,"method":"account/read","params":{"refreshToken":false}}"#,
            ),
            (
                3,
                r#"{"id":3,"method":"account/rateLimits/read","params":null}"#,
            ),
        ] {
            if id == 2 && i != 0 {
                continue;
            }
            writeln!(input, "{}", msg).ok()?;
            for l in lines.by_ref() {
                let mut r: V = serde_json::from_str(&l.ok()?).ok()?;
                if r["id"] == id {
                    if id == 3 {
                        return tx.send(r["result"]["rateLimits"].take()).ok();
                    }
                    if id == 2 {
                        if r["result"]["account"]["type"] != "chatgpt" {
                            return None;
                        }
                        signed_tx.send(()).ok()?;
                        break;
                    }
                    writeln!(input, "{{\"method\":\"initialized\"}}").ok()?;
                    break;
                }
            }
        }
        None
    });
    let result = rx
        .recv_timeout(Duration::from_secs(20))
        .ok()
        .or_else(|| signed_rx.try_recv().ok().map(|_| V::Null));
    for _ in 0..10 {
        if matches!(p.try_wait(), Ok(Some(_))) {
            return result;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let _ = p.kill();
    let _ = p.wait();
    result
}
pub fn extra(provider: &str, label: &str, v: &V) -> Row {
    let mut r = row(provider, label);
    match provider {
        "Claude Code" => {
            r.2 = ["five_hour", "seven_day"].map(|k| used(&v[k], "utilization", "resets_at"));
        }
        "Copilot" => {
            r.3 = ["高级", "聊天"];
            r.2 = ["premium_interactions", "chat"].map(|k| {
                let q = &v["quota_snapshots"][k];
                if q["unlimited"] == true {
                    return None;
                }
                meter(q["percent_remaining"].as_f64()?, &v["quota_reset_date"])
            });
        }
        "Cursor" => {
            r.3 = ["套餐", "自动"];
            let p = &v["individualUsage"]["plan"];
            r.2 = ["totalPercentUsed", "autoPercentUsed"].map(|key| {
                used(p, key, "billingCycleEnd").map(|m| Meter(m.0, stamp(&v["billingCycleEnd"])))
            });
            if r.2[0].is_none() {
                if let (Some(u), Some(limit)) = (p["used"].as_f64(), p["limit"].as_f64()) {
                    if limit > 0. {
                        r.2[0] = meter((100. - 100. * u / limit).max(0.), &v["billingCycleEnd"])
                    }
                }
            }
        }
        "Gemini CLI" => {
            r.3 = ["Pro", "Flash"];
            for b in v["buckets"].as_array().into_iter().flatten() {
                let id = b["modelId"].as_str().unwrap_or("").to_lowercase();
                let j = if id.contains("flash") {
                    1
                } else if id.contains("pro") {
                    0
                } else {
                    continue;
                };
                if let Some(m) = b["remainingFraction"]
                    .as_f64()
                    .and_then(|f| meter(f * 100., &b["resetTime"]))
                {
                    if r.2[j].as_ref().is_none_or(|old| m.0 < old.0) {
                        r.2[j] = Some(m)
                    }
                }
            }
        }
        _ => {}
    }
    r
}
pub fn config() -> PathBuf {
    let _ = fs::create_dir_all(root());
    let p = root().join("accounts.json");
    if !p.exists() {
        let _ = fs::write(&p, include_str!("../accounts.example.json"));
    }
    p
}
pub fn ag_count(cfg: &V) -> usize {
    if cfg["antigravity"] == false {
        0
    } else {
        cfg["agy_profiles"].as_u64().unwrap_or(1).min(10) as usize
    }
}
pub fn empty_row() -> Row {
    row("QuotaLeaf", "点击添加账号")
}
pub struct Source {
    pub id: String,
    pub uid: String,
    pub snapshot: bool,
    pub run: Box<dyn FnOnce() -> Vec<Row> + Send>,
}
fn should_link(
    current: &str,
    known: &std::collections::HashSet<String>,
    removed: &[String],
) -> bool {
    !current.is_empty() && !known.contains(current) && !removed.iter().any(|id| id == current)
}
pub fn sources(prefs: &crate::prefs::Prefs, allow_mirror: bool) -> Option<Vec<Source>> {
    let settings = read(config());
    if !settings.is_object() {
        return None;
    }
    let mut jobs = vec![];
    let current = local::active();
    let mut known = std::collections::HashSet::new();
    for i in 1..=settings["codex"].as_u64().unwrap_or(0).min(20) as usize {
        let (id, renewable) = local::info(i);
        let uid = format!("codex-{i}");
        if id.is_empty() || !known.insert(id.clone()) || prefs.removed.contains(&uid) {
            continue;
        }
        let active = id == current;
        jobs.push(Source {
            id: id.clone(),
            uid,
            snapshot: false,
            run: Box::new(move || {
                let mut r = codex_profile(&query(i).unwrap_or_default(), &id, i, renewable);
                let mut fallback = false;
                if r.2.iter().all(Option::is_none) && active && !renewable && local::active() == id
                {
                    if let Some(limits) = query(0).filter(|_| local::active() == id) {
                        r = codex_profile(&limits, &id, i, renewable);
                        fallback = true;
                    }
                }
                if local::info(i).0 != id {
                    return vec![];
                }
                if allow_mirror && !fallback && r.2.iter().any(Option::is_some) {
                    local::mirror(i)
                }
                vec![r]
            }),
        });
    }
    if should_link(&current, &known, &prefs.removed) {
        jobs.insert(
            0,
            Source {
                id: current.clone(),
                uid: current.clone(),
                snapshot: false,
                run: Box::new(move || {
                    let limits = query(0);
                    if local::active() != current {
                        return vec![];
                    }
                    let mut live = codex(&limits.unwrap_or_default(), "本机登录");
                    live.4 = current;
                    vec![live]
                }),
            },
        )
    }
    for i in 1..=ag_count(&settings) {
        let id = format!("agy:账号 {i:02}");
        if prefs.removed.contains(&id) {
            continue;
        }
        jobs.push(Source {
            id: id.clone(),
            uid: id,
            snapshot: false,
            run: Box::new(move || {
                if !connect::signed_ag(i) {
                    return vec![];
                }
                let mut rows = vec![];
                parse_ag(
                    &query_ag(i).unwrap_or_default(),
                    &format!("账号 {i:02}"),
                    &mut rows,
                );
                for r in &mut rows {
                    r.6 = i
                }
                rows
            }),
        })
    }
    for (p, i) in connect::links(&settings, prefs) {
        let id = connect::source(p, i);
        jobs.push(Source {
            id: id.clone(),
            uid: id,
            snapshot: false,
            run: Box::new(move || connect::read_link(p, i).into_iter().collect()),
        })
    }
    for a in settings["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["enabled"] == true)
        .take(40)
    {
        let name = a["provider"].as_str().unwrap_or("");
        if !connect::PROVIDERS[2..].contains(&name) {
            continue;
        }
        let label = a["label"].as_str().unwrap_or("默认");
        let id = format!(
            "{}:{}",
            name,
            a["snapshot"]
                .as_str()
                .or_else(|| a["token_env"].as_str())
                .unwrap_or(label)
        );
        if prefs.removed.contains(&id) || jobs.iter().any(|j| j.id == id) {
            continue;
        }
        let mut r = extra(name, label, &V::Null);
        r.4 = id.clone();
        let a = a.clone();
        jobs.push(Source {
            id: id.clone(),
            uid: id,
            snapshot: a["snapshot"].is_string(),
            run: Box::new(move || {
                let v = if let Some(file) = a["snapshot"].as_str() {
                    read(root().join(file))
                } else {
                    crate::http::fetch(&r.0, &a).unwrap_or_default()
                };
                r.2 = extra(&r.0, &r.1, &v).2;
                vec![r]
            }),
        });
    }
    Some(jobs)
}
#[cfg(test)]
pub(crate) fn discover(allow_mirror: bool) -> Vec<Row> {
    sources(&crate::prefs::Prefs::load(), allow_mirror)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|s| (s.run)())
        .collect()
}
pub fn demo() -> Vec<Row> {
    [
        ("Codex", "账号 01", 82., 55.),
        ("Codex", "账号 02", 8., 88.),
        ("Antigravity", "账号 01 · Gemini", 95., 30.),
        ("Claude Code", "工作", 69., 42.),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (n, l, a, b))| {
        Row(
            n.into(),
            l.into(),
            [
                Some(Meter(a, now() + if index == 1 { 2880 } else { 8641 })),
                Some(Meter(b, now() + if b == 88. { 421201 } else { 286201 })),
            ],
            ["5h", "7d"],
            format!("demo:{n}:{l}"),
            index != 1,
            index + 1,
            [0; 2],
        )
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn detect_only_new_codex_logins() {
        let mut known = std::collections::HashSet::new();
        assert!(!should_link("", &known, &[]));
        assert!(should_link("Codex:a", &known, &[]));
        known.insert("Codex:a".into());
        assert!(!should_link("Codex:a", &known, &[]));
        assert!(!should_link("Codex:b", &known, &["Codex:b".into()]));
        assert!(should_link("Codex:c", &known, &["Codex:b".into()]));
        let cfg: V = serde_json::from_str(include_str!("../accounts.example.json")).unwrap();
        assert_eq!(cfg["codex"], 0);
        assert_eq!(ag_count(&cfg), 1);
    }
    #[test]
    fn codex_windows() {
        let r = codex(
            &json!({"secondary":{"windowDurationMins":300,"usedPercent":18},"primary":{"windowDurationMins":10080,"usedPercent":100}}),
            "a",
        );
        assert_eq!(r.2[0].as_ref().unwrap().0, 82.);
        assert_eq!(r.2[1].as_ref().unwrap().0, 0.);
    }
    #[test]
    fn agy_multiple() {
        let sample = json!({"command":{"data":{"groups":[{"buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.25}]}]}}});
        let mut rows = vec![];
        parse_ag(&sample, "A", &mut rows);
        parse_ag(&sample, "B", &mut rows);
        assert_eq!(rows[1].2[0].as_ref().unwrap().0, 25.);
        assert_ne!(rows[0].4, rows[1].4);
    }
    #[test]
    fn optional_providers() {
        for (name, v, expected) in [
            (
                "Copilot",
                json!({"quota_snapshots":{"premium_interactions":{"percent_remaining":43}}}),
                43.,
            ),
            (
                "Cursor",
                json!({"individualUsage":{"plan":{"used":10,"limit":40}}}),
                75.,
            ),
            ("Claude Code", json!({"five_hour":{"utilization":13}}), 87.),
            (
                "Gemini CLI",
                json!({"buckets":[{"modelId":"gemini-pro","remainingFraction":0.3},{"modelId":"gemini-pro","remainingFraction":0.7}]}),
                30.,
            ),
        ] {
            assert_eq!(extra(name, "test", &v).2[0].as_ref().unwrap().0, expected);
            assert!(extra(name, "test", &V::Null).2[0].is_none());
        }
    }
    #[test]
    fn time_units() {
        assert_eq!(stamp(&json!(1798335529284i64)), 1798335529);
        assert_eq!(stamp(&json!("1970-01-01T00:00:00Z")), 0);
        assert_eq!(stamp(&json!("2026-01-01T00:00:00Z")), 1767225600);
    }
}

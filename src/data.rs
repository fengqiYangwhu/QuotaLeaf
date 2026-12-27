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
fn home() -> PathBuf {
    PathBuf::from(env::var_os("USERPROFILE").unwrap())
}
fn read(p: PathBuf) -> V {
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
    Row(name.into(), label.into(), [None, None], ["5h", "7d"])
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
fn agy(v: &V, rows: &mut Vec<Row>) {
    let a = &v["accounts"];
    let accounts: Vec<&V> = if let Some(m) = a.as_object() {
        m.values().collect()
    } else {
        a.as_array().map(|a| a.iter().collect()).unwrap_or_default()
    };
    for (i, account) in accounts.iter().enumerate() {
        let q = &account["last_quota"];
        let age = now() - stamp(&q["queriedAt"]);
        let tag = if stamp(&q["queriedAt"]) == 0 {
            "缓存".into()
        } else if age >= 3600 {
            format!("{}h 前", age / 3600)
        } else {
            format!("{}m 前", age.max(0) / 60)
        };
        for (prefix, name) in [("agy_gemini_", "Gemini"), ("agy_third_party_", "三方")] {
            let mut r = row("Antigravity", &format!("{} · {} · {}", i + 1, name, tag));
            if q["success"] == true {
                for tier in q["tiers"].as_array().into_iter().flatten() {
                    let slot = match tier["name"].as_str().and_then(|s| s.strip_prefix(prefix)) {
                        Some("five_hour") => 0,
                        Some("weekly") => 1,
                        _ => continue,
                    };
                    if name == "三方" && stamp(&tier["resetsAt"]) == 0 {
                        continue;
                    }
                    r.2[slot] = used(tier, "utilization", "resetsAt");
                }
            }
            if name == "Gemini" || r.2.iter().any(Option::is_some) {
                rows.push(r)
            }
        }
    }
}
fn cmd(i: usize) -> Option<Command> {
    let path = env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("codex.exe"))
        .find(|p| p.is_file())?;
    let dir = root().join(format!("codex{}", i));
    fs::create_dir_all(&dir).ok()?;
    let mut c = Command::new(path);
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
pub fn login(i: usize) -> bool {
    cmd(i)
        .and_then(|mut c| c.arg("login").creation_flags(0x10).status().ok())
        .is_some_and(|s| s.success())
}
fn query(i: usize) -> Option<V> {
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
    thread::spawn(move || {
        let mut lines = BufReader::new(output).lines();
        for (id, msg) in [
            (
                1,
                r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"quotaleaf","version":"0.2.0"}}}"#,
            ),
            (
                2,
                r#"{"id":2,"method":"account/rateLimits/read","params":null}"#,
            ),
        ] {
            writeln!(input, "{}", msg).ok()?;
            for l in lines.by_ref() {
                let mut r: V = serde_json::from_str(&l.ok()?).ok()?;
                if r["id"] == id {
                    if id == 2 {
                        return tx.send(r["result"]["rateLimits"].take()).ok();
                    }
                    writeln!(input, "{{\"method\":\"initialized\"}}").ok()?;
                    break;
                }
            }
        }
        None
    });
    let result = rx.recv_timeout(Duration::from_secs(20)).ok();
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
fn extra(provider: &str, label: &str, v: &V) -> Row {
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
pub fn load() -> Vec<Row> {
    let settings = read(config());
    if !settings.is_object() {
        return vec![row("QuotaLeaf", "配置格式错误")];
    }
    let mut rows = Vec::new();
    for i in 1..=settings["codex"].as_u64().unwrap_or(2).min(20) as usize {
        let label = format!("账号 {:02}", i);
        let mut r = if root().join(format!("codex{}/auth.json", i)).is_file() {
            codex(&query(i).unwrap_or_default(), &label)
        } else {
            row("Codex", &format!("{} · 右键登录", i))
        };
        if r.2.iter().all(Option::is_none) && r.1 == label {
            r.1.push_str(" · 查询失败")
        }
        rows.push(r)
    }
    if settings["antigravity"] != false {
        agy(
            &read(home().join(".cc-switch/agy_accounts.json")),
            &mut rows,
        )
    }
    for a in settings["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["enabled"] == true)
        .take(40)
    {
        let name = a["provider"].as_str().unwrap_or("");
        let label = a["label"].as_str().unwrap_or("默认");
        let v = if let Some(file) = a["snapshot"].as_str() {
            read(root().join(file))
        } else {
            crate::http::fetch(name, a).unwrap_or_default()
        };
        let mut r = extra(name, label, &v);
        if r.2.iter().all(Option::is_none) {
            r.1.push_str(" · 无数据")
        }
        rows.push(r)
    }
    if rows.is_empty() {
        rows.push(row("QuotaLeaf", "右键添加账号"))
    }
    rows
}
pub fn demo() -> Vec<Row> {
    [
        ("Codex", "账号 01", 82., 55.),
        ("Codex", "账号 02", 12., 88.),
        ("Antigravity", "1 · Gemini · 3m 前", 95., 30.),
        ("Claude Code", "工作", 69., 42.),
    ]
    .into_iter()
    .map(|(n, l, a, b)| {
        Row(
            n.into(),
            l.into(),
            [
                Some(Meter(a, now() + if a == 12. { 2880 } else { 8641 })),
                Some(Meter(b, now() + if b == 88. { 421201 } else { 286201 })),
            ],
            ["5h", "7d"],
        )
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
        let q = json!({"last_quota":{"success":true,"tiers":[{"name":"agy_gemini_five_hour","utilization":4.5,"resetsAt":"2026-12-27T05:43:23Z"}]}});
        let mut rows = vec![];
        agy(&json!({"accounts":{"a":q,"b":q}}), &mut rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].2[0].as_ref().unwrap().0, 95.5);
        assert!(rows[0].2[1].is_none());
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

//! Connect only through the selected provider's official local client.
//! The discovery registry contains local source IDs, never tokens or email addresses.
use crate::{
    data::{self, Row},
    local::Outcome,
    prefs::Prefs,
};
use serde_json::Value;
use std::{
    env, fs,
    io::Read,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub const PROVIDERS: [&str; 6] = [
    "Codex",
    "Antigravity",
    "Claude Code",
    "Gemini CLI",
    "Copilot",
    "Cursor",
];
pub const GUIDE: [&str; 6] = [
    "https://developers.openai.com/codex/cli/",
    "https://antigravity.google/download",
    "https://code.claude.com/docs/en/quickstart",
    "https://geminicli.com/docs/get-started/installation/",
    "https://cli.github.com/",
    "https://cursor.com/cli",
];
pub const LOGIN: [i32; 6] = [6, 200, 202, 203, 204, 205];

fn lookup(exe: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
}
fn node_entry(p: usize) -> Option<PathBuf> {
    let sub = match p {
        0 => "@openai/codex/bin/codex.js",
        2 => "@anthropic-ai/claude-code/cli.js",
        3 => "@google/gemini-cli/dist/index.js",
        _ => return None,
    };
    let node = lookup("node.exe")?;
    let mut roots = vec![node.parent()?.to_owned()];
    if let Some(d) = env::var_os("APPDATA") {
        roots.push(PathBuf::from(d).join("npm"))
    }
    roots
        .into_iter()
        .map(|d| d.join("node_modules").join(sub))
        .find(|f| f.is_file())
}
pub fn client(p: usize) -> Option<Command> {
    let exe = match p {
        0 => "codex.exe",
        1 => "agy.exe",
        2 => "claude.exe",
        3 => "gemini.exe",
        4 => "gh.exe",
        5 => "cursor-agent.exe",
        _ => return None,
    };
    let home = data::home();
    let mut candidates = vec![];
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    if p == 1 {
        candidates.push(home.join(".gemini/bin/agy.exe"))
    }
    if p == 2 {
        candidates.push(home.join(".local/bin/claude.exe"))
    }
    if let Some(path) = lookup(exe) {
        candidates.push(path)
    }
    if p == 0 {
        let mut versions = fs::read_dir(local.join("OpenAI/Codex/bin"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path().join("codex.exe"))
            .filter(|f| f.is_file())
            .collect::<Vec<_>>();
        versions
            .sort_by_key(|f| std::cmp::Reverse(fs::metadata(f).and_then(|m| m.modified()).ok()));
        candidates.extend(versions);
    }
    if p == 4 {
        if let Some(dir) = env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(dir).join("GitHub CLI/gh.exe"))
        }
    }
    if p == 5 {
        candidates.push(home.join(".local/bin/cursor-agent.exe"));
        candidates.push(local.join("cursor-agent/agent.exe"));
        if let Some(f) = lookup("agent.exe") {
            if f.to_string_lossy().to_lowercase().contains("cursor") {
                candidates.push(f)
            }
        }
    }
    let mut cmd = if let Some(f) = candidates.into_iter().find(|f| f.is_file()) {
        Command::new(f)
    } else {
        let entry = node_entry(p)?;
        let mut c = Command::new(lookup("node.exe")?);
        c.arg(entry);
        c
    };
    cmd.current_dir(data::root());
    for (n, _) in env::vars_os() {
        if n.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("QUOTALEAF_")
        {
            cmd.env_remove(n);
        }
    }
    if p == 4 {
        cmd.env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env("GH_NO_UPDATE_NOTIFIER", "1");
    }
    Some(cmd)
}
pub fn availability() -> [bool; 6] {
    std::array::from_fn(|i| client(i).is_some())
}
fn run(mut cmd: Command, args: &[&str], seconds: u64) -> Option<Vec<u8>> {
    let mut p = cmd
        .args(args)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = p.stdout.take()?.take(1024 * 1024);
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![];
        if out.read_to_end(&mut bytes).is_ok() {
            let _ = tx.send(bytes);
        }
    });
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        if let Some(s) = p.try_wait().ok()? {
            if !s.success() {
                return None;
            }
            return rx.recv_timeout(Duration::from_secs(1)).ok();
        }
        thread::sleep(Duration::from_millis(75));
    }
    let _ = p.kill();
    let _ = p.wait();
    None
}
pub fn signed_ag(i: usize) -> bool {
    data::agy_cmd(i)
        .and_then(|c| run(c, &["login", "--status"], 12))
        .is_some()
}
fn claude_dir(i: usize) -> PathBuf {
    if i > 0 {
        return data::root().join(format!("claude{i}"));
    }
    env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| data::home().join(".claude"))
}
fn claude(i: usize) -> Option<Command> {
    let mut c = client(2)?;
    c.env("CLAUDE_CONFIG_DIR", claude_dir(i))
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN");
    Some(c)
}
fn claude_status(i: usize) -> Option<Value> {
    let out = run(claude(i)?, &["auth", "status", "--json"], 12)?;
    let s: Value = serde_json::from_slice(&out).ok()?;
    (s["loggedIn"] == true && s["authMethod"] == "claude.ai").then_some(s)
}
pub fn source(p: usize, i: usize) -> String {
    format!("{}:local-{i}", PROVIDERS[p])
}
fn parse_status(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ![
        "not logged",
        "not signed",
        "unauthenticated",
        "logged out",
        "not authenticated",
    ]
    .iter()
    .any(|s| t.contains(s))
        && ["logged in", "authenticated as", "signed in"]
            .iter()
            .any(|s| t.contains(s))
}
fn copilot() -> Option<Value> {
    let mut c = client(4)?;
    c.env("GH_PROMPT_DISABLED", "1");
    let v: Value = serde_json::from_slice(&run(
        c,
        &["api", "--hostname", "github.com", "/copilot_internal/user"],
        15,
    )?)
    .ok()?;
    (v["quota_snapshots"].is_object() || v["copilot_plan"].is_string()).then_some(v)
}
fn cursor_status() -> bool {
    client(5)
        .and_then(|cmd| run(cmd, &["status"], 10))
        .is_some_and(|bytes| parse_status(&String::from_utf8_lossy(&bytes)))
}
fn gemini_home() -> PathBuf {
    env::var_os("GEMINI_CLI_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(data::home)
        .join(".gemini")
}
fn gemini_auth() -> Option<Value> {
    let h = gemini_home();
    if data::read(h.join("google_accounts.json"))["active"]
        .as_str()?
        .trim()
        .is_empty()
    {
        return None;
    }
    let auth = data::read(h.join("oauth_creds.json"));
    if auth["access_token"].as_str()?.trim().is_empty() {
        return None;
    }
    Some(auth)
}
fn linked_row(p: usize, i: usize, label: &str, value: &Value) -> Row {
    let mut row = data::extra(PROVIDERS[p], label, value);
    row.4 = source(p, i);
    row.6 = i;
    if row.2.iter().all(Option::is_none) {
        row.1.push_str(" · 暂无额度")
    }
    row
}
fn read_link(p: usize, i: usize) -> Option<Row> {
    match p {
        2 => {
            let status = claude_status(i)?;
            let auth = data::read(claude_dir(i).join(".credentials.json"));
            let oauth = &auth["claudeAiOauth"];
            let (value, reason) = if oauth["expiresAt"]
                .as_i64()
                .is_some_and(|ms| ms < data::now() * 1000)
            {
                (Value::Null, "授权过期")
            } else {
                oauth["accessToken"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(crate::http::claude_usage)
                    .unwrap_or((Value::Null, "暂无额度"))
            };
            #[cfg(test)]
            if value.is_null() {
                println!("Claude Code · {reason}")
            }
            let plan = status["subscriptionType"].as_str().unwrap_or("Claude");
            let label = if i == 0 {
                format!("本机 {plan}")
            } else {
                format!("账号 {i:02} · {plan}")
            };
            let mut row = linked_row(p, i, &label, &value);
            if value.is_null() {
                row.1 = format!("{label} · {reason}");
            }
            Some(row)
        }
        3 => {
            let auth = gemini_auth()?;
            let project = env::var("GOOGLE_CLOUD_PROJECT").ok();
            let v = auth["access_token"]
                .as_str()
                .and_then(|t| crate::http::authorized("Gemini CLI", t, project.as_deref()));
            if v.is_none() && auth["expiry_date"].as_i64().unwrap_or(0) <= data::now() * 1000 {
                return None;
            }
            Some(linked_row(p, i, "本机登录", &v.unwrap_or_default()))
        }
        4 => Some(linked_row(p, i, "GitHub CLI", &copilot()?)),
        5 if cursor_status() => Some(linked_row(p, i, "CLI 登录", &Value::Null)),
        _ => None,
    }
}
fn advanced(settings: &Value, p: usize) -> bool {
    settings["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|a| a["enabled"] == true && a["provider"] == PROVIDERS[p])
}
pub fn detect_extras(settings: &Value, prefs: &Prefs) -> Vec<Row> {
    let mut rows = Vec::new();
    for p in 2..=5 {
        if !advanced(settings, p) && !prefs.removed.contains(&source(p, 0)) {
            if let Some(row) = read_link(p, 0) {
                rows.push(row)
            }
        }
    }
    for i in 1..=20 {
        if !claude_dir(i).join("connected").is_file() || prefs.removed.contains(&source(2, i)) {
            continue;
        }
        if let Some(row) = read_link(2, i) {
            rows.push(row)
        }
    }
    rows
}
pub fn sign_in(mut c: Command, args: &[&str]) -> bool {
    let Ok(mut child) = c.args(args).creation_flags(0x10).spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Err(_) => return false,
            _ => thread::sleep(Duration::from_millis(300)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
pub fn reconnect_claude(i: usize) -> Outcome<&'static str> {
    if i > 20 || (i > 0 && !claude_dir(i).join("connected").is_file()) {
        return Err("登录位置已变化，请重新检测");
    }
    let cmd = claude(i).ok_or("未找到 Claude Code")?;
    if !sign_in(cmd, &["auth", "login", "--claudeai"]) || claude_status(i).is_none() {
        return Err("未确认 Claude Code 登录，请重试");
    }
    Ok("已确认 Claude Code 登录")
}
pub fn login_extra(p: usize) -> Outcome<&'static str> {
    let missing = "未找到客户端，请先安装";
    let cancelled = "未完成登录，未添加账号";
    if (3..=5).contains(&p) && advanced(&data::read(data::config()), p) {
        return Err("请先在高级配置中关闭该服务的手动来源");
    }
    match p {
        2 => {
            let i = (1..=20)
                .find(|i| {
                    let dir = claude_dir(*i);
                    !dir.exists()
                        || (dir.join("pending").is_file()
                            && !dir.join("connected").exists()
                            && !dir.join(".credentials.json").exists())
                })
                .ok_or("没有可用的 Claude 位置")?;
            let cmd = claude(i).ok_or(missing)?;
            fs::create_dir_all(claude_dir(i)).map_err(|_| "无法创建登录目录")?;
            let pending = claude_dir(i).join("pending");
            fs::write(&pending, b"1").map_err(|_| "无法保存登录状态")?;
            if !sign_in(cmd, &["auth", "login", "--claudeai"]) {
                return Err(cancelled);
            }
            let status = claude_status(i).ok_or(cancelled)?;
            for n in 0..=20 {
                if i == n || (n > 0 && !claude_dir(n).join("connected").exists()) {
                    continue;
                }
                if let Some(existing) = claude_status(n) {
                    if status["email"].is_string()
                        && status["email"] == existing["email"]
                        && status["orgId"] == existing["orgId"]
                    {
                        let _ = fs::remove_file(claude_dir(i).join(".credentials.json"));
                        return Err("此账号已接入，请在账号管理中重新登录");
                    }
                }
            }
            fs::write(claude_dir(i).join("connected"), b"1").map_err(|_| "无法保存授权状态")?;
            let _ = fs::remove_file(pending);
        }
        3 => {
            // The Gemini interactive process remains open after its OAuth flow.
            let mut c = client(p).ok_or(missing)?;
            let before = gemini_auth();
            let mut child = c.creation_flags(0x10).spawn().map_err(|_| missing)?;
            let start = Instant::now();
            while start.elapsed().as_secs() < 240 {
                if gemini_auth().is_some_and(|a| Some(&a) != before.as_ref())
                    && read_link(3, 0).is_some()
                {
                    return restore_source(3);
                }
                if child.try_wait().ok().flatten().is_some() {
                    break;
                }
                thread::sleep(Duration::from_secs(2))
            }
            return Err("未确认 Gemini 授权，请在 CLI 登录后重扫");
        }
        4 => {
            if !sign_in(
                client(p).ok_or(missing)?,
                &[
                    "auth",
                    "login",
                    "--hostname",
                    "github.com",
                    "--web",
                    "--git-protocol",
                    "https",
                    "--skip-ssh-key",
                ],
            ) {
                return Err(cancelled);
            }
            if copilot().is_none() {
                return Err("GitHub 已登录，未确认 Copilot 权限");
            }
        }
        5 => {
            if !sign_in(client(p).ok_or(missing)?, &["login"]) || !cursor_status() {
                return Err(cancelled);
            }
        }
        _ => return Err(missing),
    }
    restore_source(p)
}
fn restore_source(p: usize) -> Outcome<&'static str> {
    if p != 2 {
        let mut prefs = Prefs::load();
        let id = source(p, 0);
        if prefs.removed.contains(&id) {
            prefs.removed.retain(|k| k != &id);
            prefs.save()?;
        }
    }
    Ok("已确认登录，正在查询额度")
}
pub fn open_guide(p: usize) {
    if let Some(url) = GUIDE.get(p) {
        unsafe {
            use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW};
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                crate::wide(url).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOW,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_negative_status() {
        assert!(!parse_status("Not logged in"));
        assert!(!parse_status("Not authenticated as a user"));
        assert!(parse_status("Logged in as sample"));
        assert!(!parse_status("ready"));
    }
    #[test]
    fn guide_index_matches_login() {
        assert_eq!(PROVIDERS.len(), LOGIN.len());
        assert!(GUIDE.iter().all(|s| s.starts_with("https://")));
    }
    #[test]
    fn linked_without_quota_remains_visible() {
        let r = linked_row(5, 0, "CLI 登录", &Value::Null);
        assert_eq!(r.uid(), "Cursor:local-0");
        assert!(r.1.contains("暂无额度"));
        assert!(r.2.iter().all(Option::is_none));
        assert_ne!(source(2, 0), source(2, 1));
        assert_ne!(source(2, 0), source(3, 0));
    }
    #[test]
    fn advanced_sources_are_not_duplicated() {
        let v = serde_json::json!({"accounts":[{"provider":"Claude Code","enabled":true},{"provider":"Cursor","enabled":false}]});
        assert!(advanced(&v, 2));
        assert!(!advanced(&v, 5));
    }
}

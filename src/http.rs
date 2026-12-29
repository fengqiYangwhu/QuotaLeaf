use serde_json::Value;
use std::{ffi::c_void, ptr::null};
use windows_sys::Win32::Networking::WinHttp::*;
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut c_void) -> Option<Handle> {
    (!p.is_null()).then(|| Handle(p))
}
use crate::wide;
pub fn fetch(name: &str, a: &Value) -> Option<Value> {
    let key = a["token_env"].as_str()?;
    if !key.starts_with("QUOTALEAF_") {
        return None;
    }
    let expected = match name {
        "Claude Code" => "QUOTALEAF_CLAUDE",
        "Gemini CLI" => "QUOTALEAF_GEMINI",
        "Copilot" => "QUOTALEAF_COPILOT",
        "Cursor" => "QUOTALEAF_CURSOR",
        _ => return None,
    };
    if key != expected && !key.starts_with(&format!("{expected}_")) {
        return None;
    }
    let token = credential(key).or_else(|| std::env::var(key).ok())?;
    authorized(name, &token, a["project"].as_str())
}
pub fn authorized(name: &str, token: &str, project: Option<&str>) -> Option<Value> {
    request(name, token, project, &mut 0)
}
pub fn claude_usage(token: &str) -> (Value, &'static str) {
    let mut status = 0;
    let value = request("Claude Code", token, None, &mut status);
    let reason = match status {
        401 => "授权过期",
        403 => "访问受限",
        429 => "请求频繁",
        0 => "网络不可用",
        _ => "暂无额度",
    };
    (value.unwrap_or_default(), reason)
}
fn request(name: &str, token: &str, project: Option<&str>, code: &mut u32) -> Option<Value> {
    if token.is_empty() || token.chars().any(|c| c.is_control()) {
        return None;
    }
    let auth = format!("Authorization: Bearer {token}");
    let (host, path, headers, body) = match name {
        "Claude Code" => (
            "api.anthropic.com",
            "/api/oauth/usage",
            format!("{auth}\r\nanthropic-beta: oauth-2025-04-20"),
            String::new(),
        ),
        "Copilot" => (
            "api.github.com",
            "/copilot_internal/user",
            format!("{auth}\r\nAccept: application/json"),
            String::new(),
        ),
        "Cursor" => (
            "cursor.com",
            "/api/usage-summary",
            format!("Cookie: WorkosCursorSessionToken={token}"),
            String::new(),
        ),
        "Gemini CLI" => (
            "cloudcode-pa.googleapis.com",
            "/v1internal:retrieveUserQuota",
            format!("{auth}\r\nContent-Type: application/json"),
            project.filter(|p| !p.is_empty()).map_or_else(
                || "{}".into(),
                |p| serde_json::json!({"project":p}).to_string(),
            ),
        ),
        _ => return None,
    };
    unsafe {
        let session = handle(WinHttpOpen(
            wide("QuotaLeaf/0.10").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 8000, 8000);
        let conn = handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            wide(if body.is_empty() { "GET" } else { "POST" }).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
        {
            return None;
        }
        let len = body.len() as u32;
        if WinHttpSendRequest(
            req.0,
            wide(&headers).as_ptr(),
            u32::MAX,
            if len == 0 {
                null()
            } else {
                body.as_ptr().cast()
            },
            len,
            len,
            0,
        ) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (code as *mut u32).cast(),
            &mut 4,
            std::ptr::null_mut(),
        ) == 0
            || *code != 200
        {
            return None;
        }
        let mut data = Vec::new();
        while data.len() < 1024 * 1024 {
            let mut buf = [0u8; 8192];
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), 8192, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return serde_json::from_slice(&data).ok();
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        None
    }
}

// User-created generic credential; never enumerate other vault entries.
fn credential(key: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::*;
    unsafe {
        let mut p = std::ptr::null_mut();
        if CredReadW(wide(key).as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
            return None;
        }
        let n = (*p).CredentialBlobSize as usize;
        let result = if n > 0 && n % 2 == 0 && !(*p).CredentialBlob.is_null() {
            let bytes = std::slice::from_raw_parts((*p).CredentialBlob, n);
            let words: Vec<_> = bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            String::from_utf16(&words).ok()
        } else {
            None
        };
        CredFree(p.cast());
        result
    }
}

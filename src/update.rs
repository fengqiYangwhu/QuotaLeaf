//! Public GitHub Releases only. No authentication headers, client tokens or shell.
use crate::{data, local::Outcome, wide};
use std::{fs, io::Write, path::Path, ptr::null, sync::Mutex};
use windows_sys::Win32::{Networking::WinHttp::*, Security::Cryptography::*};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
use std::sync::atomic::{AtomicBool, Ordering};
static INSTALLING: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicBool = AtomicBool::new(false);
pub fn installed() -> bool {
    INSTALLED.load(Ordering::SeqCst)
}
pub fn installing() -> bool {
    INSTALLING.load(Ordering::SeqCst)
}
static STATE: Mutex<(bool, i64, String, bool)> = Mutex::new((false, 0, String::new(), false));
pub fn state() -> (bool, String, bool) {
    let s = STATE.lock().unwrap();
    (s.0, s.2.clone(), s.3)
}
pub fn check(manual: bool, install: bool) {
    let mut s = STATE.lock().unwrap();
    if s.0 || installed() || (!manual && data::now() - s.1 < 86400) {
        return;
    }
    s.0 = true;
    s.1 = data::now();
    s.2 = if install {
        "正在检查并更新…"
    } else {
        "正在检查 GitHub… "
    }
    .into();
    std::thread::spawn(move || {
        let result = latest(install, manual);
        let mut s = STATE.lock().unwrap();
        s.0 = false;
        match result {
            Ok((msg, available)) => {
                s.2 = msg;
                s.3 = available
            }
            Err(e) => {
                s.2 = e.into();
                s.3 = false
            }
        }
    });
}
fn version(t: &str) -> Option<[u32; 3]> {
    let mut parts = t.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?
    }
    parts.next().is_none().then_some(v)
}
fn digest(bytes: &[u8]) -> Option<String> {
    let mut hash = [0; 32];
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            bytes.as_ptr(),
            bytes.len().try_into().ok()?,
            hash.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return None;
    }
    Some(format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
struct Handle(*mut std::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(h: *mut std::ffi::c_void) -> Option<Handle> {
    (!h.is_null()).then(|| Handle(h))
}
fn get(host: &str, path: &str, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let s = handle(WinHttpOpen(
            wide(concat!("QuotaLeaf/", env!("CARGO_PKG_VERSION"))).as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(s.0, 6000, 6000, 12000, 18000);
        let c = handle(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
        let q = handle(WinHttpOpenRequest(
            c.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = if host == "api.github.com" {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        };
        if WinHttpSetOption(
            q.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(q.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(q.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            q.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            std::ptr::null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut bytes = vec![];
        loop {
            let mut buf = [0u8; 16384];
            let mut n = 0;
            if WinHttpReadData(q.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return Some(bytes);
            }
            if bytes.len() + n as usize > max {
                return None;
            }
            bytes.extend_from_slice(&buf[..n as usize])
        }
    }
}
fn latest(install: bool, manual: bool) -> Outcome<(String, bool)> {
    let meta = get(
        "api.github.com",
        "/repos/fengqiYangwhu/QuotaLeaf/releases/latest",
        1024 * 1024,
    )
    .ok_or("无法连接 GitHub，请稍后重试")?;
    let err = "发布信息无效，未更新";
    let v: serde_json::Value = serde_json::from_slice(&meta).map_err(|_| err)?;
    if v["draft"] != false || v["prerelease"] != false {
        return Err(err);
    }
    let tag = v["tag_name"].as_str().ok_or(err)?;
    let ver = tag.strip_prefix('v').and_then(version).ok_or(err)?;
    if ver <= version(VERSION).ok_or(err)? {
        return Ok(("已是最新版本".into(), false));
    }
    let a = v["assets"]
        .as_array()
        .ok_or(err)?
        .iter()
        .find(|a| a["name"] == "QuotaLeaf.exe")
        .ok_or(err)?;
    let path = format!("/fengqiYangwhu/QuotaLeaf/releases/download/{tag}/QuotaLeaf.exe");
    if a["browser_download_url"] != format!("https://github.com{path}") {
        return Err(err);
    }
    let expected = a["digest"].as_str().ok_or("缺少 SHA-256，已停止更新")?;
    if !install {
        return Ok((format!("可更新至 {tag}"), true));
    }
    let bytes = get("github.com", &path, 16 * 1024 * 1024).ok_or("下载失败，已保留原版本")?;
    if a["size"].as_u64() != Some(bytes.len() as u64)
        || !bytes.starts_with(b"MZ")
        || digest(&bytes).as_deref() != Some(expected)
    {
        return Err("文件校验失败，已保留原版本");
    }
    let exe = std::env::current_exe().map_err(|_| err)?;
    if !manual && !crate::prefs::Prefs::load().updates {
        return Err("自动更新已关闭");
    }
    INSTALLING.store(true, Ordering::SeqCst);
    let installed = replace(&exe, &bytes, expected);
    INSTALLED.store(installed.is_ok(), Ordering::SeqCst);
    INSTALLING.store(false, Ordering::SeqCst);
    installed?;
    Ok((format!("{tag} 已安装，重启组件生效"), false))
}
fn replace(exe: &Path, bytes: &[u8], expected: &str) -> Outcome<()> {
    let tmp = exe.with_extension(format!("{}.download", std::process::id()));
    let bak = exe.with_extension(format!("{}.{}.bak", VERSION, data::now()));
    let err = "无法安装，请检查目录写入权限";
    if !fs::symlink_metadata(exe).is_ok_and(|m| m.is_file()) {
        return Err(err);
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| err)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let swap = || {
        result.map_err(|_| err)?;
        if digest(&fs::read(&tmp).map_err(|_| err)?).as_deref() != Some(expected) {
            return Err("下载文件校验失败");
        }
        if bak.exists() {
            return Err(err);
        }
        fs::rename(exe, &bak).map_err(|_| err)?;
        if fs::rename(&tmp, exe).is_err() {
            fs::rename(&bak, exe).map_err(|_| "还原失败，请恢复同目录 .bak 文件")?;
            return Err(err);
        }
        Ok(())
    };
    let res = swap();
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    res
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_versions() {
        assert!(version("0.10.0") > version("0.9.9"));
        for t in ["1.0.1-beta", "1.0", "2.0.0/evil", "1.2.3.4"] {
            assert_eq!(version(t), None)
        }
    }
    #[test]
    fn update_check_and_backup() {
        let d =
            std::env::temp_dir().join(format!("ql-test-{}-{}", std::process::id(), data::now()));
        fs::create_dir(&d).unwrap();
        let path = d.join("test.bin");
        fs::write(&path, b"old").unwrap();
        assert!(replace(&path, b"abc", "bad").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        replace(
            &path,
            b"abc",
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        let files = fs::read_dir(&d).unwrap().flatten().collect::<Vec<_>>();
        assert_eq!(files.len(), 2);
        for f in files {
            fs::remove_file(f.path()).unwrap()
        }
        fs::remove_dir(d).unwrap()
    }
    #[test]
    #[ignore]
    fn github_read_only() {
        println!("{}", latest(false, false).unwrap().0)
    }
}

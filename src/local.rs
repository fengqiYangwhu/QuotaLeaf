//! Local profiles. Only the isolated Codex CLI owns a profile's renewal token.
use crate::data;
use serde_json::{json, Value as V};
use std::{
    env,
    ffi::{c_void, CString},
    fs,
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
pub type Outcome<T> = Result<T, &'static str>;
pub fn live_home() -> PathBuf {
    env::var_os("CODEX_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data::home().join(".codex"))
}
pub fn slot(i: usize) -> PathBuf {
    data::root().join(format!("codex{i}")).join("auth.json")
}
fn account(v: &V) -> Option<&str> {
    if v["auth_mode"] != "chatgpt" || !v["OPENAI_API_KEY"].is_null() {
        return None;
    }
    v["tokens"]["account_id"].as_str().filter(|s| !s.is_empty())
}
fn renewable(v: &V) -> bool {
    v["tokens"]["refresh_token"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
}
fn usable(v: &V) -> bool {
    account(v).is_some()
        && v["tokens"]["access_token"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
}
pub fn key(v: &V) -> String {
    account(v).map_or(String::new(), |s| format!("Codex:{s}"))
}
pub fn info(i: usize) -> (String, bool) {
    let auth = data::read(slot(i));
    (key(&auth), renewable(&auth))
}
pub fn active() -> String {
    let auth = data::read(live_home().join("auth.json"));
    if usable(&auth) {
        key(&auth)
    } else {
        String::new()
    }
}
pub fn aliases() -> V {
    data::read(data::root().join("aliases.json"))
}
pub fn rename(id: &str, name: &str) -> Outcome<()> {
    let path = data::root().join("aliases.json");
    update_alias(&path, id, name)
}
fn update_alias(path: &Path, id: &str, name: &str) -> Outcome<()> {
    let mut map = data::read(path.to_owned());
    if path.exists() && !map.is_object() {
        return Err("别名文件格式错误");
    }
    if !map.is_object() {
        map = json!({})
    }
    let entries = map.as_object_mut().unwrap();
    if name.trim().is_empty() {
        entries.remove(id);
    } else {
        entries.insert(id.to_owned(), V::String(name.trim().into()));
    }
    write_atomic(path, &serde_json::to_vec_pretty(&map).unwrap())
}
// A sibling temporary file keeps the final rename on the same volume.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Outcome<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&tmp)
        .map_err(|_| "无法创建临时文件")?;
    let saved = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if saved.is_err() || fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(tmp);
        return Err("写入失败，请检查权限");
    }
    Ok(())
}
pub fn protect(input: &[u8], encrypt: bool) -> Outcome<Vec<u8>> {
    unsafe {
        let blob = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut output = std::mem::zeroed();
        let ok = if encrypt {
            CryptProtectData(
                &blob,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &blob,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("登录备份保护失败");
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}
fn projection(target: &V) -> Outcome<Vec<u8>> {
    if !usable(target) {
        return Err("账号授权无效");
    }
    let t = &target["tokens"];
    // Only project access; never hand a rotating refresh token to two CLI homes.
    serde_json::to_vec_pretty(&json!({"auth_mode":"chatgpt","OPENAI_API_KEY":null,"last_refresh":target["last_refresh"],
 "tokens":{"account_id":t["account_id"],"access_token":t["access_token"],"id_token":t["id_token"],"refresh_token":""}})).map_err(|_|"无法生成登录文件")
}
fn replace(home: &Path, store: &Path, expected: &str, after: &str, bytes: &[u8]) -> Outcome<()> {
    let path = home.join("auth.json");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err("登录文件不是普通文件");
    }
    let mut locks = Vec::new();
    for f in ["auth.json.lock", "auth.lock"] {
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(home.join(f))
            .map_err(|_| "无法锁定登录文件")?;
        lock.try_lock().map_err(|_| "Codex 正在更新，请稍后重试")?;
        locks.push(lock);
    }
    let old = fs::read(&path).map_err(|_| "未找到本地登录")?;
    let v: V = serde_json::from_slice(&old).map_err(|_| "无法识别本地登录")?;
    if expected.is_empty() || key(&v) != expected || after.is_empty() {
        return Err("本地账号已变化，请重试");
    }
    let target: V = serde_json::from_slice(bytes).map_err(|_| "目标格式无效")?;
    if !usable(&target) || key(&target) != after {
        return Err("目标账号已变化");
    }
    if after == expected && renewable(&v) {
        return Err("本地已独立登录，已保留");
    }
    if after != expected {
        // Keep the last complete login separately from the one-step undo record.
        let encrypted = protect(&old, true)?;
        if renewable(&v) {
            write_atomic(&store.join("original.dpapi"), &encrypted)?;
        }
        write_atomic(&store.join("previous.dpapi"), &encrypted)?;
    }
    if fs::read(&path).ok().as_ref() != Some(&old) {
        return Err("登录已被其他程序修改");
    }
    write_atomic(&path, bytes)?;
    if key(&data::read(path.clone())) != after {
        if fs::read(&path).ok().as_deref() == Some(bytes) {
            write_atomic(&path, &old)?;
        }
        return Err("登录核对失败，请刷新");
    }
    Ok(())
}
pub fn switch(i: usize, expected: &str, after: &str) -> Outcome<data::Row> {
    if expected == after || after.is_empty() {
        return Err("请先登录目标账号");
    }
    if info(i).0 != after {
        return Err("账号已变化，请刷新");
    }
    let limits = data::query(i).ok_or("目标授权不可用，请重新授权")?;
    let _guard = data::PROFILE_IO.write().map_err(|_| "账号正在更新")?;
    if !limits.is_object() {
        return Err("无法验证目标，请重新授权");
    }
    let auth = data::read(slot(i));
    if key(&auth) != after {
        return Err("账号已变化，请刷新");
    }
    let home = live_home();
    if home.canonicalize().ok().is_some_and(|p| {
        data::root()
            .canonicalize()
            .is_ok_and(|store| p.starts_with(store))
    }) {
        return Err("不能覆盖组件的登录目录");
    }
    // Only keep a separate access-only profile when the user explicitly
    // switches away from a native login that has no managed profile yet.
    let original = data::read(home.join("auth.json"));
    if expected.is_empty() || key(&original) != expected {
        return Err("本机账号已变化，请刷新");
    }
    if !(1..=20).any(|n| info(n).0 == expected)
        && !crate::prefs::Prefs::load()
            .removed
            .iter()
            .any(|k| k == expected)
    {
        let n = (1..=20)
            .find(|n| !slot(*n).exists())
            .ok_or("请先为本机账号腾出一个位置")?;
        let access: V =
            serde_json::from_slice(&projection(&original)?).map_err(|_| "本机授权无效")?;
        save_profile(n, access, "")?;
    }
    let record = data::root().join("projection.json");
    let prev = fs::read(&record).ok();
    let out = projection(&auth)?;
    write_atomic(
        &record,
        &serde_json::to_vec(&json!({"slot":i,"key":after})).unwrap(),
    )?;
    let result = replace(&home, &data::root(), expected, after, &out);
    if result.is_err() {
        if let Some(b) = prev {
            write_atomic(&record, &b)?
        } else {
            let _ = fs::remove_file(record);
        }
    }
    result?;
    Ok(data::codex_profile(&limits, after, i, renewable(&auth)))
}
pub fn restore(expected: &str) -> Outcome<()> {
    let encrypted =
        fs::read(data::root().join("original.dpapi")).map_err(|_| "未找到原登录备份")?;
    let bytes = protect(&encrypted, false)?;
    let original: V = serde_json::from_slice(&bytes).map_err(|_| "备份无效")?;
    let live = data::read(live_home().join("auth.json"));
    if renewable(&live) {
        return Err("当前有独立登录，已保留");
    }
    replace(
        &live_home(),
        &data::root(),
        expected,
        &key(&original),
        &bytes,
    )?;
    let _ = fs::remove_file(data::root().join("projection.json"));
    Ok(())
}
// A CLI refresh can rotate a profile access token. Only update our own projection.
pub fn mirror(i: usize) {
    let state = data::read(data::root().join("projection.json"));
    if state["slot"].as_u64() != Some(i as u64) {
        return;
    }
    let Ok(_guard) = data::PROFILE_IO.write() else {
        return;
    };
    if data::read(data::root().join("projection.json")) != state {
        return;
    }
    let auth = data::read(slot(i));
    let id = key(&auth);
    if id.is_empty() || state["key"] != id {
        return;
    }
    let home = live_home();
    let live = data::read(home.join("auth.json"));
    if key(&live) != id
        || renewable(&live)
        || live["tokens"]["access_token"] == auth["tokens"]["access_token"]
    {
        return;
    }
    if let Ok(b) = projection(&auth) {
        let _ = replace(&home, &data::root(), &id, &id, &b);
    }
}
pub fn import(i: usize, source: &Path) -> Outcome<&'static str> {
    let source_key = key(&data::read(source.to_path_buf()));
    if source_key.is_empty() {
        return Err("请选择有效的 ChatGPT 授权文件");
    }
    if let Some(n) = (1..=20).find(|n| info(*n).0 == source_key) {
        if info(n).1 {
            return Err("已有独立授权，请在菜单重新授权");
        }
        install(n, source, &source_key)?;
        return Ok("同一账号授权已更新");
    }
    if i > 20 {
        return Err("最多添加 20 个账号");
    }
    install(i, source, "")?;
    Ok("已导入本地账号")
}
pub fn install(i: usize, source: &Path, expected: &str) -> Outcome<()> {
    let _guard = data::PROFILE_IO.write().map_err(|_| "授权文件正在更新")?;
    let v = data::read(source.to_owned());
    save_profile(i, v, expected)
}
fn save_profile(i: usize, v: V, expected: &str) -> Outcome<()> {
    if !(1..=20).contains(&i) {
        return Err("账号位置无效");
    }
    if renewable(&v)
        && data::read(live_home().join("auth.json"))["tokens"]["refresh_token"]
            == v["tokens"]["refresh_token"]
    {
        return Err("正在使用的续期凭据不能复制，请独立授权");
    }
    if !usable(&v) {
        return Err("需要 ChatGPT 登录的 auth.json");
    }
    let id = key(&v);
    if !expected.is_empty() && id != expected {
        return Err("账号不匹配，已保留原登录");
    }
    let mut cfg = data::read(data::config());
    if !cfg.is_object() {
        return Err("账号配置格式错误");
    }
    let path = slot(i);
    if info(i).0 != expected || (expected.is_empty() && path.exists()) {
        return Err("账号已变化，请刷新");
    }
    if (1..=20).any(|n| n != i && info(n).0 == id) {
        return Err("该账号已在列表中");
    }
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| "创建目录失败")?;
    write_atomic(&path, &serde_json::to_vec_pretty(&v).unwrap())?;
    if (i as u64) > cfg["codex"].as_u64().unwrap_or(0) {
        cfg["codex"] = json!(i);
        write_atomic(&data::config(), &serde_json::to_vec_pretty(&cfg).unwrap())?;
    }
    let mut prefs = crate::prefs::Prefs::load();
    let saved = prefs.removed.len();
    let uid = format!("codex-{i}");
    prefs.removed.retain(|s| s != &uid && s != &id);
    let mut reordered = false;
    for key in &mut prefs.order {
        if *key == id {
            *key = uid.clone();
            reordered = true;
        }
    }
    // The native login precedes unranked managed profiles. Keep its position
    // when switching away creates its first managed slot.
    if !reordered && !prefs.order.contains(&uid) && active() == id {
        prefs.order.push(uid);
        reordered = true;
    }
    if saved != prefs.removed.len() || reordered {
        prefs.save()?;
    }
    Ok(())
}
fn recent(home: &Path) -> Option<String> {
    let p = home.join("state_5.sqlite");
    if !p.is_file() {
        return None;
    }
    let file = CString::new(p.to_str()?).ok()?;
    let sql=c"SELECT model FROM threads WHERE archived=0 AND thread_source='user' AND model IS NOT NULL AND model<>'' ORDER BY updated_at DESC LIMIT 1";
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        // Resolve optional system SQLite once. Older builds still have config.toml.
        static SQL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let dll = *SQL.get_or_init(|| {
            LoadLibraryExW(
                crate::wide("winsqlite3.dll").as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            ) as usize
        }) as *mut c_void;
        if dll.is_null() {
            return None;
        }
        macro_rules! resolve {
            ($name:ident,$signature:ty) => {
                let $name = std::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(
                    GetProcAddress(dll, concat!(stringify!($name), "\0").as_ptr())?,
                );
            };
        }
        type Ptr = *mut c_void;
        resolve!(
            sqlite3_open_v2,
            unsafe extern "C" fn(*const i8, *mut Ptr, i32, *const i8) -> i32
        );
        resolve!(
            sqlite3_prepare_v2,
            unsafe extern "C" fn(Ptr, *const i8, i32, *mut Ptr, *mut *const i8) -> i32
        );
        resolve!(sqlite3_step, unsafe extern "C" fn(Ptr) -> i32);
        resolve!(
            sqlite3_column_text,
            unsafe extern "C" fn(Ptr, i32) -> *const u8
        );
        resolve!(sqlite3_finalize, unsafe extern "C" fn(Ptr) -> i32);
        resolve!(sqlite3_close, unsafe extern "C" fn(Ptr) -> i32);
        let mut db = null_mut();
        let mut stmt = null_mut();
        let mut model = None;
        if sqlite3_open_v2(file.as_ptr(), &mut db, 1, null()) == 0
            && sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut stmt, null_mut()) == 0
            && sqlite3_step(stmt) == 100
        {
            let s = sqlite3_column_text(stmt, 0);
            if !s.is_null() {
                model = Some(
                    std::ffi::CStr::from_ptr(s.cast())
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        sqlite3_finalize(stmt);
        sqlite3_close(db);
        model
    }
}
pub fn model() -> String {
    let dir = live_home();
    if let Some(m) = recent(&dir) {
        return format!("最近会话 · {m}");
    }
    if let Ok(cfg) = fs::read_to_string(dir.join("config.toml")) {
        for line in cfg
            .lines()
            .map(str::trim)
            .take_while(|s| !s.starts_with('['))
        {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "model" {
                    return format!(
                        "默认 · {}",
                        v.split('#')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches(['\'', '"'])
                    );
                }
            }
        }
    }
    "模型未知".into()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn profile(id: &str) -> V {
        json!({"auth_mode":"chatgpt","tokens":{"account_id":id,"access_token":"example","refresh_token":"keep-in-owner"}})
    }
    #[test]
    fn independent_switch_roundtrip() {
        let dir = env::temp_dir().join(format!("ql-switch-{}-{}", std::process::id(), data::now()));
        fs::create_dir(&dir).unwrap();
        let original = serde_json::to_vec(&profile("a")).unwrap();
        let path = dir.join("auth.json");
        fs::write(&path, &original).unwrap();
        let b = projection(&profile("b")).unwrap();
        assert!(replace(&dir, &dir, "Codex:wrong", "Codex:b", &b).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(replace(&dir, &dir, "Codex:a", "Codex:c", &b).is_err());
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join("auth.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert!(replace(&dir, &dir, "Codex:a", "Codex:b", &b).is_err());
        drop(lock);
        replace(&dir, &dir, "Codex:a", "Codex:b", &b).unwrap();
        let live = data::read(path.clone());
        assert_eq!(key(&live), "Codex:b");
        assert!(!renewable(&live));
        let stored = fs::read(dir.join("original.dpapi")).unwrap();
        assert_ne!(stored, original);
        let restored = protect(&stored, false).unwrap();
        assert_eq!(original, restored);
        replace(&dir, &dir, "Codex:b", "Codex:a", &restored).unwrap();
        assert_eq!(original, fs::read(path).unwrap());
        for file in [
            "auth.json",
            "auth.lock",
            "auth.json.lock",
            "original.dpapi",
            "previous.dpapi",
        ] {
            fs::remove_file(dir.join(file)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn aliases_survive_reload() {
        let p = env::temp_dir().join(format!("ql-alias-test-{}.json", std::process::id()));
        update_alias(&p, "Codex:a", "  工作  ").unwrap();
        update_alias(&p, "Codex:b", "备用").unwrap();
        assert_eq!(data::read(p.clone())["Codex:a"], "工作");
        update_alias(&p, "Codex:a", "").unwrap();
        assert_eq!(data::read(p.clone()), json!({"Codex:b":"备用"}));
        fs::remove_file(p).unwrap();
    }
    #[test]
    fn reject_invalid_login() {
        assert!(projection(&json!({"auth_mode":"apikey","OPENAI_API_KEY":"example"})).is_err());
        assert!(
            projection(&json!({"auth_mode":"chatgpt","tokens":{"account_id":"no-access"}}))
                .is_err()
        );
    }
    #[test]
    #[ignore = "uses local signed-in profiles to verify the CLI integrations"]
    fn local_profiles() {
        let initial = active();
        assert!(data::query(0).is_some(), "Native login was not recognized");
        let rows = data::discover(false);
        for name in crate::connect::PROVIDERS {
            let mut accounts = std::collections::HashSet::new();
            let mut with_usage = std::collections::HashSet::new();
            for row in rows.iter().filter(|row| row.0 == name) {
                accounts.insert(row.uid());
                if row.2.iter().any(Option::is_some) {
                    with_usage.insert(row.uid());
                }
            }
            println!(
                "{name} accounts={}, usage={}",
                accounts.len(),
                with_usage.len()
            );
        }
        assert!(!initial.is_empty());
        assert_eq!(initial, active());
        assert!(rows.iter().any(|r| r.4 == initial));
        assert!(
            rows.iter()
                .filter(|r| r.0 == "Codex" && r.2[0].is_some())
                .count()
                >= 2
        );
        assert!(rows
            .iter()
            .any(|r| r.0 == "Antigravity" && r.2[1].is_some()));
        assert!(model().starts_with("最近会话"));
    }
}

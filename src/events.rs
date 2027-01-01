//! All state changes and timer arming run on the tray UI thread. The file
//! watcher and Windows network callbacks only post notifications.
use super::*;
use std::{ffi::c_void, os::windows::ffi::OsStrExt};
use windows_sys::Win32::{
    NetworkManagement::IpHelper::{CancelMibChangeNotify2, FreeMibTable, GetIpForwardTable2},
    Networking::WinSock::{
        NetworkConnectivityLevelHintNone, AF_UNSPEC, NL_NETWORK_CONNECTIVITY_HINT,
    },
    Storage::FileSystem::*,
    System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
    System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification},
};
const AUTH: u32 = WM_APP + 61;
const WATCH_FAILED: u32 = WM_APP + 62;
const NETWORK: u32 = WM_APP + 63;
const DEBOUNCE: usize = 62;
const RECOVER: usize = 63;
const QUOTA: usize = 1;
const FALLBACK: usize = 5;
const CHECK_UPDATE: usize = 64;
const CHECK_NETWORK: usize = 65;

#[derive(Default)]
pub struct Events {
    pub offline: bool,
    pub retry: i64,
    locked: bool,
    suspended: bool,
    reconnect: bool,
    network: HANDLE,
    watching: bool,
    next_update: i64,
}

// NCSI can report LocalAccess even with working internet (VPN, proxy, or
// blocked Microsoft connectivity tests). Only pause on explicit None with
// corroboration from the local routing table. No external probe is sent.
fn offline(level: i32, route: impl FnOnce() -> Option<bool>) -> bool {
    level == NetworkConnectivityLevelHintNone && route() == Some(false)
}

unsafe fn default_route() -> Option<bool> {
    let mut table = null_mut();
    if GetIpForwardTable2(AF_UNSPEC, &mut table) != 0 || table.is_null() {
        return None;
    }
    let routes = std::slice::from_raw_parts(
        std::ptr::addr_of!((*table).Table)
            .cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2>(),
        (*table).NumEntries as usize,
    );
    let found = routes
        .iter()
        .any(|r| r.Loopback == 0 && r.DestinationPrefix.PrefixLength == 0);
    FreeMibTable(table.cast());
    Some(found)
}

unsafe fn system_offline() -> bool {
    type Query = unsafe extern "system" fn(*mut NL_NETWORK_CONNECTIVITY_HINT) -> u32;
    // The statically imported IP Helper APIs keep this module loaded.
    let lib = GetModuleHandleW(wide("iphlpapi.dll").as_ptr());
    if lib.is_null() {
        return false;
    }
    let Some(query) = GetProcAddress(lib, c"GetNetworkConnectivityHint".as_ptr().cast()) else {
        return false;
    };
    let query: Query = std::mem::transmute(query);
    let mut hint = zeroed();
    query(&mut hint) == 0 && offline(hint.ConnectivityLevel, || default_route())
}

unsafe extern "system" fn network_change(ctx: *const c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
    // Read the latest hint on the UI thread, not a possibly stale callback.
    PostMessageW(ctx as HWND, NETWORK, 0, 0);
}

unsafe fn subscribe_network(h: HWND) -> (HANDLE, bool) {
    // These functions are optional on older Windows 10 builds.
    let lib = LoadLibraryExW(
        wide("iphlpapi.dll").as_ptr(),
        null_mut(),
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    );
    if lib.is_null() {
        return (null_mut(), false);
    }
    let mut handle = null_mut();
    type Subscribe = unsafe extern "system" fn(
        unsafe extern "system" fn(*const c_void, NL_NETWORK_CONNECTIVITY_HINT),
        *const c_void,
        u8,
        *mut HANDLE,
    ) -> u32;
    if let Some(subscribe) =
        GetProcAddress(lib, c"NotifyNetworkConnectivityHintChange".as_ptr().cast())
    {
        let subscribe: Subscribe = std::mem::transmute(subscribe);
        if subscribe(network_change, h.cast(), 0, &mut handle) == 0 {
            let disconnected = system_offline();
            FreeLibrary(lib);
            return (handle, disconnected);
        }
    }
    FreeLibrary(lib);
    (null_mut(), false)
}

// FILE_NOTIFY_INFORMATION is a chain of byte offsets. Never dispatch names
// or contents outside this thread. Overflow means we need a fresh snapshot.
fn auth_changed(bytes: &[u8]) -> bool {
    let mut b = bytes;
    while b.len() >= 12 {
        let offset = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        let Some(name) = b.get(12..12 + len) else {
            return true;
        };
        if len == 18
            && name
                .chunks_exact(2)
                .zip(b"auth.json")
                .all(|(part, c)| part[1] == 0 && part[0].eq_ignore_ascii_case(c))
        {
            return true;
        }
        if offset == 0 {
            return false;
        }
        if offset < 12 + len || offset > b.len() {
            return true;
        }
        b = &b[offset..];
    }
    true
}

fn watch(h: HWND) -> bool {
    watch_path(h, &local::live_home())
}

fn watch_path(h: HWND, path: &std::path::Path) -> bool {
    let hwnd = h as usize;
    let folder: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    std::thread::Builder::new()
        .name("auth-change".into())
        .spawn(move || unsafe {
            let dir = CreateFileW(
                folder.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            );
            if dir != INVALID_HANDLE_VALUE {
                let mut buffer = [0u32; 2048];
                let mut bytes = 0;
                loop {
                    if ReadDirectoryChangesW(
                        dir,
                        buffer.as_mut_ptr().cast(),
                        std::mem::size_of_val(&buffer) as u32,
                        0,
                        FILE_NOTIFY_CHANGE_FILE_NAME
                            | FILE_NOTIFY_CHANGE_LAST_WRITE
                            | FILE_NOTIFY_CHANGE_SIZE,
                        &mut bytes,
                        null_mut(),
                        None,
                    ) == 0
                    {
                        break;
                    }
                    let record = std::slice::from_raw_parts(buffer.as_ptr().cast(), bytes as usize);
                    if auth_changed(record) && PostMessageW(hwnd as HWND, AUTH, 0, 0) == 0 {
                        break;
                    }
                }
                CloseHandle(dir);
            }
            PostMessageW(hwnd as HWND, WATCH_FAILED, 0, 0);
        })
        .is_ok()
}

impl Events {
    pub unsafe fn new(h: HWND, demo: bool) -> Self {
        if demo {
            return Self::default();
        }
        WTSRegisterSessionNotification(h, 0);
        let (network, offline) = subscribe_network(h);
        if offline {
            SetTimer(h, CHECK_NETWORK, 60_000, None);
        }
        let watching = watch(h);
        if !watching {
            SetTimer(h, FALLBACK, 30_000, None);
        }
        Self {
            network,
            offline,
            watching,
            reconnect: offline,
            ..Self::default()
        }
    }
    pub fn sleeping(&self) -> bool {
        self.locked || self.suspended
    }
    pub fn paused(&self) -> bool {
        self.sleeping() || self.offline
    }
    pub unsafe fn shutdown(&mut self, h: HWND) {
        WTSUnRegisterSessionNotification(h);
        if !self.network.is_null() {
            CancelMibChangeNotify2(self.network);
            self.network = null_mut();
        }
    }
}

fn until(at: i64) -> u32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    (at.max(0) as u128 * 1000)
        .saturating_sub(now)
        .clamp(50, 2_147_483_647) as u32
}

impl State {
    // A user-initiated retry got a live, non-cached quota response. Do not
    // repeat that request or reset the schedules of the other accounts.
    pub unsafe fn quota_reachable(&mut self, h: HWND) {
        if !self.events.offline {
            return;
        }
        self.events.offline = false;
        self.events.reconnect = false;
        KillTimer(h, CHECK_NETWORK);
        self.arm_updates(h);
        self.notify(h, "已连接 · 额度已更新");
    }
    pub unsafe fn arm_schedule(&mut self, h: HWND) {
        KillTimer(h, QUOTA);
        if self.demo || self.events.paused() || self.job.is_some() {
            return;
        }
        let when = self.monitor.deadline(&self.prefs).max(self.events.retry);
        SetTimer(h, QUOTA, until(when), None);
    }
    pub unsafe fn arm_updates(&mut self, h: HWND) {
        KillTimer(h, CHECK_UPDATE);
        if self.demo || !self.prefs.updates || self.events.paused() {
            return;
        }
        let now = data::now();
        if self.events.next_update <= now {
            update::check(false, true);
            self.events.next_update = now + 86400;
        }
        SetTimer(h, CHECK_UPDATE, until(self.events.next_update), None);
    }
    unsafe fn pause_or_resume(&mut self, h: HWND, was_paused: bool) {
        KillTimer(h, CHECK_NETWORK);
        if self.events.offline && !self.events.sleeping() && !self.demo {
            // Catch missed network callbacks, including changes during sleep.
            SetTimer(h, CHECK_NETWORK, 60_000, None);
        }
        if self.events.sleeping() {
            traymenu::close(self);
            self.cancel_hover(h);
            if self.shown && !self.web.hold() && !self.modal {
                self.close(h);
            }
            KillTimer(h, FALLBACK);
            KillTimer(h, DEBOUNCE);
            KillTimer(h, 7);
            self.sync_widget(false);
        } else if !self.demo {
            self.sync_widget(true);
            if !self.events.watching {
                SetTimer(h, FALLBACK, 30_000, None);
            }
        }
        if self.events.paused() {
            for id in [QUOTA, CHECK_UPDATE, RECOVER] {
                KillTimer(h, id);
            }
            self.monitor.queue.clear();
            if self.events.offline && !self.events.sleeping() {
                self.notify_error(h, "网络离线 · 可点刷新重试");
            }
        } else if was_paused {
            // Allow network routes and clients to settle, merge duplicate wake events.
            SetTimer(h, RECOVER, 1200, None);
        }
        self.popup.repaint();
        self.web.sync(h);
        InvalidateRect(h, null(), 0);
    }

    pub unsafe fn event(&mut self, h: HWND, msg: u32, w: usize, _l: isize) -> bool {
        let was_paused = self.events.paused();
        match msg {
            AUTH if !self.demo => {
                if !self.events.sleeping() {
                    SetTimer(h, DEBOUNCE, 220, None);
                }
            }
            WATCH_FAILED if !self.demo => {
                self.events.watching = false;
                if !self.events.sleeping() {
                    SetTimer(h, FALLBACK, 30_000, None);
                }
            }
            NETWORK => {
                let disconnected = if self.demo { w != 0 } else { system_offline() };
                if self.events.offline == disconnected {
                    return true;
                }
                self.events.offline = disconnected;
                self.events.reconnect |= self.events.offline;
                self.pause_or_resume(h, was_paused);
            }
            // Exercise dismissal on an isolated demo window, without moving
            // the desktop cursor or generating a genuine system click.
            m if m == WM_APP + 69 && self.demo && self.listening => {
                self.dismiss_at(
                    h,
                    POINT {
                        x: -30000,
                        y: -30000,
                    },
                );
            }
            WM_WTSSESSION_CHANGE if matches!(w as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) => {
                self.events.locked = w as u32 == WTS_SESSION_LOCK;
                self.pause_or_resume(h, was_paused);
            }
            WM_POWERBROADCAST
                if matches!(
                    w as u32,
                    PBT_APMSUSPEND
                        | PBT_APMRESUMEAUTOMATIC
                        | PBT_APMRESUMESUSPEND
                        | PBT_APMRESUMECRITICAL
                ) =>
            {
                self.events.suspended = w as u32 == PBT_APMSUSPEND;
                self.pause_or_resume(h, was_paused);
                return false;
            }
            WM_TIMER if w == CHECK_NETWORK => {
                if self.events.offline && !self.events.sleeping() && !self.demo {
                    PostMessageW(h, NETWORK, 0, 0);
                } else {
                    KillTimer(h, CHECK_NETWORK);
                }
            }
            WM_TIMER if w == DEBOUNCE || w == FALLBACK => {
                KillTimer(h, w);
                if !self.events.sleeping() && !self.demo {
                    if !self.events.watching {
                        self.events.watching = watch(h);
                        if !self.events.watching {
                            SetTimer(h, FALLBACK, 30_000, None);
                        }
                    }
                    self.rescan(h);
                    self.web.sync(h);
                    InvalidateRect(h, null(), 0);
                }
            }
            WM_TIMER if w == RECOVER => {
                KillTimer(h, w);
                if self.events.paused() {
                    return true;
                }
                if std::mem::take(&mut self.events.reconnect) {
                    self.monitor.reconnect(data::now());
                    self.notify(h, "网络已恢复 · 正在核对额度");
                }
                self.sync_widget(true);
                if !self.demo && !self.events.watching {
                    SetTimer(h, FALLBACK, 30_000, None);
                }
                if self.job.is_none() {
                    self.rescan(h);
                    // A login may have completed while asleep. Even if the
                    // account has no due work, finish its pending UI flow.
                    self.schedule(h, None, !self.login_complete);
                }
                self.arm_updates(h);
            }
            WM_TIMER if w == CHECK_UPDATE => self.arm_updates(h),
            WM_TIMER if w == QUOTA => {
                KillTimer(h, w);
                if !self.events.paused() && self.job.is_none() && !self.demo {
                    if data::now() >= self.monitor.deadline(&self.prefs).max(self.events.retry) {
                        self.schedule(h, None, true);
                    } else {
                        self.arm_schedule(h);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(name: &str) -> Vec<u8> {
        let mut v = vec![0; 8];
        let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        v.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        v.extend(bytes);
        v
    }
    #[test]
    fn only_auth_and_overflow_rescan() {
        assert!(!auth_changed(&record("state.sqlite")));
        assert!(!auth_changed(&record("auth.json.tmp")));
        assert!(auth_changed(&record("AUTH.JSON")));
        let mut b = record("temp");
        let n = b.len() as u32;
        b[..4].copy_from_slice(&n.to_le_bytes());
        b.extend(record("auth.json"));
        assert!(auth_changed(&b));
        assert!(auth_changed(&[]));
    }
    #[test]
    fn receives_atomic_rename_from_a_temporary_directory() {
        use std::fs;
        let folder =
            std::env::temp_dir().join(format!("ql-watch-{}-{}", std::process::id(), data::now()));
        fs::create_dir(&folder).unwrap();
        unsafe {
            let h = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            assert!(watch_path(h, &folder));
            let mut seen = false;
            let mut msg = zeroed();
            for _ in 0..20 {
                thread::sleep(std::time::Duration::from_millis(50));
                fs::write(folder.join("tmp"), b"{}").unwrap();
                fs::rename(folder.join("tmp"), folder.join("auth.json")).unwrap();
                thread::sleep(std::time::Duration::from_millis(50));
                if PeekMessageW(&mut msg, h, AUTH, AUTH, PM_REMOVE) != 0 {
                    seen = true;
                    break;
                }
            }
            DestroyWindow(h);
            fs::remove_file(folder.join("auth.json")).unwrap();
            let _ = fs::remove_dir(folder);
            assert!(seen, "file replacement did not reach the window");
        }
    }
    #[test]
    fn local_only_and_uncertain_network_hints_never_block_requests() {
        use windows_sys::Win32::Networking::WinSock::*;
        for level in [
            NetworkConnectivityLevelHintLocalAccess,
            NetworkConnectivityLevelHintUnknown,
            NetworkConnectivityLevelHintInternetAccess,
            NetworkConnectivityLevelHintHidden,
            NetworkConnectivityLevelHintConstrainedInternetAccess,
        ] {
            assert!(!offline(level, || panic!("unnecessary route check")));
        }
        assert!(!offline(NetworkConnectivityLevelHintNone, || Some(true)));
        assert!(!offline(NetworkConnectivityLevelHintNone, || None));
        assert!(offline(NetworkConnectivityLevelHintNone, || Some(false)));
    }
    #[test]
    fn independent_pause_reasons() {
        let mut e = Events::default();
        e.offline = offline(NetworkConnectivityLevelHintNone, || Some(false));
        e.locked = true;
        e.offline = offline(3, || Some(true));
        assert!(e.paused());
        e.locked = false;
        e.suspended = true;
        assert!(e.paused());
        e.suspended = false;
        assert!(!e.paused());
    }
}

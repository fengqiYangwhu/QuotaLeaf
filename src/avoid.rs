//! Ask Explorer for taskbar control bounds only. UI Automation can block on
//! a busy shell, so use an MTA worker and keep the last usable layout.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::{
    Foundation::HWND as Window,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::*,
};
pub const READY: u32 = WM_APP + 68;
pub const RECHECK: usize = 68;
static CHECKING: AtomicBool = AtomicBool::new(false);
static RESULT: Mutex<Option<(usize, Vec<(i32, i32)>)>> = Mutex::new(None);

unsafe fn buttons(task: usize) -> windows::core::Result<Vec<(i32, i32)>> {
    let api: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = api.ElementFromHandle(Window(task as _))?;
    let bar = root.CurrentBoundingRectangle()?;
    let cache = api.CreateCacheRequest()?;
    cache.AddProperty(UIA_ControlTypePropertyId)?;
    cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
    let all = root.FindAllBuildCache(TreeScope_Descendants, &api.CreateTrueCondition()?, &cache)?;
    let mut result = vec![];
    for i in 0..all.Length()?.min(1024) {
        let Ok(element) = all.GetElement(i) else {
            continue;
        };
        let Ok(kind) = element.CachedControlType() else {
            continue;
        };
        if ![
            UIA_ButtonControlTypeId,
            UIA_ListItemControlTypeId,
            UIA_SplitButtonControlTypeId,
            UIA_MenuItemControlTypeId,
            UIA_TabItemControlTypeId,
            UIA_CheckBoxControlTypeId,
            UIA_EditControlTypeId,
            UIA_TextControlTypeId,
        ]
        .contains(&kind)
        {
            continue;
        }
        let Ok(r) = element.CachedBoundingRectangle() else {
            continue;
        };
        if r.top >= bar.bottom
            || r.bottom <= bar.top
            || r.right <= r.left
            || r.left >= bar.right
            || r.right <= bar.left
            || r.right - r.left > (bar.right - bar.left) / 2
        {
            continue;
        }
        result.push((r.left, r.right));
    }
    result.sort_unstable();
    Ok(result)
}

#[derive(Default)]
pub struct Bounds {
    task: usize,
    occupied: Vec<(i32, i32)>,
    last: Option<Instant>,
    pub shell: u32,
}
impl Bounds {
    pub unsafe fn register(&mut self, h: HWND, on: bool) {
        if on {
            if RegisterShellHookWindow(h) != 0 {
                self.shell = RegisterWindowMessageW(wide("SHELLHOOK").as_ptr());
            }
            self.invalidate();
        } else {
            if self.shell != 0 {
                DeregisterShellHookWindow(h);
            }
            KillTimer(h, RECHECK);
            *self = Self::default();
        }
    }
    pub fn invalidate(&mut self) {
        self.last = None;
    }
    pub fn result(&mut self) {
        if let Some((task, v)) = RESULT.lock().unwrap().take() {
            if self.task == task {
                self.occupied = v;
            }
        }
    }
    pub unsafe fn areas(&mut self, h: HWND, bar: HWND) -> &[(i32, i32)] {
        let task = bar as usize;
        if task != self.task {
            self.task = task;
            self.occupied.clear();
            self.invalidate();
        }
        if self.last.is_none_or(|last| last.elapsed().as_secs() >= 45)
            && !CHECKING.swap(true, Ordering::AcqRel)
        {
            let target = h as usize;
            self.last = Some(Instant::now());
            if thread::Builder::new()
                .name("taskbar-bounds".into())
                .spawn(move || {
                    if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                        if let Ok(v) = buttons(task) {
                            *RESULT.lock().unwrap() = Some((task, v));
                        }
                        CoUninitialize();
                    }
                    CHECKING.store(false, Ordering::Release);
                    PostMessageW(target as HWND, READY, 0, 0);
                })
                .is_err()
            {
                CHECKING.store(false, Ordering::Release);
            }
        }
        &self.occupied
    }
}

// Pick the widest useful free run, then prefer the user's original offset.
// A narrower run scrolls by account. If even one cell will not fit, hide it.
pub fn fit(
    left: i32,
    right: i32,
    ideal: i32,
    cell: i32,
    count: usize,
    padding: i32,
    occupied: &[(i32, i32)],
) -> Option<(i32, usize)> {
    let mut best = None;
    let mut cursor = left;
    for (a, b) in occupied
        .iter()
        .copied()
        .chain([(right + padding, right + padding)])
    {
        if b <= left || a >= right && cursor >= right {
            continue;
        }
        let end = (a - padding).min(right);
        if end - cursor >= cell {
            let n = count.min(((end - cursor) / cell) as usize);
            let x = ideal.clamp(cursor, end - n as i32 * cell);
            let score = (n, -(ideal - x).abs(), x);
            if best.is_none_or(|item| score > item) {
                best = Some(score);
            }
        }
        cursor = cursor.max(b + padding);
        if cursor >= right {
            break;
        }
    }
    best.map(|(n, _, x)| (x, n))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoids_centered_icons_and_uses_empty_left_space() {
        assert_eq!(fit(0, 1680, 1500, 80, 2, 6, &[(700, 1650)]), Some((534, 2)));
        assert_eq!(
            fit(0, 1680, 1500, 80, 2, 6, &[(10, 200), (750, 1170)]),
            Some((1500, 2))
        );
        assert_eq!(
            fit(0, 1680, 1500, 80, 2, 6, &[(100, 1580)]),
            Some((1586, 1))
        );
        assert_eq!(fit(0, 1680, 1500, 80, 2, 6, &[(30, 1670)]), None);
        assert_eq!(
            fit(-1920, -300, -480, 90, 2, 6, &[(-1800, -1650)]),
            Some((-480, 2))
        );
    }
}

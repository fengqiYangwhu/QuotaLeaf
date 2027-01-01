//! Require a continuous dwell on the same icon or account, including warm opens.
use super::*;
use std::time::Duration;

const SAMPLE: u32 = 40;

#[derive(Clone, Copy, PartialEq)]
pub enum Origin {
    Tray,
    Overflow,
    Widget,
}

// Explorer can send a move after adding a hidden icon even if the pointer is
// on the desktop. S_FALSE describes the chevron, not the actual icon.
pub(super) unsafe fn in_overflow(pt: POINT) -> bool {
    let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
    let mut name = [0u16; 80];
    let n = GetClassNameW(root, name.as_mut_ptr(), name.len() as i32);
    matches!(
        String::from_utf16_lossy(&name[..n as usize]).as_str(),
        "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland"
    )
}

pub struct Hover {
    bounds: RECT,
    started: Instant,
    origin: Origin,
}

impl Hover {
    fn contains(&self, pt: POINT) -> bool {
        (self.bounds.left..self.bounds.right).contains(&pt.x)
            && (self.bounds.top..self.bounds.bottom).contains(&pt.y)
    }
    fn ready(&self, pt: POINT, now: Instant, dwell: u32) -> bool {
        self.contains(pt) && now.duration_since(self.started) >= Duration::from_millis(dwell.into())
    }
}

impl State {
    pub(super) unsafe fn cancel_hover(&mut self, h: HWND) {
        KillTimer(h, HOVER_TIMER);
        self.hover = None;
        if !self.shown {
            self.widget.focus = None;
        }
    }
    pub(super) unsafe fn tray_hover(&mut self, h: HWND) {
        if self.prefs.click_only || self.shown || self.modal {
            return;
        }
        let mut pt = zeroed();
        if GetCursorPos(&mut pt) == 0 {
            self.cancel_hover(h);
            return;
        }
        let mut id: NOTIFYICONIDENTIFIER = zeroed();
        id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
        id.hWnd = h;
        id.uID = 1;
        let mut rect = zeroed();
        let result = Shell_NotifyIconGetRect(&id, &mut rect);
        match result {
            0 if PtInRect(&rect, pt) != 0 => {}
            // Explorer reports S_FALSE for an overflow icon. An adjacent
            // icon must not count as continued hover over this one.
            1 if in_overflow(pt) => {
                rect = RECT {
                    left: pt.x - 5,
                    top: pt.y - 5,
                    right: pt.x + 6,
                    bottom: pt.y + 6,
                };
            }
            // Ignore unrelated shell notifications. The sampling timer
            // independently cancels an existing dwell when the cursor leaves.
            _ => return,
        }
        self.anchor = pt;
        self.widget.focus = None;
        self.begin_hover(
            h,
            rect,
            if result == 1 {
                Origin::Overflow
            } else {
                Origin::Tray
            },
        );
    }
    pub(super) unsafe fn begin_hover(&mut self, h: HWND, bounds: RECT, origin: Origin) {
        if self.prefs.click_only || self.modal {
            return;
        }
        if !self.shown
            && self
                .hover
                .as_ref()
                .is_some_and(|v| v.origin == origin && v.contains(self.anchor))
        {
            return;
        }
        self.hover = Some(Hover {
            bounds,
            origin,
            started: Instant::now(),
        });
        if self.shown {
            self.mini_page = 0;
            self.place(h);
            return;
        }
        if SetTimer(h, HOVER_TIMER, SAMPLE, None) == 0 {
            self.cancel_hover(h);
        }
    }
    pub(super) unsafe fn hover_tick(&mut self, h: HWND) {
        let Some(wait) = self.hover.as_ref() else {
            return;
        };
        let mut pt = zeroed();
        if self.shown {
            return;
        }
        if self.modal
            || self.prefs.click_only
            || GetCursorPos(&mut pt) == 0
            || !self.hover_contains(wait, pt)
        {
            self.cancel_hover(h);
        } else if wait.ready(pt, Instant::now(), self.prefs.dwell) {
            self.place(h);
        }
    }
    unsafe fn hover_contains(&self, wait: &Hover, pt: POINT) -> bool {
        wait.contains(pt)
            && match wait.origin {
                Origin::Tray => true,
                Origin::Overflow => in_overflow(pt),
                Origin::Widget => self.widget.contains(pt) && WindowFromPoint(pt) == self.widget.h,
            }
    }
    pub(super) unsafe fn still_hovering(&self) -> bool {
        let mut pt = zeroed();
        GetCursorPos(&mut pt) != 0
            && self
                .hover
                .as_ref()
                .is_some_and(|v| self.hover_contains(v, pt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dwell_rejects_quick_passes_and_adjacent_icons() {
        let started = Instant::now();
        let hover = Hover {
            started,
            origin: Origin::Tray,
            bounds: RECT {
                left: -28,
                top: 5,
                right: 0,
                bottom: 30,
            },
        };
        let inside = POINT { x: -1, y: 8 };
        for dwell in [200, 400, 600, 800] {
            assert!(!hover.ready(
                inside,
                started + Duration::from_millis(dwell - 1),
                dwell as u32
            ));
            assert!(hover.ready(inside, started + Duration::from_millis(dwell), dwell as u32));
        }
        assert!(!hover.ready(POINT { x: 0, y: 8 }, started + Duration::from_secs(1), 400));
        assert!(!hover.ready(
            POINT { x: -1, y: 30 },
            started + Duration::from_secs(1),
            400
        ));
    }
}

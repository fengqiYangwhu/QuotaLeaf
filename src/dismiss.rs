//! Only listen for mouse button presses while a click panel or menu is open.
//! No hooks, interception, persistent input history or keyboard registration.
use super::*;
use windows_sys::Win32::UI::Input::*;

impl State {
    pub(super) fn click_panel(&self) -> bool {
        self.shown && self.prefs.click_only && !self.pinned && !self.modal && !self.web.hold()
    }
    pub(super) unsafe fn listen_outside(&mut self, h: HWND, enable: bool) {
        if self.listening == enable {
            return;
        }
        let d = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if enable {
                RIDEV_INPUTSINK
            } else {
                RIDEV_REMOVE
            },
            hwndTarget: if enable { h } else { null_mut() },
        };
        if RegisterRawInputDevices(&d, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 {
            self.listening = enable;
        }
    }
    pub(super) unsafe fn outside_input(&mut self, h: HWND, raw: isize) {
        if !self.listening || !(self.click_panel() || self.popup.visible()) {
            return;
        }
        let mut data: RAWINPUT = zeroed();
        let mut len = size_of::<RAWINPUT>() as u32;
        if GetRawInputData(
            raw as _,
            RID_INPUT,
            (&mut data as *mut RAWINPUT).cast(),
            &mut len,
            size_of::<RAWINPUTHEADER>() as u32,
        ) == u32::MAX
            || data.header.dwType != RIM_TYPEMOUSE
        {
            return;
        }
        let mask =
            RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN;
        if (data.data.mouse.Anonymous.Anonymous.usButtonFlags as u32 & mask) == 0 {
            return;
        }
        let mut pt = zeroed();
        if GetCursorPos(&mut pt) == 0 {
            let pos = GetMessagePos();
            pt = POINT {
                x: pos as i16 as i32,
                y: (pos >> 16) as i16 as i32,
            };
        }
        self.dismiss_at(h, pt);
    }
    unsafe fn on_tray(&self, h: HWND, pt: POINT) -> bool {
        let mut id: NOTIFYICONIDENTIFIER = zeroed();
        id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
        id.hWnd = h;
        id.uID = 1;
        let mut rect = zeroed();
        if Shell_NotifyIconGetRect(&id, &mut rect) == 0 {
            return PtInRect(&rect, pt) != 0;
        }
        // On legacy overflow flyouts Explorer reports the chevron instead.
        hover::in_overflow(pt)
            && (pt.x - self.anchor.x).abs() < 22
            && (pt.y - self.anchor.y).abs() < 22
    }
    pub(super) unsafe fn dismiss_at(&mut self, h: HWND, pt: POINT) {
        if self.popup.visible() {
            if !self.popup.contains(pt) && !self.on_tray(h, pt) && !self.widget.contains(pt) {
                traymenu::close(self);
            }
            return;
        }
        if !self.click_panel() || self.widget.contains(pt) || self.on_tray(h, pt) {
            return;
        }
        let owner = self.web.owner(h);
        let mut r = zeroed();
        if IsWindowVisible(owner) != 0 && GetWindowRect(owner, &mut r) != 0 && PtInRect(&r, pt) != 0
        {
            return;
        }
        self.close(h);
    }
}

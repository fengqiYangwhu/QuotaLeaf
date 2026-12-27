use super::*;
use std::path::PathBuf;
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub unsafe fn choose(owner: HWND) -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    let title = wide("导入独立 Codex 登录文件");
    let filter = wide("Codex 账号 (*.json)\0*.json\0");
    let mut of: OPENFILENAMEW = zeroed();
    of.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    of.hwndOwner = owner;
    of.lpstrTitle = title.as_ptr();
    of.lpstrFile = path.as_mut_ptr();
    of.nMaxFile = path.len() as u32;
    of.lpstrFilter = filter.as_ptr();
    of.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    if GetOpenFileNameW(&mut of) == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &path[..path.iter().position(|x| *x == 0)?],
    )))
}

unsafe extern "system" fn input_proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_INITDIALOG => {
            SetWindowLongPtrW(h, GWLP_USERDATA, l);
            let edit = GetDlgItem(h, 101);
            SendMessageW(edit, 0x00c5, 32, 0); // EM_SETLIMITTEXT
            SetWindowTextW(edit, l as *const u16);
            SendMessageW(edit, 0x00b1, 0, -1); // EM_SETSEL
            return 1;
        }
        WM_COMMAND if matches!(w as u16, 1 | 2) => {
            if w as u16 == 1 {
                GetDlgItemTextW(h, 101, GetWindowLongPtrW(h, GWLP_USERDATA) as *mut u16, 64);
            }
            EndDialog(h, w as u16 as isize);
            return 1;
        }
        WM_CLOSE => {
            EndDialog(h, 2);
            return 1;
        }
        _ => {}
    }
    0
}
// Standard DLGTEMPLATE with an edit control. Tab, Enter, Esc and the IME are native.
pub unsafe fn alias(owner: HWND, provider: &str, initial: &str) -> Option<String> {
    let style = WS_POPUP
        | WS_CAPTION
        | WS_SYSMENU
        | DS_CENTER as u32
        | DS_SETFONT as u32
        | DS_MODALFRAME as u32;
    let mut t = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        4,
        0,
        0,
        223,
        87,
        0,
        0,
    ];
    t.extend(wide(&format!("{provider} · 账号别名")));
    t.push(10);
    t.extend(wide("Microsoft YaHei UI"));
    for (id, class, style, x, y, w, h, caption) in [
        (100, 0x82, 0, 10, 8, 205, 13, "输入备注，留空恢复默认名称"),
        (
            101,
            0x81,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            10,
            25,
            203,
            20,
            "",
        ),
        (1, 0x80, WS_TABSTOP | 1, 101, 55, 53, 21, "保存"),
        (2, 0x80, WS_TABSTOP, 160, 55, 53, 21, "取消"),
    ] {
        if t.len() % 2 == 1 {
            t.push(0)
        }
        let style = style | WS_CHILD | WS_VISIBLE;
        t.extend([
            style as u16,
            (style >> 16) as u16,
            0,
            0,
            x,
            y,
            w,
            h,
            id,
            0xffff,
            class,
        ]);
        t.extend(wide(caption));
        t.push(0)
    }
    let mut buf = [0u16; 64];
    for (dst, c) in buf.iter_mut().take(32).zip(initial.encode_utf16()) {
        *dst = c
    }
    let ok = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        t.as_ptr().cast(),
        owner,
        Some(input_proc),
        buf.as_mut_ptr() as isize,
    );
    if ok != 1 {
        return None;
    }
    Some(
        String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0)?])
            .trim()
            .to_owned(),
    )
}

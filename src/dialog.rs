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

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use valoclip_core::update;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn float(window: &Window, clickable: bool, hidden_from_capture: bool) {
    let Some(h) = handle(window) else { return };
    unsafe {
        let mut style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if !clickable {
            style |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, style as isize);
        if !clickable {
            SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
        }
        SetWindowDisplayAffinity(h, if hidden_from_capture { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

pub fn first(show: impl Fn() + Send + 'static, quit: impl Fn() + Send + 'static) -> bool {
    unsafe {
        let e = CreateEventW(std::ptr::null(), 0, 0, wide("ValoClipV2.Show").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(e);
            return false;
        }
        let q = CreateEventW(std::ptr::null(), 0, 0, wide("ValoClipV2.Quit").as_ptr()) as usize;
        let e = e as usize;
        std::thread::spawn(move || {
            while WaitForSingleObject(e as _, INFINITE) == 0 {
                show();
            }
        });
        std::thread::spawn(move || {
            if WaitForSingleObject(q as _, INFINITE) == 0 {
                quit();
            }
        });
    }
    true
}

pub fn autostart(on: bool) {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("ValoClip V2");
    let updater = update::installed_root().map(|r| r.join(update::UPDATER));
    let Some(exe) = updater.or_else(|| std::env::current_exe().ok()) else { return };
    let value = wide(&format!("\"{}\" --background", exe.display()));
    unsafe {
        if on {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                value.len() as u32 * 2,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

pub fn documents() -> PathBuf {
    let mut found = std::ptr::null_mut();
    let path = unsafe {
        let ok =
            SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut found) == 0;
        let path = ok.then(|| {
            let len = (0..).take_while(|n| *found.add(*n) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(found, len)))
        });
        CoTaskMemFree(found.cast());
        path
    };
    path.unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Documents"))
}

pub fn show_in_folder(file: &Path) {
    let _ = std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", file.display().to_string().replace('/', "\\")))
        .spawn();
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let mut free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide(&dir.to_string_lossy()).as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

pub fn copy_file(file: &Path) -> bool {
    const CF_HDROP: u32 = 15;
    let mut data: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    let name = file.to_string_lossy().replace('/', "\\");
    data.extend(name.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        let at = GlobalLock(mem);
        if at.is_null() || OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), at.cast(), data.len());
        GlobalUnlock(mem);
        EmptyClipboard();
        let ok = !SetClipboardData(CF_HDROP, mem).is_null();
        CloseClipboard();
        ok
    }
}

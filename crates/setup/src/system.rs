use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PCWSTR, h, w};

const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\";

fn trying() -> bool {
    std::env::var_os("VALOCLIP_ROOT").is_some()
}

fn entry() -> HSTRING {
    HSTRING::from(format!("{APPS}{}", if trying() { "ValoClip test" } else { "ValoClip" }))
}

fn shortcuts(root: &Path) -> Vec<PathBuf> {
    if trying() {
        return vec![root.join("ValoClip.lnk")];
    }
    [FOLDERID_Programs, FOLDERID_Desktop]
        .iter()
        .filter_map(|id| unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let dir = p.to_string().ok();
            CoTaskMemFree(Some(p.0.cast()));
            Some(PathBuf::from(dir?).join("ValoClip.lnk"))
        })
        .collect()
}

pub fn register(root: &Path, version: &str, first: bool) -> Result<()> {
    let exe = root.join(valoclip_core::update::UPDATER);
    unsafe {
        if first {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_path()))?;
            link.SetWorkingDirectory(&HSTRING::from(root))?;
            link.SetDescription(w!("Clips your Valorant matches"))?;
            let file: IPersistFile = link.cast()?;
            for s in shortcuts(root) {
                file.Save(&HSTRING::from(s.as_path()), true)?;
            }
        }
        let mut key = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, &entry(), &mut key).ok()?;
        let text = |name: PCWSTR, value: String| {
            let v: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            RegSetValueExW(key, name, None, REG_SZ, Some(&v)).ok()
        };
        let number = |name: PCWSTR, n: u32| RegSetValueExW(key, name, None, REG_DWORD, Some(&n.to_le_bytes())).ok();
        let done = text(w!("DisplayName"), "ValoClip".into())
            .and_then(|_| text(w!("DisplayVersion"), version.into()))
            .and_then(|_| text(w!("DisplayIcon"), exe.display().to_string()))
            .and_then(|_| text(w!("InstallLocation"), root.display().to_string()))
            .and_then(|_| text(w!("UninstallString"), format!("\"{}\" --uninstall", exe.display())))
            .and_then(|_| number(w!("NoModify"), 1))
            .and_then(|_| number(w!("NoRepair"), 1));
        let _ = RegCloseKey(key);
        Ok(done?)
    }
}

pub fn unregister(root: &Path) {
    for s in shortcuts(root) {
        let _ = std::fs::remove_file(s);
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &entry());
        if !trying() {
            let _ = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                w!("ValoClip V2"),
            );
        }
    }
}

fn signal(send: bool) -> bool {
    unsafe {
        let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, h!("ValoClipV2.Quit")) else { return false };
        if send {
            let _ = SetEvent(e);
        }
        let _ = CloseHandle(e);
    }
    true
}

pub fn app_is_running() -> bool {
    signal(false)
}

pub fn close_app() -> bool {
    let start = Instant::now();
    signal(true);
    while start.elapsed() < Duration::from_secs(15) {
        if !app_is_running() {
            std::thread::sleep(Duration::from_millis(300));
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

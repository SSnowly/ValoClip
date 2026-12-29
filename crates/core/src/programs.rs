use std::path::PathBuf;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

pub const VALORANT: &str = "VALORANT-Win64-Shipping.exe";
pub const OBS: &str = "obs64.exe";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

pub fn running() -> Vec<String> {
    let mut all = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            all.push(text(&e.szExeFile));
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    all
}

pub fn obs() -> Option<PathBuf> {
    let mut buf = [0u16; 512];
    let mut len = size_of_val(&buf) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\OBS Studio").as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    } == 0;
    let steam = r"C:\Program Files (x86)\Steam\steamapps\common\OBS Studio";
    [if found { text(&buf) } else { Default::default() }.as_str(), r"C:\Program Files\obs-studio", steam]
        .into_iter()
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join(r"bin\64bit").join(OBS))
        .find(|p| p.exists())
}

pub fn start_obs(hidden: bool) -> anyhow::Result<()> {
    let exe = obs().ok_or_else(|| anyhow::anyhow!("OBS isn't installed"))?;
    let dir = exe.parent().unwrap().to_owned();
    std::process::Command::new(exe).current_dir(dir).args(hidden.then_some("--minimize-to-tray")).spawn()?;
    Ok(())
}

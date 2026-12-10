use std::{path::Path, time::Duration};

use anyhow::Result;

use crate::database::Window;

#[cfg(windows)]
pub fn idle() -> Option<Duration> {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // Windows input ticks are 32-bit and wrap about every 49.7 days.
    unsafe {
        if GetLastInputInfo(&mut input) == 0 {
            return None;
        }
        let ticks = GetTickCount().wrapping_sub(input.dwTime);
        (ticks < i32::MAX as u32).then(|| Duration::from_millis(u64::from(ticks)))
    }
}

#[cfg(windows)]
pub fn foreground() -> Option<Window> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId},
    };

    let mut title = [0u16; 1024];
    let mut path = vec![0u16; 32_768];
    let mut size = path.len() as u32;
    let mut pid = 0;
    // All buffers remain alive and writable for the duration of the Win32 calls.
    let (count, has_image) = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let count = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let has_image = if process.is_null() {
            false
        } else {
            let result = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size);
            CloseHandle(process);
            result != 0
        };
        if GetForegroundWindow() != window {
            return None;
        }
        (count, has_image)
    };

    let title = String::from_utf16_lossy(&title[..count.max(0) as usize]);
    if title.trim().is_empty() {
        return None;
    }
    let app = if has_image {
        let path = String::from_utf16_lossy(&path[..size as usize]);
        Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_owned()
    } else {
        "Unknown".to_owned()
    };
    Some(Window { app, title })
}

#[cfg(windows)]
pub fn reveal(path: &Path) -> Result<()> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()?;
    Ok(())
}

#[cfg(windows)]
pub fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "Rajon Tracker".encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
pub fn idle() -> Option<Duration> {
    None
}
#[cfg(not(windows))]
pub fn foreground() -> Option<Window> {
    None
}
#[cfg(not(windows))]
pub fn reveal(path: &Path) -> Result<()> {
    std::process::Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}
#[cfg(not(windows))]
pub fn show_error(_: &str) {}

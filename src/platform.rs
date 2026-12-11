use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Result;

use crate::database::Window;

#[derive(Clone)]
pub struct IconSource {
    pub path: Option<PathBuf>,
    pub handle: usize,
    pub process: u32,
}

pub struct Foreground {
    pub window: Window,
    pub icon: IconSource,
}

#[cfg(windows)]
#[path = "platform_icons.rs"]
mod icons;
#[cfg(windows)]
pub use icons::{icon_worker, load_icon};

#[cfg(not(windows))]
pub fn icon_worker<T>(run: impl FnOnce() -> T) -> T {
    run()
}
#[cfg(not(windows))]
pub fn load_icon(_: &str, _: Option<&IconSource>) -> Option<Vec<u8>> {
    None
}

#[cfg(windows)]
pub fn reduce_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled: i32 = 1;
    // SystemParametersInfo writes a Windows BOOL into enabled.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        ) != 0
            && enabled == 0
    }
}
#[cfg(not(windows))]
pub fn reduce_motion() -> bool {
    false
}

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
pub fn foreground() -> Option<Foreground> {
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
    let (window, count, has_image) = unsafe {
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
        (window, count, has_image)
    };

    let title = String::from_utf16_lossy(&title[..count.max(0) as usize]);
    if title.trim().is_empty() {
        return None;
    }
    let path = has_image.then(|| {
        use std::os::windows::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_wide(&path[..size as usize]))
    });
    let app = path.as_ref().and_then(|path| path.file_stem()).map_or_else(
        || "Unknown".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    Some(Foreground {
        window: Window { app, title },
        icon: IconSource {
            path,
            handle: window as usize,
            process: pid,
        },
    })
}

#[cfg(windows)]
pub fn reveal(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    if !path.exists() {
        anyhow::bail!("The file or folder no longer exists: {}", path.display());
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // The arguments stay valid through the call. ShellExecuteW reports an error code <= 32.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as usize;
    if result <= 32 {
        anyhow::bail!(
            "Windows could not open {} (error {}).",
            path.display(),
            result
        );
    }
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
pub fn foreground() -> Option<Foreground> {
    None
}
#[cfg(not(windows))]
pub fn reveal(path: &Path) -> Result<()> {
    std::process::Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}
#[cfg(not(windows))]
pub fn show_error(_: &str) {}

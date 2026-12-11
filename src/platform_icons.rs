use std::{
    ffi::{c_void, OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    },
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        Registry::{
            RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ,
            RRF_RT_REG_SZ,
        },
    },
    UI::{
        Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON},
        WindowsAndMessaging::{
            CopyIcon, DestroyIcon, DrawIconEx, GetWindowThreadProcessId, SendMessageTimeoutW,
            DI_NORMAL, HICON, ICON_SMALL2, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_GETICON,
        },
    },
};

use super::IconSource;

const SIZE: i32 = 32;
const BYTES: usize = (SIZE * SIZE * 4) as usize;

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub fn icon_worker<T>(run: impl FnOnce() -> T) -> T {
    // SHGetFileInfo requires COM on its calling thread.
    let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // This guard is created and dropped on the icon worker thread.
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
    let _apartment = Apartment(initialized);
    run()
}

struct OwnedIcon(HICON);
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // Both acquisition paths either return an owned icon or copy the borrowed handle.
        unsafe {
            DestroyIcon(self.0);
        }
    }
}

pub fn load_icon(app: &str, source: Option<&IconSource>) -> Option<Vec<u8>> {
    let icon = source
        .and_then(window_icon)
        .or_else(|| {
            source
                .and_then(|src| src.path.as_deref())
                .and_then(shell_icon)
        })
        .or_else(|| installed_path(app).as_deref().and_then(shell_icon))?;
    raster_icon(&icon)
}

fn window_icon(source: &IconSource) -> Option<OwnedIcon> {
    let window = source.handle as HWND;
    let mut pid = 0;
    let mut borrowed = 0;
    // The process check defends against stale HWNDs. The foreign window gets 40 ms.
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        if pid != source.process
            || SendMessageTimeoutW(
                window,
                WM_GETICON,
                ICON_SMALL2 as usize,
                0,
                SMTO_BLOCK | SMTO_ABORTIFHUNG,
                40,
                &mut borrowed,
            ) == 0
            || borrowed == 0
        {
            return None;
        }
        let owned = CopyIcon(borrowed as HICON);
        (!owned.is_null()).then_some(OwnedIcon(owned))
    }
}

fn shell_icon(path: &Path) -> Option<OwnedIcon> {
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let path = wide(path.as_os_str());
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    // SHGFI_ICON intentionally asks for an owned handle to this installed resource.
    let found = unsafe {
        SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        )
    };
    if found != 0 && !info.hIcon.is_null() {
        Some(OwnedIcon(info.hIcon))
    } else {
        None
    }
}

fn installed_path(app: &str) -> Option<PathBuf> {
    let basename = app.to_ascii_lowercase();
    if basename.is_empty()
        || basename == "unknown"
        || !basename
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return None;
    }
    let executable = if basename.ends_with(".exe") {
        basename.clone()
    } else {
        format!("{basename}.exe")
    };
    if let Some(path) = app_paths_registry(&executable) {
        return Some(path);
    }
    let rooted = match basename.trim_end_matches(".exe") {
        "explorer" => [("WINDIR", "explorer.exe"), ("WINDIR", "explorer.exe")],
        "notepad" => [
            ("WINDIR", "System32/notepad.exe"),
            ("WINDIR", "notepad.exe"),
        ],
        "cmd" => [
            ("WINDIR", "System32/cmd.exe"),
            ("WINDIR", "System32/cmd.exe"),
        ],
        "powershell" => [
            ("WINDIR", "System32/WindowsPowerShell/v1.0/powershell.exe"),
            ("WINDIR", "System32/WindowsPowerShell/v1.0/powershell.exe"),
        ],
        "chrome" => [
            ("ProgramFiles", "Google/Chrome/Application/chrome.exe"),
            ("LOCALAPPDATA", "Google/Chrome/Application/chrome.exe"),
        ],
        "msedge" => [
            ("ProgramFiles(x86)", "Microsoft/Edge/Application/msedge.exe"),
            ("ProgramFiles", "Microsoft/Edge/Application/msedge.exe"),
        ],
        "code" => [
            ("LOCALAPPDATA", "Programs/Microsoft VS Code/Code.exe"),
            ("ProgramFiles", "Microsoft VS Code/Code.exe"),
        ],
        "chatgpt" => [
            ("LOCALAPPDATA", "Programs/ChatGPT/ChatGPT.exe"),
            ("ProgramFiles", "ChatGPT/ChatGPT.exe"),
        ],
        _ => return None,
    };
    rooted
        .into_iter()
        .filter_map(|(root, sub)| std::env::var_os(root).map(|base| PathBuf::from(base).join(sub)))
        .find(|p| p.is_file())
}

fn app_paths_registry(executable: &str) -> Option<PathBuf> {
    let key = wide(OsStr::new(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{executable}"
    )));
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut data = vec![0u16; 4096];
        let mut count = (data.len() * 2) as u32;
        // The flags allow Windows to expand REG_EXPAND_SZ values itself.
        let result = unsafe {
            RegGetValueW(
                hive,
                key.as_ptr(),
                null(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut count,
            )
        };
        if result == 0 {
            let len = data.iter().position(|&v| v == 0).unwrap_or(data.len());
            let path = PathBuf::from(OsString::from_wide(&data[..len]));
            if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(executable))
                && path.is_file()
            {
                return Some(path);
            }
        }
    }
    None
}

fn raster_icon(icon: &OwnedIcon) -> Option<Vec<u8>> {
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: SIZE,
        biHeight: -SIZE,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    // GDI DIB memory is valid until DeleteObject. Restore the prior selection before releasing it.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut data: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if bitmap.is_null() || data.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bitmap);
        let image = if previous.is_null() {
            None
        } else {
            // Render against both backgrounds. Color difference gives alpha even for legacy mask icons.
            let render = |background| {
                std::ptr::write_bytes(data.cast::<u8>(), background, BYTES);
                let ok = DrawIconEx(dc, 0, 0, icon.0, SIZE, SIZE, 0, null_mut(), DI_NORMAL);
                GdiFlush();
                (ok != 0).then(|| std::slice::from_raw_parts(data.cast::<u8>(), BYTES).to_vec())
            };
            let black = render(0);
            let white = render(255);
            SelectObject(dc, previous);
            black
                .zip(white)
                .map(|(black, white)| unblend(&black, &white))
        };
        DeleteObject(bitmap);
        DeleteDC(dc);
        image.filter(|rgba| rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0))
    }
}

fn unblend(black: &[u8], white: &[u8]) -> Vec<u8> {
    black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.as_chunks::<4>().0.iter())
        .flat_map(|(b, w)| {
            let uncovered = (0..3)
                .map(|i| u16::from(w[i].saturating_sub(b[i])))
                .sum::<u16>()
                / 3;
            let alpha = 255 - uncovered;
            let color = |i: usize| {
                (u16::from(b[i]) * 255 + alpha / 2)
                    .checked_div(alpha)
                    .unwrap_or(0)
                    .min(255) as u8
            };
            [color(2), color(1), color(0), alpha as u8]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_real_windows_icon_pixels() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_INFORMATION};

        // The Windows runner need not install Notepad. This shared system resource
        // exercises the same GDI conversion on both Server and desktop Windows.
        let rgba = icon_worker(|| {
            let shared = unsafe { LoadIconW(null_mut(), IDI_INFORMATION) };
            assert!(!shared.is_null(), "Windows information icon");
            let owned = unsafe { CopyIcon(shared) };
            assert!(!owned.is_null(), "owned native icon");
            raster_icon(&OwnedIcon(owned)).expect("Windows icon pixels")
        });
        assert_eq!(rgba.len(), BYTES);
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        assert!(icon_worker(|| load_icon("rajon-uninstalled-qa-fixture", None)).is_none());
    }
}

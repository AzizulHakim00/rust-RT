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
        let app = Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_owned();
        remember_app_path(&app, &path);
        app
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

#[cfg(windows)]
thread_local! {
    static APP_PATHS: std::cell::RefCell<std::collections::BTreeMap<String, String>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
    static APP_ICONS: std::cell::RefCell<
        std::collections::BTreeMap<String, Option<eframe::egui::TextureHandle>>
    > = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(windows)]
fn remember_app_path(app: &str, path: &str) {
    APP_PATHS.with(|paths| {
        let mut paths = paths.borrow_mut();
        let key = app.to_ascii_lowercase();
        if paths.get(&key).is_none_or(|old| old != path) {
            if paths.len() >= 256 {
                paths.clear();
                APP_ICONS.with(|icons| icons.borrow_mut().clear());
            }
            paths.insert(key.clone(), path.to_owned());
            APP_ICONS.with(|icons| icons.borrow_mut().remove(&key));
        }
    });
}

#[cfg(windows)]
pub fn icon_texture(ctx: &eframe::egui::Context, app: &str) -> Option<eframe::egui::TextureId> {
    let key = app.to_ascii_lowercase();
    let path = APP_PATHS.with(|paths| paths.borrow().get(&key).cloned())?;
    APP_ICONS.with(|icons| {
        let mut icons = icons.borrow_mut();
        icons
            .entry(key)
            .or_insert_with(|| {
                extract_icon(&path).map(|image| {
                    ctx.load_texture(format!("app-icon-{app}"), image, eframe::egui::TextureOptions::LINEAR)
                })
            })
            .as_ref()
            .map(eframe::egui::TextureHandle::id)
    })
}

#[cfg(windows)]
fn extract_icon(path: &str) -> Option<eframe::egui::ColorImage> {
    use windows_sys::Win32::{
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject,
            BITMAPINFO, BI_RGB, DIB_RGB_COLORS,
        },
        UI::{
            Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON},
            WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL},
        },
    };
    const SIZE: usize = 32;
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // The icon and GDI resources are temporary. The returned image owns its pixels.
    unsafe {
        let mut file: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut file,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        ) == 0
            || file.hIcon.is_null()
        {
            return None;
        }
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            DestroyIcon(file.hIcon);
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = SIZE as i32;
        info.bmiHeader.biHeight = -(SIZE as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut pixels = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut pixels,
            std::ptr::null_mut(),
            0,
        );
        let image = if bitmap.is_null() || pixels.is_null() {
            None
        } else {
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                None
            } else {
                std::ptr::write_bytes(pixels.cast::<u8>(), 0, SIZE * SIZE * 4);
                let drawn = DrawIconEx(
                    dc,
                    0,
                    0,
                    file.hIcon,
                    SIZE as i32,
                    SIZE as i32,
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                );
                let image = if drawn != 0 {
                    let bgra = std::slice::from_raw_parts(pixels.cast::<u8>(), SIZE * SIZE * 4);
                    let has_alpha = bgra.chunks_exact(4).any(|pixel| pixel[3] != 0);
                    let mut rgba = Vec::with_capacity(bgra.len());
                    for pixel in bgra.chunks_exact(4) {
                        let alpha = if has_alpha {
                            pixel[3]
                        } else if pixel[..3].iter().any(|&channel| channel != 0) {
                            255
                        } else {
                            0
                        };
                        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], alpha]);
                    }
                    Some(eframe::egui::ColorImage::from_rgba_premultiplied(
                        [SIZE, SIZE],
                        &rgba,
                    ))
                } else {
                    None
                };
                SelectObject(dc, previous);
                image
            }
        };
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        DestroyIcon(file.hIcon);
        image
    }
}

#[cfg(not(windows))]
pub fn icon_texture(_: &eframe::egui::Context, _: &str) -> Option<eframe::egui::TextureId> {
    None
}

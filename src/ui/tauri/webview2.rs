//! Проверка установленного Evergreen WebView2 Runtime до создания Tauri.
//! Agent и legacy Controller не вызывают эту функцию и не требуют WebView2.

/// Возвращает версию установленного WebView2 Runtime либо `None`.
pub fn installed_version() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Registry::{
            RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
            KEY_READ, REG_SZ,
        };
        const CLIENTS: &str =
            r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let widened = |value: &str| -> Vec<u16> {
            value.encode_utf16().chain(std::iter::once(0)).collect()
        };
        let read = |root: HKEY, path: &str| -> Option<String> {
            let path = widened(path);
            let mut key = HKEY::default();
            let opened = unsafe {
                RegOpenKeyExW(root, windows::core::PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key)
            };
            if opened.is_err() {
                return None;
            }
            let value_name = widened("pv");
            let mut kind = REG_SZ;
            let mut bytes = [0u8; 256];
            let mut size = bytes.len() as u32;
            let queried = unsafe {
                RegQueryValueExW(
                    key,
                    windows::core::PCWSTR(value_name.as_ptr()),
                    None,
                    Some(&mut kind),
                    Some(bytes.as_mut_ptr()),
                    Some(&mut size),
                )
            };
            let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(key) };
            if queried.is_err() || size <= 2 {
                return None;
            }
            let units: Vec<u16> = bytes[..size as usize]
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|unit| *unit != 0)
                .collect();
            let version = String::from_utf16_lossy(&units);
            if version.is_empty() || version == "0.0.0.0" {
                None
            } else {
                Some(version)
            }
        };
        read(HKEY_CURRENT_USER, CLIENTS)
            .or_else(|| read(HKEY_LOCAL_MACHINE, CLIENTS))
            .or_else(|| {
                read(
                    HKEY_LOCAL_MACHINE,
                    &format!(r"Software\WOW6432Node\Microsoft\EdgeUpdate\Clients\{{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}}"),
                )
            })
    }
    #[cfg(not(windows))]
    {
        None
    }
}



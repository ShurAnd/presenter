//! Защищённое хранение пароля Vinteo: DPAPI Windows в контексте текущего пользователя
//! (`CryptProtectData`/`CryptUnprotectData`). В `vinteo_settings.json` лежит только
//! base64-blob, который бессмысленно уносить на другой компьютер или читать без входа
//! этого пользователя. Расшифрованный секрет живёт только в памяти исполнителя и
//! нигде не журналируется.

use base64::Engine as _;

/// Зашифровать секрет текущего пользователя (base64 DPAPI-blob).
pub(crate) fn protect(secret: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
        let bytes = secret.as_bytes().to_vec();
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        unsafe {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| format!("DPAPI: {e}"))?;
            let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            // Буфер DPAPI обязан освобождаться LocalFree.
            let _ = LocalFree(HLOCAL(out.pbData as *mut core::ffi::c_void));
            Ok(base64::engine::general_purpose::STANDARD.encode(&data))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = secret;
        Err("сохранение пароля поддерживается только на Windows".into())
    }
}

/// Расшифровать DPAPI-blob обратно в секрет.
pub(crate) fn unprotect(blob: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
        let compact: Vec<u8> = blob.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let data = base64::engine::general_purpose::STANDARD
            .decode(compact)
            .map_err(|_| "повреждённый DPAPI-blob".to_string())?;
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        unsafe {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| format!("DPAPI: {e}"))?;
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(HLOCAL(out.pbData as *mut core::ffi::c_void));
            String::from_utf8(bytes).map_err(|_| "пароль сохранён в другой кодировке".into())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = blob;
        Err("сохранённый пароль доступен только на Windows".into())
    }
}

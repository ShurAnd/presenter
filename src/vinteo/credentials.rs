//! Защищённое хранение пароля Vinteo: DPAPI Windows в контексте текущего пользователя
//! (`CryptProtectData`/`CryptUnprotectData`). В `vinteo_settings.json` лежит только
//! base64-blob, который бессмысленно уносить на другой компьютер или читать без входа
//! этого пользователя. Расшифрованный секрет живёт только в памяти исполнителя и
//! нигде не журналируется.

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
            Ok(b64(&data))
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
        let data = unb64(blob)?;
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

/// base64 без внешних крейтов (алфавит стандартный, без переносов).
fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn unb64(s: &str) -> Result<Vec<u8>, String> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let s: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    let mut pad = 0;
    for &b in &s {
        if b == b'=' {
            pad += 1;
            continue;
        }
        let v = T.iter().position(|&t| t == b).ok_or("повреждённый DPAPI-blob")? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    if pad > 2 {
        return Err("повреждённый DPAPI-blob".into());
    }
    Ok(out)
}

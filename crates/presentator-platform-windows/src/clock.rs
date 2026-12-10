use presentator_core::{Clock, LocalTime};

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> LocalTime {
        local_time()
    }
}

/// Локальное время Windows. Не-Windows fallback предназначен только для сборки
/// нейтральных библиотек и отладки: он возвращает UTC, а не локальный часовой пояс.
pub fn local_time() -> LocalTime {
    #[cfg(windows)]
    unsafe {
        let t = windows::Win32::System::SystemInformation::GetLocalTime();
        LocalTime {
            h: t.wHour as u32,
            m: t.wMinute as u32,
            s: t.wSecond as u32,
            day: t.wDay as u32,
            month: t.wMonth as u32,
            year: t.wYear as u32,
            dow: t.wDayOfWeek as u32,
            ms: t.wMilliseconds as u32,
        }
    }
    #[cfg(not(windows))]
    {
        let d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let secs = d.as_secs();
        let days = secs / 86400;
        let (year, month, day) = civil_from_days(days as i64);
        LocalTime {
            h: (secs / 3600 % 24) as u32,
            m: (secs / 60 % 60) as u32,
            s: (secs % 60) as u32,
            day,
            month,
            year,
            dow: ((days + 4) % 7) as u32,
            ms: d.subsec_millis(),
        }
    }
}

#[cfg(not(windows))]
fn civil_from_days(z: i64) -> (u32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y as u32, m as u32, d as u32)
}

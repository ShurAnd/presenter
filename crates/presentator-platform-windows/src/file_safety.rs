use std::path::Path;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsFileSafety;

impl presentator_storage::ports::FileSafety for WindowsFileSafety {
    fn is_plain_dir(&self, path: &Path) -> bool {
        is_plain_dir(path)
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        free_space(path)
    }
}

pub fn is_plain_dir(path: &Path) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else { return false };
    if !metadata.file_type().is_dir() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt as _;
        if metadata.file_type().is_symlink_dir() {
            return false;
        }
    }
    true
}

/// Свободное место Windows. На других ОС adapter пока не реализован: как и
/// прежний Fleet fallback, возвращает `None`, а не выдуманную ёмкость.
pub fn free_space(path: &Path) -> Option<u64> {
    imp::free_space(path)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;

    pub fn free_space(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        unsafe {
            if GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                Some(free)
            } else {
                None
            }
        }
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn free_space(_: &Path) -> Option<u64> {
        None
    }
}

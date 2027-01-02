use crate::models::DriveInfo;
use std::path::Path;

#[cfg(windows)]
pub fn enumerate_drives() -> Vec<DriveInfo> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();

    for i in 0..26u8 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let ch = (b'A' + i) as char;
        let root = format!("{ch}:\\");
        let wide_root: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();

        let dtype = unsafe { GetDriveTypeW(wide_root.as_ptr()) };
        if dtype != DRIVE_FIXED && dtype != DRIVE_REMOVABLE {
            continue;
        }

        let mut name_buf = [0u16; 260];
        let mut serial = 0u32;
        let mut max_comp = 0u32;
        let mut flags = 0u32;
        let ok = unsafe {
            GetVolumeInformationW(
                wide_root.as_ptr(),
                name_buf.as_mut_ptr(),
                name_buf.len() as u32,
                &mut serial,
                &mut max_comp,
                &mut flags,
                std::ptr::null_mut(),
                0,
            )
        };
        let label = if ok != 0 {
            let len = name_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(name_buf.len());
            String::from_utf16_lossy(&name_buf[..len])
        } else {
            String::new()
        };

        let mut free_avail = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(
                wide_root.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if space_ok == 0 {
            total_bytes = 0;
            free_avail = 0;
        }

        if total_bytes == 0 && dtype == DRIVE_REMOVABLE {
            continue;
        }

        drives.push(DriveInfo {
            letter: format!("{ch}:"),
            root,
            label: if label.is_empty() {
                "Local Disk".to_string()
            } else {
                label
            },
            total_bytes,
            free_bytes: free_avail,
            is_removable: dtype == DRIVE_REMOVABLE,
        });
    }

    drives
}

#[cfg(not(windows))]
pub fn enumerate_drives() -> Vec<DriveInfo> {
    Vec::new()
}

pub fn drive_letter_of(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let s = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix(r"\\.\"))
        .unwrap_or(&raw);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        format!("{}:", (bytes[0] as char).to_ascii_uppercase())
    } else {
        "C:".to_string()
    }
}

pub fn drive_letter_of_str(path: &str) -> String {
    drive_letter_of(Path::new(path))
}

pub fn is_excluded_drive(drive_letter: &str, excluded: &[String]) -> bool {
    let upper = drive_letter
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_uppercase();
    let upper_colon = if upper.len() == 1 && upper.as_bytes()[0].is_ascii_alphabetic() {
        format!("{upper}:")
    } else {
        upper
    };
    excluded.iter().any(|e| {
        let mut norm = e.trim().trim_end_matches(['\\', '/']).to_ascii_uppercase();
        if norm.len() == 1 && norm.as_bytes()[0].is_ascii_alphabetic() {
            norm.push(':');
        }
        norm == upper_colon
    })
}

//! 路径与系统信息：文档目录、开机时间、文件夹选择对话框。

use std::{
    env,
    path::PathBuf,
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, FOLDERID_Documents, KF_FLAG_DEFAULT,
    SHBrowseForFolderW, SHGetKnownFolderPath, SHGetPathFromIDListW,
};

use crate::registry::wide;

/// 当前用户的"文档"目录（跟随系统重定向，比如 OneDrive）。
pub fn documents_dir() -> PathBuf {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None) {
            let mut len = 0usize;
            while *pwstr.0.add(len) != 0 {
                len += 1;
            }
            let path = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(
                pwstr.0, len,
            )));
            CoTaskMemFree(Some(pwstr.0 as *const _));
            if !path.as_os_str().is_empty() {
                return path;
            }
        }
    }

    let profile = env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Default".to_string());
    PathBuf::from(profile).join("Documents")
}

/// `SYSTEM_TIMEOFDAY_INFORMATION`（ntdll，没有在 windows-rs 里导出，手写一份）。
#[repr(C)]
struct SystemTimeOfDayInformation {
    boot_time: i64,
    current_time: i64,
    time_zone_bias: i64,
    time_zone_id: u32,
    reserved: u32,
}

const SYSTEM_TIMEOFDAY_INFORMATION_CLASS: u32 = 3;

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(
        information_class: u32,
        information: *mut core::ffi::c_void,
        information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

/// 本次开机的系统时间（Unix 秒），用来判断"改完名之后有没有重启过"。
///
/// 用 `NtQuerySystemInformation` 拿 `BootTime`：它不受睡眠/休眠影响。
/// （`GetTickCount64` 在睡眠期间不计时，用"现在 - 已运行时间"推算会漂移。）
pub fn system_boot_time() -> u64 {
    unsafe {
        let mut info: SystemTimeOfDayInformation = std::mem::zeroed();
        let status = NtQuerySystemInformation(
            SYSTEM_TIMEOFDAY_INFORMATION_CLASS,
            &mut info as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<SystemTimeOfDayInformation>() as u32,
            ptr::null_mut(),
        );
        if status >= 0 && info.boot_time > 0 {
            // FILETIME（1601 起，100ns 单位）→ Unix 秒
            let seconds = info.boot_time / 10_000_000 - 116_444_736_000;
            if seconds > 0 {
                return seconds as u64;
            }
        }
    }

    // 兜底：开机时间 = 现在 - 已运行时间
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let uptime = unsafe { GetTickCount64() } / 1000;
    now.saturating_sub(uptime)
}

/// 弹出"选择文件夹"对话框，返回选中的目录；用户取消时返回 `None`。
pub fn pick_folder(title: &str, owner: Option<HWND>) -> Option<PathBuf> {
    let title = wide(title);
    let mut display = [0u16; 260];

    let info = BROWSEINFOW {
        hwndOwner: owner.unwrap_or(HWND(ptr::null_mut())),
        pszDisplayName: PWSTR(display.as_mut_ptr()),
        lpszTitle: PCWSTR(title.as_ptr()),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };

    unsafe {
        // 对话框需要 COM 已初始化；主线程一般已经初始化过，这里兜一层。
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).0 == 0;

        let pidl = SHBrowseForFolderW(&info);
        let result = if pidl.is_null() {
            None
        } else {
            let mut buffer = [0u16; 260];
            let ok = SHGetPathFromIDListW(pidl, &mut buffer).as_bool();
            CoTaskMemFree(Some(pidl as *const _));
            if ok {
                let end = buffer
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(buffer.len());
                Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
            } else {
                None
            }
        };

        if initialized {
            CoUninitialize();
        }
        result
    }
}

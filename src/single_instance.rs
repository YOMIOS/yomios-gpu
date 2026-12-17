//! 单实例：默认不允许同时运行多个，重复点击只保留一个。
//!
//! 用命名互斥量判断（`Local\` 前缀 = 只在当前登录会话内生效）。
//! 发现已有实例时，把它的窗口叫到前面来，然后本进程直接退出。

use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_SHOW};

use crate::registry::wide;

const MUTEX_NAME: &str = r"Local\YomiOSGpuSingleInstance";
const WINDOW_TITLE: &str = "YOMIOS-显卡名称修改";

/// 互斥量句柄要一直留着（不关），进程退出时系统会自动释放。
/// 存成整数是因为 HANDLE 里面是裸指针，不能直接放进静态量。
static MUTEX: OnceLock<isize> = OnceLock::new();

/// 尝试占用单实例锁。返回 `false` 表示已经有一个实例在跑。
pub fn acquire() -> bool {
    let name = wide(MUTEX_NAME);
    unsafe {
        match CreateMutexW(None, true, PCWSTR(name.as_ptr())) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    return false;
                }
                let _ = MUTEX.set(handle.0 as isize);
                true
            }
            // 互斥量创建不了就不拦着用户用。
            Err(_) => true,
        }
    }
}

/// 把已经在跑的实例窗口叫到前面来。
pub fn activate_existing() {
    let title = wide(WINDOW_TITLE);
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(std::ptr::null()), PCWSTR(title.as_ptr())) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

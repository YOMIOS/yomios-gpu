//! 系统托盘图标。
//!
//! GPUI 本身不带托盘，所以这里单独开一个线程：建一个隐藏窗口、挂上
//! Shell_NotifyIcon 图标、跑自己的消息循环。主窗口的显示/隐藏直接用
//! Win32 句柄完成，不需要跨线程回调 GPUI。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
    LoadImageW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOW, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE,
};

use crate::registry::wide;

/// 主窗口句柄（由 app.rs 在创建窗口时写入）。
pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static ICON_ADDED: AtomicBool = AtomicBool::new(false);

const WM_TRAY: u32 = WM_APP + 1;
const WM_TRAY_ADD: u32 = WM_APP + 2;
const WM_TRAY_REMOVE: u32 = WM_APP + 3;

const ID_SHOW: usize = 1;
const ID_QUIT: usize = 2;
const TRAY_UID: u32 = 1;

fn to_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// 启动托盘线程。
pub fn spawn() {
    let _ = std::thread::Builder::new()
        .name("tray".to_string())
        .spawn(|| unsafe { tray_main() });
}

/// 托盘线程是否已经在跑。
pub fn is_running() -> bool {
    TRAY_HWND.load(Ordering::SeqCst) != 0
}

/// 主窗口句柄（给对话框当父窗口用）。
pub fn main_window_handle() -> Option<HWND> {
    let raw = MAIN_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        None
    } else {
        Some(to_hwnd(raw))
    }
}

/// 显示/隐藏托盘图标（设置里切换"显示托盘图标"时调用）。
pub fn set_visible(visible: bool) {
    let raw = TRAY_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    let message = if visible { WM_TRAY_ADD } else { WM_TRAY_REMOVE };
    unsafe {
        let _ = PostMessageW(Some(to_hwnd(raw)), message, WPARAM(0), LPARAM(0));
    }
}

/// 显示并激活主窗口。
pub fn show_main_window() {
    let raw = MAIN_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    unsafe {
        let hwnd = to_hwnd(raw);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// 隐藏主窗口（最小化到托盘）。
pub fn hide_main_window() {
    let raw = MAIN_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindow(to_hwnd(raw), SW_HIDE);
    }
}

unsafe fn load_icon() -> HICON {
    // 优先用 build.rs 嵌进 exe 的图标资源（ID = 1）。
    if let Ok(module) = GetModuleHandleW(None) {
        if let Ok(handle) = LoadImageW(
            Some(module.into()),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        ) {
            return HICON(handle.0);
        }
    }
    if let Ok(handle) = LoadImageW(
        None,
        IDI_APPLICATION,
        IMAGE_ICON,
        0,
        0,
        LR_DEFAULTSIZE | LR_SHARED,
    ) {
        return HICON(handle.0);
    }
    HICON(std::ptr::null_mut())
}

unsafe fn add_icon(hwnd: HWND) {
    if ICON_ADDED.load(Ordering::SeqCst) {
        return;
    }
    let tip = wide("YOMIOS-显卡名称修改");
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: load_icon(),
        ..Default::default()
    };
    let len = tip.len().min(data.szTip.len());
    data.szTip[..len].copy_from_slice(&tip[..len]);

    if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
        ICON_ADDED.store(true, Ordering::SeqCst);
    }
}

unsafe fn remove_icon(hwnd: HWND) {
    if !ICON_ADDED.load(Ordering::SeqCst) {
        return;
    }
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    ICON_ADDED.store(false, Ordering::SeqCst);
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let show_text = wide("显示主界面");
    let quit_text = wide("退出");
    let _ = AppendMenuW(menu, MF_STRING, ID_SHOW, PCWSTR(show_text.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, PCWSTR(quit_text.as_ptr()));

    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    // 先把窗口置前，否则菜单点完不会自动消失。
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None);
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main_window(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                ID_SHOW => show_main_window(),
                ID_QUIT => {
                    remove_icon(hwnd);
                    std::process::exit(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY_ADD => {
            add_icon(hwnd);
            LRESULT(0)
        }
        WM_TRAY_REMOVE => {
            remove_icon(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_icon(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn tray_main() {
    let Ok(module) = GetModuleHandleW(None) else {
        return;
    };

    let class_name = wide("YomiOSGpuTrayClass");
    let class = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: module.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    RegisterClassW(&class);

    let window_name = wide("YOMIOS-显卡名称修改");
    // 样式为 0：没有 WS_VISIBLE，窗口始终隐藏，只用来收托盘消息。
    let Ok(hwnd) = CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        PCWSTR(class_name.as_ptr()),
        PCWSTR(window_name.as_ptr()),
        WINDOW_STYLE::default(),
        0,
        0,
        0,
        0,
        None,
        None,
        Some(module.into()),
        None,
    ) else {
        return;
    };

    TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    add_icon(hwnd);

    let mut message = MSG::default();
    while GetMessageW(&mut message, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

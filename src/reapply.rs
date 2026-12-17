//! 登录时自动重新应用名称。
//!
//! 实测**重启后驱动会把 `DriverDesc` 等值写回原样**，所以改名必须在每次登录后
//! 重新写一遍。这里注册一个"登录时运行、最高权限"的计划任务来执行
//! `yomios-gpu.exe --reapply`：不会弹 UAC，也不需要主界面参与。
//!
//! 任务在改名成功时注册（那时已经是管理员），恢复默认名称时删除。

use std::os::windows::process::CommandExt;
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::settings::exe_path;

/// 计划任务名字。
pub const TASK_NAME: &str = "YomiOSGpuReapply";

/// `CREATE_NO_WINDOW`：GUI 程序里起 schtasks 会闪一下黑色控制台窗口，这里统一关掉。
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 不弹控制台窗口的 schtasks。
fn schtasks() -> Command {
    let mut command = Command::new("schtasks");
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// 注册（或更新）"登录时自动重新应用"的计划任务。**需要管理员权限**。
pub fn ensure_task() -> Result<()> {
    let command = format!("\"{}\" --reapply", exe_path().display());
    let output = schtasks()
        .args([
            "/Create",
            "/F",
            "/TN",
            TASK_NAME,
            "/TR",
            &command,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/IT",
        ])
        .output()
        .context("无法调用 schtasks.exe")?;

    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        bail!("注册计划任务失败：{message}");
    }
    Ok(())
}

/// 删除计划任务（任务本来就不存在也不算失败）。**需要管理员权限**。
pub fn remove_task() {
    let _ = schtasks()
        .args(["/Delete", "/F", "/TN", TASK_NAME])
        .output();
}

/// 计划任务是否已经注册（只读查询，不需要管理员）。
pub fn task_exists() -> bool {
    schtasks()
        .args(["/Query", "/TN", TASK_NAME])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

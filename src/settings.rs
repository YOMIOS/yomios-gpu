//! 界面设置（开机自启 / 静默启动 / 托盘图标）与开机自启注册表项。

use std::{env, fs, path::PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::registry::{Key, RegValue};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "YomiOSGpu";

/// 点窗口关闭按钮时的行为。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseAction {
    /// 每次询问（默认）。
    #[default]
    Ask,
    /// 直接关闭程序。
    Quit,
    /// 最小化到托盘继续运行。
    MinimizeToTray,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// 开机自动启动。
    pub auto_start: bool,
    /// 自启时不弹主窗口，只驻留托盘。
    pub silent_start: bool,
    /// 显示托盘图标。
    pub show_tray: bool,
    /// 是否允许多开（默认不允许：重复点击只会有一个程序在运行）。
    #[serde(default)]
    pub allow_multiple: bool,
    /// 关闭窗口时的行为。
    #[serde(default)]
    pub close_action: CloseAction,
    /// 自定义备份目录；`None` 表示用默认位置（文档目录下的 YomiOSGpu）。
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// 已经改名但还没重启。
    #[serde(default)]
    pub pending_restart: bool,
    /// 用户点过"我知道了"（提示已关，但改名未重启的事实仍然保留）。
    #[serde(default)]
    pub restart_dismissed: bool,
    /// 改名那一刻的系统开机时间（Unix 秒），用来判断之后有没有重启过。
    #[serde(default)]
    pub pending_boot_time: u64,
    /// 启动时自动向 GitHub 检查新版本。
    #[serde(default = "default_true")]
    pub auto_check_update: bool,
    /// 用户点过"忽略"的版本号（这个版本不再提示）。
    #[serde(default)]
    pub ignored_update: String,
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_start: false,
            silent_start: true,
            show_tray: true,
            allow_multiple: false,
            close_action: CloseAction::Ask,
            backup_dir: None,
            pending_restart: false,
            restart_dismissed: false,
            pending_boot_time: 0,
            auto_check_update: true,
            ignored_update: String::new(),
        }
    }
}

/// 设置文件：`%APPDATA%\YomiOSGpu\settings.json`。
pub fn settings_path() -> PathBuf {
    let base = env::var("APPDATA").unwrap_or_else(|_| r"C:\Users\Default\AppData\Roaming".into());
    PathBuf::from(base)
        .join("YomiOSGpu")
        .join("settings.json")
}

pub fn load() -> Settings {
    let text = fs::read_to_string(settings_path()).ok();
    let mut settings: Settings = text
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();

    // 旧版本设置迁移：以前是"关闭窗口时最小化到托盘"开关。
    if let Some(value) = text
        .as_deref()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
    {
        if value.get("close_action").is_none()
            && value.get("minimize_to_tray").and_then(|flag| flag.as_bool()) == Some(true)
        {
            settings.close_action = CloseAction::MinimizeToTray;
        }
    }

    // 以注册表里的实际状态为准，避免界面和真实自启项不一致。
    settings.auto_start = autostart_enabled();
    settings
}

pub fn save(settings: &Settings) -> Result<()> {
    let path = settings_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("创建目录 {dir:?} 失败"))?;
    }
    fs::write(&path, serde_json::to_string_pretty(settings)?)
        .with_context(|| format!("写入设置文件 {path:?} 失败"))?;
    Ok(())
}

/// 当前 exe 路径。
pub fn exe_path() -> PathBuf {
    env::current_exe().unwrap_or_default()
}

/// 默认备份目录：文档目录下的 `YomiOSGpu`。
pub fn default_backup_dir() -> PathBuf {
    crate::paths::documents_dir().join("YomiOSGpu")
}

/// 实际使用的备份目录：自定义优先，否则默认位置。
pub fn backup_dir(settings: &Settings) -> PathBuf {
    match settings.backup_dir.as_deref().map(str::trim) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => default_backup_dir(),
    }
}

/// 写入开机自启项的命令行。
pub fn autostart_command(settings: &Settings) -> String {
    let mut command = format!("\"{}\"", exe_path().display());
    if settings.silent_start {
        command.push_str(" --silent");
    }
    command
}

/// 开机自启是否已启用。
pub fn autostart_enabled() -> bool {
    Key::open(HKEY_CURRENT_USER, RUN_KEY, false)
        .and_then(|key| key.string_value(RUN_VALUE))
        .ok()
        .flatten()
        .is_some()
}

/// 打开/关闭开机自启（写 HKCU，不需要管理员）。
pub fn set_autostart(enable: bool, settings: &Settings) -> Result<()> {
    let key = Key::open(HKEY_CURRENT_USER, RUN_KEY, true)
        .context("打开开机自启注册表项失败")?;
    if enable {
        key.set_value(
            RUN_VALUE,
            &RegValue::from_string(&autostart_command(settings)),
        )?;
    } else {
        key.delete_value(RUN_VALUE)?;
    }
    Ok(())
}

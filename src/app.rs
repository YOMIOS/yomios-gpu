//! GPUI 主界面：显卡列表、改名、恢复默认、设置。

use std::{fs, sync::atomic::Ordering, time::Duration};

use gpui::{
    Anchor, App, AppContext, Bounds, Context, Entity, FontWeight, KeyBinding, ParentElement,
    QuitMode, Render, ScrollHandle, SharedString, Styled, TaskExt, TitlebarOptions, Window,
    WindowBounds, WindowOptions, anchored, deferred, div, point, prelude::*, px, rgb, rgba,
    size,
};
use gpui_platform::application;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::elevate::{self, Request, RequestMode};
use crate::gpu::{self, AdapterInfo, ApplyReport};
use crate::paths;
use crate::reapply;
use crate::settings::{self, CloseAction, Settings};
use crate::text_input::{
    Backspace, Copy, Cut, Delete, End, Home, Left, Paste, Right, SelectAll, SelectLeft,
    SelectRight, TextInput,
};
use crate::tray;
use crate::update::{self, UpdateInfo};

/// 品牌 → 系列 → 型号。型号只写型号部分，填进输入框时自动加上品牌前缀。
const BRANDS: &[(&str, &[(&str, &[&str])])] = &[
    (
        "NVIDIA",
        &[
            (
                "50 系列",
                &[
                    "GeForce RTX 5090",
                    "GeForce RTX 5080",
                    "GeForce RTX 5070 Ti",
                    "GeForce RTX 5070",
                    "GeForce RTX 5060 Ti",
                    "GeForce RTX 5060",
                ],
            ),
            (
                "40 系列",
                &[
                    "GeForce RTX 4090",
                    "GeForce RTX 4080 SUPER",
                    "GeForce RTX 4080",
                    "GeForce RTX 4070 Ti SUPER",
                    "GeForce RTX 4070 SUPER",
                    "GeForce RTX 4070 Ti",
                    "GeForce RTX 4070",
                    "GeForce RTX 4060 Ti",
                    "GeForce RTX 4060",
                ],
            ),
            (
                "30 系列",
                &[
                    "GeForce RTX 3090 Ti",
                    "GeForce RTX 3090",
                    "GeForce RTX 3080 Ti",
                    "GeForce RTX 3080",
                    "GeForce RTX 3070 Ti",
                    "GeForce RTX 3070",
                    "GeForce RTX 3060 Ti",
                    "GeForce RTX 3060",
                    "GeForce RTX 3050",
                ],
            ),
            (
                "20 系列",
                &[
                    "GeForce RTX 2080 Ti",
                    "GeForce RTX 2080 SUPER",
                    "GeForce RTX 2080",
                    "GeForce RTX 2070 SUPER",
                    "GeForce RTX 2070",
                    "GeForce RTX 2060 SUPER",
                    "GeForce RTX 2060",
                ],
            ),
            (
                "16 系列",
                &[
                    "GeForce GTX 1660 Ti",
                    "GeForce GTX 1660 SUPER",
                    "GeForce GTX 1660",
                    "GeForce GTX 1650 SUPER",
                    "GeForce GTX 1650",
                ],
            ),
            (
                "10 系列",
                &[
                    "GeForce GTX 1080 Ti",
                    "GeForce GTX 1080",
                    "GeForce GTX 1070 Ti",
                    "GeForce GTX 1070",
                    "GeForce GTX 1060 6GB",
                    "GeForce GTX 1050 Ti",
                ],
            ),
        ],
    ),
    (
        "AMD",
        &[
            (
                "RX 9000 系列",
                &[
                    "Radeon RX 9070 XT",
                    "Radeon RX 9070",
                    "Radeon RX 9060 XT",
                    "Radeon RX 9060",
                ],
            ),
            (
                "RX 7000 系列",
                &[
                    "Radeon RX 7900 XTX",
                    "Radeon RX 7900 XT",
                    "Radeon RX 7900 GRE",
                    "Radeon RX 7800 XT",
                    "Radeon RX 7700 XT",
                    "Radeon RX 7600 XT",
                    "Radeon RX 7600",
                ],
            ),
            (
                "RX 6000 系列",
                &[
                    "Radeon RX 6950 XT",
                    "Radeon RX 6900 XT",
                    "Radeon RX 6800 XT",
                    "Radeon RX 6800",
                    "Radeon RX 6750 XT",
                    "Radeon RX 6700 XT",
                    "Radeon RX 6650 XT",
                    "Radeon RX 6600 XT",
                    "Radeon RX 6600",
                    "Radeon RX 6500 XT",
                ],
            ),
            (
                "RX 5000 系列",
                &[
                    "Radeon RX 5700 XT",
                    "Radeon RX 5700",
                    "Radeon RX 5600 XT",
                    "Radeon RX 5500 XT",
                ],
            ),
            (
                "RX 500 系列",
                &[
                    "Radeon RX 590",
                    "Radeon RX 580",
                    "Radeon RX 570",
                    "Radeon RX 560",
                    "Radeon RX 550",
                ],
            ),
            (
                "RX 400 系列",
                &["Radeon RX 480", "Radeon RX 470", "Radeon RX 460"],
            ),
        ],
    ),
    (
        "Intel",
        &[
            ("Arc B 系列", &["Arc B580", "Arc B570"]),
            ("Arc A 系列", &["Arc A770", "Arc A750", "Arc A580", "Arc A380"]),
            (
                "核显",
                &[
                    "UHD Graphics 770",
                    "UHD Graphics 730",
                    "UHD Graphics 630",
                    "Iris Xe Graphics",
                    "Iris Xe MAX",
                ],
            ),
        ],
    ),
];

const BG: u32 = 0x14161c;
const CARD: u32 = 0x1c2029;
const CARD_HOVER: u32 = 0x222834;
const BORDER: u32 = 0x2a303c;
const TEXT: u32 = 0xe6e9ef;
const MUTED: u32 = 0x8b93a7;
const ACCENT: u32 = 0x387bf5;
const ACCENT_HOVER: u32 = 0x4c8bff;
const SUCCESS: u32 = 0x3fb950;
const WARN: u32 = 0xd29922;
const DANGER: u32 = 0xf85149;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Gpus,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Info,
    Success,
    Warn,
    Error,
}

struct Status {
    kind: StatusKind,
    text: String,
    steps: Vec<gpu::StepResult>,
}

/// 右下角的临时提示：5 秒后自动消失，也可以点 × 手动关。
struct Toast {
    text: String,
    kind: StatusKind,
    id: u64,
}

/// 后台读回来的一份显卡状态。
struct Snapshot {
    adapters: Result<Vec<AdapterInfo>, String>,
    dxgi: Vec<String>,
    can_write: bool,
    task_ready: bool,
}

/// 要在后台线程里执行的改名 / 恢复任务。
enum Job {
    Apply {
        index: String,
        name: String,
        keep_after_reboot: bool,
    },
    Restore,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingKey {
    AutoStart,
    SilentStart,
    ShowTray,
    AllowMultiple,
    AutoCheckUpdate,
}

impl SettingKey {
    fn get(self, settings: &Settings) -> bool {
        match self {
            SettingKey::AutoStart => settings.auto_start,
            SettingKey::SilentStart => settings.silent_start,
            SettingKey::ShowTray => settings.show_tray,
            SettingKey::AllowMultiple => settings.allow_multiple,
            SettingKey::AutoCheckUpdate => settings.auto_check_update,
        }
    }

    fn set(self, settings: &mut Settings, value: bool) {
        match self {
            SettingKey::AutoStart => settings.auto_start = value,
            SettingKey::SilentStart => settings.silent_start = value,
            SettingKey::ShowTray => settings.show_tray = value,
            SettingKey::AllowMultiple => settings.allow_multiple = value,
            SettingKey::AutoCheckUpdate => settings.auto_check_update = value,
        }
    }
}

pub struct AppView {
    tab: Tab,
    adapters: Vec<AdapterInfo>,
    dxgi: Vec<String>,
    selected: Option<usize>,
    name_input: Entity<TextInput>,
    settings: Settings,
    status: Option<Status>,
    busy: bool,
    pending_restart: bool,
    reboot_scheduled: bool,
    /// 显卡下拉框是否展开。
    dropdown_open: bool,
    /// 右下角临时提示。
    toast: Option<Toast>,
    toast_seq: u64,
    /// 型号预设：当前品牌 / 系列，以及两个下拉框是否展开。
    brand_index: usize,
    series_index: usize,
    brand_open: bool,
    series_open: bool,
    /// 点关闭按钮时的询问弹窗。
    close_dialog_open: bool,
    close_dialog_remember: bool,
    /// "登录时自动重新应用"的计划任务是否已注册。
    reapply_task_ready: bool,
    can_write: bool,
    scroll: ScrollHandle,
    /// 检查到的新版本（比当前新、且没被忽略时才提示）。
    update: Option<UpdateInfo>,
    update_checking: bool,
    /// 设置页「更多」是否展开（默认收起）。
    more_open: bool,
}

impl AppView {
    fn new(cx: &mut Context<Self>) -> Self {
        let settings = settings::load();
        let name_input = cx.new(|cx| TextInput::new(cx, "输入新的显卡名称，或点下面的预设"));
        let mut view = Self {
            tab: Tab::Gpus,
            adapters: Vec::new(),
            dxgi: Vec::new(),
            selected: None,
            name_input,
            settings,
            status: None,
            busy: false,
            pending_restart: false,
            reboot_scheduled: false,
            dropdown_open: false,
            toast: None,
            toast_seq: 0,
            brand_index: 0,
            series_index: 0,
            brand_open: false,
            series_open: false,
            close_dialog_open: false,
            close_dialog_remember: false,
            reapply_task_ready: false,
            can_write: gpu::can_write_registry(),
            scroll: ScrollHandle::new(),
            update: None,
            update_checking: false,
            more_open: false,
        };
        // 读显卡、查计划任务都放到后台线程做：窗口先画出来，不卡在"只有边框"的状态。
        view.reload(cx);
        view.restore_pending_restart();
        // 启动时顺手查一次新版本（没配置仓库就跳过；失败也不打扰）。
        if view.settings.auto_check_update && update::repo().is_some() {
            view.check_update(false, cx);
        }
        view
    }

    /// 后台读取显卡信息（枚举注册表、DXGI、探测权限、查询计划任务都挺慢，不能卡界面）。
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Snapshot {
                adapters: gpu::list_adapters().map_err(|err| err.to_string()),
                dxgi: gpu::dxgi_names(),
                can_write: gpu::can_write_registry(),
                task_ready: reapply::task_exists(),
            });
        });

        cx.spawn(async move |this, cx| {
            let Ok(snapshot) = rx.await else {
                return;
            };
            this.update(cx, |view, cx| view.apply_snapshot(snapshot, cx))
                .ok();
        })
        .detach();
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        match snapshot.adapters {
            Ok(adapters) => {
                self.adapters = adapters;
                if self.selected.is_none() && !self.adapters.is_empty() {
                    self.selected = Some(0);
                }
                // 显卡数量变了（比如换卡）：选中项越界就回到第一块。
                if self.selected.is_some_and(|index| index >= self.adapters.len()) {
                    self.selected = (!self.adapters.is_empty()).then_some(0);
                }
            }
            Err(err) => {
                self.status = Some(Status {
                    kind: StatusKind::Error,
                    text: format!("读取显卡列表失败：{err}"),
                    steps: Vec::new(),
                });
            }
        }
        self.dxgi = snapshot.dxgi;
        self.can_write = snapshot.can_write;
        self.reapply_task_ready = snapshot.task_ready;
        if self.adapters.is_empty() && self.status.is_none() {
            self.status = Some(Status {
                kind: StatusKind::Warn,
                text: "没有读到任何显示适配器，请确认显卡驱动已安装".to_string(),
                steps: Vec::new(),
            });
        }
        cx.notify();
    }

    /// 向 GitHub 查询最新 Release。
    ///
    /// 有新版本：页面下方出现提示卡片；没有新版本 / 连接失败：右下角小窗口提示
    ///（`manual = false` 的启动自动检查不弹任何提示）。没配置仓库地址时什么都不提示。
    fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_checking || update::repo().is_none() {
            return;
        }

        self.update_checking = true;
        if manual {
            self.show_toast(StatusKind::Info, "正在向 GitHub 检查更新…", cx);
        } else {
            cx.notify();
        }

        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(update::check());
        });

        cx.spawn(async move |this, cx| {
            let outcome = rx.await;
            this.update(cx, |view, cx| {
                view.update_checking = false;
                match outcome {
                    // 仓库还没发布任何 Release：当作没有新版本。
                    Ok(Ok(None)) => {
                        view.update = None;
                        if manual {
                            view.show_toast(
                                StatusKind::Success,
                                "GitHub 上还没有发布任何 Release",
                                cx,
                            );
                        }
                    }
                    Ok(Ok(Some(info))) => {
                        if info.newer && info.latest != view.settings.ignored_update {
                            // 有新版本：卡片会出现在页面下方。
                            view.update = Some(info);
                        } else {
                            view.update = None;
                            if manual {
                                view.show_toast(
                                    StatusKind::Success,
                                    format!("已是最新版本（v{}）", info.current),
                                    cx,
                                );
                            }
                        }
                    }
                    // 网络 / 接口失败：手动检查时提示出来。
                    Ok(Err(err)) => {
                        if manual {
                            view.show_toast(
                                StatusKind::Error,
                                format!("检查更新失败：{err:#}"),
                                cx,
                            );
                        }
                    }
                    Err(_) => {
                        if manual {
                            view.show_toast(StatusKind::Error, "检查更新失败：没有收到结果", cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 打开下载页（优先安装包直链）。
    fn open_update(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Err(err) = update::open_url(url) {
            self.set_status(StatusKind::Error, format!("打开链接失败：{err}"));
            cx.notify();
        }
    }

    /// 忽略当前提示的版本（之后不再提示这个版本）。
    fn ignore_update(&mut self, cx: &mut Context<Self>) {
        if let Some(info) = &self.update {
            self.settings.ignored_update = info.latest.clone();
            if let Err(err) = settings::save(&self.settings) {
                self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
            }
        }
        self.update = None;
        cx.notify();
    }

    fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = Some(Status {
            kind,
            text: text.into(),
            steps: Vec::new(),
        });
    }

    fn selected_adapter(&self) -> Option<&AdapterInfo> {
        self.selected.and_then(|index| self.adapters.get(index))
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        if let Some(adapter) = self.adapters.get(index) {
            let name = adapter.name.clone();
            self.name_input
                .update(cx, |input, cx| input.set_content(&name, window, cx));
        }
        cx.notify();
    }

    fn pick_preset(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input
            .update(cx, |input, cx| input.set_content(&name, window, cx));
        cx.notify();
    }

    /// `keep_after_reboot = true`：注册"登录时自动重新应用"的计划任务；
    /// `false`：只写注册表、不注册计划任务 —— 注册表里的名称会一直保留，
    /// 但重启后任务管理器等位置会显示原名称。
    fn start_apply(&mut self, keep_after_reboot: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(index) = self.selected_adapter().map(|adapter| adapter.index.clone()) else {
            self.show_toast(StatusKind::Warn, "请先选择一块显卡", cx);
            return;
        };
        let name = self.name_input.read(cx).content().trim().to_string();
        if name.is_empty() {
            self.show_toast(StatusKind::Warn, "请输入新的显卡名称", cx);
            return;
        }

        self.run_job(
            Job::Apply {
                index,
                name,
                keep_after_reboot,
            },
            "正在写入注册表…",
            cx,
        );
    }

    fn start_restore(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.run_job(Job::Restore, "正在恢复默认名称…", cx);
    }

    /// 改名 / 恢复都放到后台线程做：写注册表、枚举设备、调用 schtasks 都要花时间，
    /// 放在界面线程上会让按钮"点了没反应"。
    fn run_job(&mut self, job: Job, pending: &'static str, cx: &mut Context<Self>) {
        self.busy = true;
        self.set_status(StatusKind::Info, pending);
        cx.notify();

        let can_write = self.can_write;
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run_job_blocking(job, can_write));
        });

        cx.spawn(async move |this, cx| {
            let Ok(outcome) = rx.await else {
                return;
            };
            this.update(cx, |view, cx| {
                view.busy = false;
                match outcome {
                    Ok(report) => view.on_report(report, cx),
                    Err(message) => {
                        view.set_status(StatusKind::Error, message);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_report(&mut self, report: ApplyReport, cx: &mut Context<Self>) {
        // 重新读一遍显卡和计划任务状态（后台进行，不卡界面）。
        self.reload(cx);
        self.pending_restart = report.needs_restart;
        if report.needs_restart {
            // 记下来：关掉软件再打开也要继续提示，直到真的重启过。
            self.settings.pending_restart = true;
            self.settings.restart_dismissed = false;
            self.settings.pending_boot_time = paths::system_boot_time();
            if let Err(err) = settings::save(&self.settings) {
                self.set_status(StatusKind::Warn, format!("保存状态失败：{err}"));
            }
        }
        self.status = Some(Status {
            kind: if report.ok {
                StatusKind::Success
            } else {
                StatusKind::Error
            },
            text: report.message,
            steps: report.steps,
        });
        cx.notify();
    }

    /// 启动时读回"改过名但还没重启"；如果期间系统已经重启过，就认为已生效。
    fn restore_pending_restart(&mut self) {
        if !self.settings.pending_restart {
            return;
        }
        let boot = paths::system_boot_time();
        let same_boot = self.settings.pending_boot_time != 0
            && boot.abs_diff(self.settings.pending_boot_time) <= 120;
        if !same_boot {
            // 已经重启过：清掉"待重启"标记即可，不弹任何提示。
            self.settings.pending_restart = false;
            self.settings.restart_dismissed = false;
            self.settings.pending_boot_time = 0;
            let _ = settings::save(&self.settings);
        } else if self.settings.restart_dismissed {
            // 之前点过"我知道了"：这次用绿色卡片温和提醒，不再弹橙色警告。
            self.set_status(
                StatusKind::Success,
                "名称已修改但还没重启，重启后才会生效",
            );
        } else {
            self.pending_restart = true;
        }
    }

    /// "我知道了"：不再提示（下次改名会重新提示）。
    fn dismiss_restart(&mut self, cx: &mut Context<Self>) {
        self.pending_restart = false;
        self.reboot_scheduled = false;
        // 只记"提示已关"；改名未重启的事实保留，下次打开改用绿色卡片提示。
        self.settings.restart_dismissed = true;
        if let Err(err) = settings::save(&self.settings) {
            self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
        }
        cx.notify();
    }

    /// 弹出文件夹选择对话框，换备份目录。
    fn choose_backup_dir(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = paths::pick_folder("选择备份保存位置", tray::main_window_handle()) else {
            return;
        };
        self.set_backup_dir(Some(dir.to_string_lossy().to_string()), cx);
    }

    /// 备份目录改回默认（文档目录）。
    fn reset_backup_dir(&mut self, cx: &mut Context<Self>) {
        self.set_backup_dir(None, cx);
    }

    fn set_backup_dir(&mut self, dir: Option<String>, cx: &mut Context<Self>) {
        let old = gpu::backup_path();
        self.settings.backup_dir = dir;
        if let Err(err) = settings::save(&self.settings) {
            self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
            cx.notify();
            return;
        }
        let new = gpu::backup_path();

        let mut kind = StatusKind::Success;
        let mut message = "备份位置更改成功".to_string();
        // 已经有备份的话顺手搬过去，免得"恢复默认"找不到记录。
        if old != new && old.exists() && !new.exists() {
            if let Some(parent) = new.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match fs::copy(&old, &new) {
                Ok(_) => message.push_str("，已复制旧备份"),
                Err(_) => {
                    kind = StatusKind::Warn;
                    message = "备份位置已更改，但旧备份复制失败".to_string();
                }
            }
        }
        self.show_toast(kind, message, cx);
    }

    /// 右下角弹一条临时提示，5 秒后自动消失（也可点 × 手动关）。
    fn show_toast(&mut self, kind: StatusKind, text: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            id,
        });
        cx.notify();

        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            let _ = tx.send(());
        });
        cx.spawn(async move |this, cx| {
            let _ = rx.await;
            this.update(cx, |view, cx| {
                // 期间如果又弹了新的提示，就别把新的关掉
                if view.toast.as_ref().is_some_and(|toast| toast.id == id) {
                    view.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast = None;
        cx.notify();
    }

    /// 拦截窗口关闭请求。返回 true 表示允许直接关闭。
    fn handle_close_request(&mut self, cx: &mut Context<Self>) -> bool {
        // 没开托盘就没什么可缩小的，直接关。
        if !self.settings.show_tray {
            return true;
        }
        match self.settings.close_action {
            CloseAction::Quit => true,
            CloseAction::MinimizeToTray => {
                tray::hide_main_window();
                false
            }
            CloseAction::Ask => {
                self.close_dialog_open = true;
                self.close_dialog_remember = false;
                cx.notify();
                false
            }
        }
    }

    /// 关闭弹窗里的选择：quit = 关闭程序，否则最小化到托盘。
    fn close_dialog_choose(&mut self, quit: bool, cx: &mut Context<Self>) {
        if self.close_dialog_remember {
            self.settings.close_action = if quit {
                CloseAction::Quit
            } else {
                CloseAction::MinimizeToTray
            };
            if let Err(err) = settings::save(&self.settings) {
                self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
            }
        }
        self.close_dialog_open = false;
        self.close_dialog_remember = false;
        if quit {
            cx.quit();
        } else {
            tray::hide_main_window();
        }
        cx.notify();
    }

    fn close_dialog_cancel(&mut self, cx: &mut Context<Self>) {
        self.close_dialog_open = false;
        self.close_dialog_remember = false;
        cx.notify();
    }

    fn set_close_action(&mut self, action: CloseAction, cx: &mut Context<Self>) {
        self.settings.close_action = action;
        if let Err(err) = settings::save(&self.settings) {
            self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
        }
        cx.notify();
    }

    fn toggle(&mut self, key: SettingKey, cx: &mut Context<Self>) {
        let value = !key.get(&self.settings);
        key.set(&mut self.settings, value);

        let result = match key {
            SettingKey::AutoStart => settings::set_autostart(value, &self.settings),
            // 静默启动只影响自启命令行，自启已开时同步更新一次。
            SettingKey::SilentStart if self.settings.auto_start => {
                settings::set_autostart(true, &self.settings)
            }
            SettingKey::ShowTray => {
                // 启动时没开托盘的话，这里补一个线程；已经跑着就只切换图标。
                if !value {
                    tray::set_visible(false);
                } else if tray::is_running() {
                    tray::set_visible(true);
                } else {
                    tray::spawn();
                }
                Ok(())
            }
            _ => Ok(()),
        };

        if let Err(err) = result {
            self.set_status(StatusKind::Error, format!("设置失败：{err}"));
        }

        if let Err(err) = settings::save(&self.settings) {
            self.set_status(StatusKind::Error, format!("保存设置失败：{err}"));
        }
        cx.notify();
    }

    fn reboot_now(&mut self, cx: &mut Context<Self>) {
        match elevate::schedule_reboot(10) {
            Ok(()) => {
                self.reboot_scheduled = true;
                self.set_status(StatusKind::Info, "已计划 10 秒后重启");
            }
            Err(err) => self.set_status(StatusKind::Error, format!("计划重启失败：{err}")),
        }
        cx.notify();
    }

    fn cancel_reboot(&mut self, cx: &mut Context<Self>) {
        match elevate::cancel_reboot() {
            Ok(()) => {
                self.reboot_scheduled = false;
                self.set_status(StatusKind::Info, "已取消重启，名称修改仍然保留");
            }
            Err(err) => self.set_status(StatusKind::Error, format!("取消重启失败：{err}")),
        }
        cx.notify();
    }

    // ---------- 渲染 ----------

    fn badge(&self, text: impl Into<SharedString>, color: u32) -> gpui::Div {
        div()
            .px_2()
            .py_0p5()
            .rounded_md()
            .bg(rgb(color))
            .text_size(px(11.))
            .text_color(rgb(0x0d1016))
            .child(text.into())
    }

    /// 顶栏分三部分：左边标题，中间「显卡名称 / 设置」两个按钮，右边权限徽标。
    fn render_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (label, color) = if self.can_write {
            ("管理员（可直接写入）", SUCCESS)
        } else {
            ("普通权限（保存时提权）", WARN)
        };

        let tab_button = |id: &'static str,
                          label: &'static str,
                          tab: Tab,
                          cx: &mut Context<Self>| {
            let active = self.tab == tab;
            div()
                .id(id)
                .px_4()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(14.))
                .bg(if active { rgb(ACCENT) } else { rgb(CARD) })
                .text_color(if active { rgb(0xffffff) } else { rgb(TEXT) })
                .hover(move |style| {
                    style.bg(if active {
                        rgb(ACCENT_HOVER)
                    } else {
                        rgb(CARD_HOVER)
                    })
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.tab = tab;
                    // 切标签页时顺手收起所有下拉
                    view.dropdown_open = false;
                    view.brand_open = false;
                    view.series_open = false;
                    cx.notify();
                }))
                .child(label)
        };

        div()
            .flex()
            .items_center()
            .gap_4()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(rgb(BORDER))
            // 左：标题
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("YOMIOS-显卡名称修改"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child("读取 / 修改 / 恢复显示适配器名称"),
                    ),
            )
            // 中：标签页按钮
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(tab_button("tab-gpus", "显卡名称", Tab::Gpus, cx))
                    .child(tab_button("tab-settings", "设置", Tab::Settings, cx)),
            )
            // 右：权限徽标
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .child(self.badge(label, color)),
            )
    }

    /// 通用小下拉框（品牌 / 系列用）：触发器 + 浮层选项。
    fn render_simple_dropdown(
        id: &'static str,
        open: bool,
        current: String,
        options: Vec<(usize, String, bool)>,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static + Clone,
        on_select: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static + Clone,
    ) -> impl IntoElement {
        let panel = div()
            .flex()
            .flex_col()
            .w(px(220.))
            .py_1()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .shadow_lg()
            .children(options.into_iter().map(|(index, label, selected)| {
                let on_select = on_select.clone();
                div()
                    .id((id, index))
                    .px_3()
                    .py_2()
                    .bg(if selected { rgb(CARD_HOVER) } else { rgb(CARD) })
                    .hover(|style| style.bg(rgb(CARD_HOVER)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        on_select(view, index, window, cx);
                        // 阻止冒泡：否则会被触发器重新展开
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(div().text_size(px(14.)).child(label))
            }));

        div()
            .id(id)
            .flex_1()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(38.))
            .px_3()
            .bg(rgb(0x11141a))
            .border_1()
            .border_color(rgb(if open { ACCENT } else { BORDER }))
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(ACCENT)))
            .on_click(cx.listener(move |view, _, _, cx| {
                on_toggle(view, cx);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(div().text_size(px(14.)).child(current))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(if open { "▴" } else { "▾" }),
            )
            .when(open, |this| {
                this.child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .offset(point(px(0.), px(42.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(panel),
                    )
                    .priority(1),
                )
            })
    }

    /// 显卡下拉框：点开后在浮层里选，选中项的详细信息显示在下方。
    fn render_gpu_selector(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.dropdown_open;
        // 下拉框现在在卡片里：窗口宽度减去内容区与卡片的内边距，让浮层和触发器等宽。
        let panel_width = window.viewport_size().width - px(72.);

        let current = self
            .selected_adapter()
            .map(|adapter| adapter.name.clone())
            .unwrap_or_else(|| "请选择显卡".to_string());

        let panel = div()
            .flex()
            .flex_col()
            .w(panel_width)
            .py_1()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .shadow_lg()
            .children(self.adapters.iter().enumerate().map(|(index, adapter)| {
                let selected = self.selected == Some(index);
                div()
                    .id(("gpu-option", index))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .bg(if selected { rgb(CARD_HOVER) } else { rgb(CARD) })
                    .hover(|style| style.bg(rgb(CARD_HOVER)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.select(index, window, cx);
                        view.dropdown_open = false;
                        // 阻止冒泡到触发器，否则下拉会被重新打开
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(div().text_size(px(14.)).child(adapter.name.clone()))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .children(
                                adapter
                                    .modified
                                    .then(|| self.badge("已修改", WARN))
                                    .into_iter(),
                            ),
                    )
            }));

        div()
            .id("gpu-select")
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .w_full()
            .h(px(40.))
            .px_3()
            .bg(rgb(0x11141a))
            .border_1()
            .border_color(rgb(if open { ACCENT } else { BORDER }))
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(ACCENT)))
            .on_click(cx.listener(|view, _, _, cx| {
                view.dropdown_open = !view.dropdown_open;
                // 阻止冒泡到外层，否则刚展开就被"点任意处收起"关掉
                cx.stop_propagation();
                cx.notify();
            }))
            .child(div().text_size(px(14.)).child(current))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(if open { "▴" } else { "▾" }),
            )
            .when(open, |this| {
                this.child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .offset(point(px(0.), px(44.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(panel),
                    )
                    .priority(1),
                )
            })
    }

    /// 选中显卡的详细信息（只读展示）。不带卡片样式，和「当前显卡」放在同一个框里。
    fn render_adapter_detail(&self, adapter: &AdapterInfo) -> gpui::Div {
        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(adapter.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .children(
                                adapter
                                    .modified
                                    .then(|| self.badge("已修改", WARN))
                                    .into_iter(),
                            ),
                    ),
            );

        let mut meta = vec![format!("序号 {}", adapter.index)];
        if !adapter.provider.is_empty() {
            meta.push(adapter.provider.clone());
        }
        if !adapter.driver_version.is_empty() {
            meta.push(format!("驱动 {}", adapter.driver_version));
        }
        if !adapter.hardware_id.is_empty() {
            meta.push(adapter.hardware_id.clone());
        }
        card = card.child(
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTED))
                .child(meta.join("  ·  ")),
        );

        if let Some(original) = &adapter.original_name {
            if adapter.modified {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(WARN))
                        .child(format!("原始名称：{original}")),
                );
            }
            // 没注册计划任务：注册表里的名称会一直保留，但重启后任务管理器等位置会显示原名称。
            if !adapter.auto_reapply {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child("未注册计划任务：注册表名称会一直保留，但重启后任务管理器等位置会显示原名称"),
                );
            }
        }

        if let Some(instance) = &adapter.enum_instance {
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(format!("设备实例：{instance}")),
            );
        }

        if let Some(pnp_name) = adapter
            .enum_friendly_name
            .as_ref()
            .or(adapter.enum_device_desc.as_ref())
        {
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(format!("PnP 名称：{pnp_name}")),
            );
        }

        if let Some(adapter_string) = &adapter.adapter_string {
            if adapter_string != &adapter.name {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(format!("适配器字符串：{adapter_string}")),
                );
            }
        }

        // 重启后驱动可能把注册表写回原样：名字以我们写入的为准，这里如实说明现状。
        if adapter.reverted {
            let hint = if adapter.auto_reapply && self.reapply_task_ready {
                "重启后被驱动还原，登录时会自动重新应用"
            } else if adapter.auto_reapply {
                "重启后被驱动还原；再点一次「保存并应用（自动保持）」可重新应用，并开启以后自动重新应用"
            } else {
                "重启后被驱动还原；未注册计划任务，不会自动改回"
            };
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(WARN))
                    .child(format!("系统当前名称：{}（{hint}）", adapter.registry_name)),
            );
        }

        card
    }

    /// 有新版本时的提示卡片（放在页面最上面）。
    fn render_update_banner(&self, info: &UpdateInfo, cx: &mut Context<Self>) -> gpui::Div {
        let has_download = info.download_url.is_some();
        let url = info
            .download_url
            .clone()
            .unwrap_or_else(|| info.page_url.clone());

        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(0x16232f))
            .border_1()
            .border_color(rgb(ACCENT))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(ACCENT))
                    .child(format!(
                        "⬆ 发现新版本 v{}（当前 v{}）",
                        info.latest, info.current
                    )),
            );

        // 更新说明只放前几行，完整内容去发布页看。
        let notes = info.notes.trim();
        if !notes.is_empty() {
            let lines: Vec<&str> = notes.lines().collect();
            let mut preview = lines.iter().take(6).copied().collect::<Vec<_>>().join("\n");
            if lines.len() > 6 {
                preview.push_str("\n…");
            }
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(preview),
            );
        }

        card.child(
            div()
                .flex()
                .gap_2()
                .pt_1()
                .child(
                    div()
                        .id("update-open")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(ACCENT))
                        .text_color(rgb(0xffffff))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(ACCENT_HOVER)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.open_update(&url, cx)
                        }))
                        .child(if has_download {
                            "下载安装包"
                        } else {
                            "打开发布页"
                        }),
                )
                .child(
                    div()
                        .id("update-ignore")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|style| style.border_color(rgb(ACCENT)))
                        .on_click(cx.listener(|view, _, _, cx| view.ignore_update(cx)))
                        .child("忽略此版本"),
                ),
        )
    }

    fn render_gpu_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let mut column = div().flex().flex_col().gap_4();

        // 驱动上报名称放最上面。
        if !self.dxgi.is_empty() {
            column = column.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "驱动上报名称（DXGI）：{}",
                        self.dxgi.join(" / ")
                    )),
            );
        }

        // 提示：待重启时是醒目的橙色卡片，否则是普通状态卡片。
        if self.pending_restart {
            column = column.child(self.render_restart_notice(cx));
        } else if let Some(status) = &self.status {
            column = column.child(Self::render_status_card(status));
        }

        // 当前显卡 + 详细信息放在同一个框里。
        let mut gpu_card = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("当前显卡"),
                    )
                    .child(
                        div()
                            .id("refresh")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x11141a))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .text_size(px(12.))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.reload(cx);
                            }))
                            .child("重新读取"),
                    ),
            )
            .child(self.render_gpu_selector(window, cx));

        if let Some(adapter) = self.selected_adapter() {
            gpu_card = gpu_card
                .child(div().h(px(1.)).bg(rgb(BORDER)))
                .child(self.render_adapter_detail(adapter));
        }

        column = column.child(gpu_card);

        // 输入区
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(rgb(CARD))
                .border_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("新的名称"),
                )
                .child(self.name_input.clone())
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child("先选品牌，再选系列，点下面的型号就填进输入框（也可以自己输入）："),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::render_simple_dropdown(
                            "preset-brand",
                            self.brand_open,
                            BRANDS[self.brand_index].0.to_string(),
                            BRANDS
                                .iter()
                                .enumerate()
                                .map(|(index, (name, _))| {
                                    (index, name.to_string(), index == self.brand_index)
                                })
                                .collect(),
                            cx,
                            |view, _| {
                                view.brand_open = !view.brand_open;
                                view.series_open = false;
                            },
                            |view, index, _, _| {
                                view.brand_index = index;
                                view.series_index = 0;
                                view.brand_open = false;
                            },
                        ))
                        .child(Self::render_simple_dropdown(
                            "preset-series",
                            self.series_open,
                            BRANDS[self.brand_index].1[self.series_index]
                                .0
                                .to_string(),
                            BRANDS[self.brand_index]
                                .1
                                .iter()
                                .enumerate()
                                .map(|(index, (name, _))| {
                                    (index, name.to_string(), index == self.series_index)
                                })
                                .collect(),
                            cx,
                            |view, _| {
                                view.series_open = !view.series_open;
                                view.brand_open = false;
                            },
                            |view, index, _, _| {
                                view.series_index = index;
                                view.series_open = false;
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(
                            BRANDS[self.brand_index].1[self.series_index]
                                .1
                                .iter()
                                .enumerate()
                                .map(|(index, model)| {
                                    let model = model.to_string();
                                    let model_for_click = model.clone();
                                    div()
                                        .id(("preset-model", index))
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(0x11141a))
                                        .border_1()
                                        .border_color(rgb(BORDER))
                                        .text_size(px(12.))
                                        .cursor_pointer()
                                        .hover(|style| style.border_color(rgb(ACCENT)))
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            let full = format!(
                                                "{} {}",
                                                BRANDS[view.brand_index].0, model_for_click
                                            );
                                            view.pick_preset(full, window, cx);
                                        }))
                                        .child(model)
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .pt_2()
                        .child(
                            div()
                                .id("apply")
                                .px_4()
                                .py_2()
                                .rounded_md()
                                .bg(if self.busy { rgb(BORDER) } else { rgb(ACCENT) })
                                .text_color(rgb(0xffffff))
                                .text_size(px(14.))
                                .cursor_pointer()
                                .hover(|style| style.bg(rgb(ACCENT_HOVER)))
                                .on_click(cx.listener(|view, _, _, cx| view.start_apply(true, cx)))
                                .child("保存并应用（自动保持）"),
                        )
                        .child(
                            div()
                                .id("apply-once")
                                .px_4()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(0x11141a))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_color(rgb(TEXT))
                                .text_size(px(14.))
                                .cursor_pointer()
                                .hover(|style| style.border_color(rgb(ACCENT)))
                                .on_click(cx.listener(|view, _, _, cx| view.start_apply(false, cx)))
                                .child("改名（不注册计划任务）"),
                        )
                        .child(
                            div()
                                .id("restore")
                                .px_4()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(0x11141a))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_size(px(14.))
                                .cursor_pointer()
                                .hover(|style| style.border_color(rgb(DANGER)))
                                .on_click(cx.listener(|view, _, _, cx| view.start_restore(cx)))
                                .child("恢复默认名称"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(
                            "「保存并应用（自动保持）」会注册计划任务，重启后被还原时登录自动写回；「改名（不注册计划任务）」只写注册表——名称会一直保留（不更新 / 重装驱动就不会丢），但重启后任务管理器等位置会显示原名称。",
                        ),
                ),
        );

        // 有新版本时在下面出现提示卡片。
        if let Some(info) = &self.update {
            column = column.child(self.render_update_banner(info, cx));
        }

        column
    }

    /// 页面最下面的"更多"：项目地址与 QQ 群。
    fn render_more_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut section = div()
            .mt_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                // 标题行：点一下展开，再点一下收起。
                div()
                    .id("more-toggle")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.more_open = !view.more_open;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("更多"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(if self.more_open { "收起 ▴" } else { "展开 ▾" }),
                    ),
            );

        if !self.more_open {
            return section;
        }

        section = section
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child("项目地址"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(TEXT))
                                    .child(update::PROJECT_URL),
                            ),
                    )
                    .child(
                        div()
                            .id("more-project")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(ACCENT))
                            .text_color(rgb(0xffffff))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(ACCENT_HOVER)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.open_update(update::PROJECT_URL, cx)
                            }))
                            .child("打开"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child("QQ 群"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(TEXT))
                                    .child(update::QQ_GROUP),
                            ),
                    ),
            );

        section
    }

    /// 普通状态卡片（成功 / 失败 / 提示）。
    fn render_status_card(status: &Status) -> gpui::Div {
        let color = match status.kind {
            StatusKind::Info => ACCENT,
            StatusKind::Success => SUCCESS,
            StatusKind::Warn => WARN,
            StatusKind::Error => DANGER,
        };
        let mut block = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(color))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(color))
                    .child(status.text.clone()),
            );

        for step in &status.steps {
            block = block.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(if step.ok { MUTED } else { DANGER }))
                    .child(format!(
                        "{} {}：{}",
                        if step.ok { "✔" } else { "✘" },
                        step.target,
                        step.detail
                    )),
            );
        }
        block
    }

    /// 改名/恢复成功后放在页面最上面的"需要重启"卡片。
    fn render_restart_notice(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(0x2a2415))
            .border_1()
            .border_color(rgb(WARN))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(WARN))
                    .child("⚠ 名称已修改，重启系统后才会生效"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child("重启后设备管理器等位置才会显示新名称。关掉这个提示不会撤销已保存的名称。"),
            );

        // 只列写入明细；"已把显卡 0000 的名称改为…"那行不显示（序号对用户没意义）。
        if let Some(status) = &self.status {
            for step in &status.steps {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(if step.ok { MUTED } else { DANGER }))
                        .child(format!(
                            "{} {}：{}",
                            if step.ok { "✔" } else { "✘" },
                            step.target,
                            step.detail
                        )),
                );
            }
        }

        card.child(
            div()
                .flex()
                .gap_2()
                .pt_1()
                .child(
                    div()
                        .id("reboot")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(WARN))
                        .text_color(rgb(0x0d1016))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| view.reboot_now(cx)))
                        .child("立即重启"),
                )
                .when(self.reboot_scheduled, |this| {
                    this.child(
                        div()
                            .id("reboot-cancel")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(CARD))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_reboot(cx)))
                            .child("取消重启"),
                    )
                })
                .child(
                    div()
                        .id("restart-dismiss")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|style| style.border_color(rgb(ACCENT)))
                        .on_click(cx.listener(|view, _, _, cx| view.dismiss_restart(cx)))
                        .child("我知道了"),
                ),
        )
    }

    /// 设置页的"备份位置"：显示当前路径，可自己选目录。
    fn render_backup_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .mt_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("备份位置"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child("首次改名时会把原始名称备份到这个目录，「恢复默认名称」按备份原样写回。"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(TEXT))
                    .child(gpu::backup_path().display().to_string()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id("backup-choose")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(ACCENT))
                            .text_color(rgb(0xffffff))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(ACCENT_HOVER)))
                            .on_click(cx.listener(|view, _, _, cx| view.choose_backup_dir(cx)))
                            .child("选择位置…"),
                    )
                    .child(
                        div()
                            .id("backup-reset")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x11141a))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .on_click(cx.listener(|view, _, _, cx| view.reset_backup_dir(cx)))
                            .child("恢复默认位置"),
                    ),
            )
    }

    /// "关闭按钮行为"三选一。不带卡片样式，用在合并后的区块里。
    fn render_close_action_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let options = [
            (CloseAction::Ask, "每次询问"),
            (CloseAction::Quit, "关闭程序"),
            (CloseAction::MinimizeToTray, "最小化到托盘"),
        ];

        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("关闭按钮行为"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child("点窗口右上角关闭时怎么做；选「最小化到托盘」需要先开启托盘图标。"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(options.into_iter().enumerate().map(|(index, (action, label))| {
                        let active = self.settings.close_action == action;
                        div()
                            .id(("close-action", index))
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(if active { rgb(ACCENT) } else { rgb(0x11141a) })
                            .border_1()
                            .border_color(rgb(if active { ACCENT } else { BORDER }))
                            .text_color(rgb(if active { 0xffffff } else { TEXT }))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.set_close_action(action, cx);
                            }))
                            .child(label)
                    })),
            )
    }

    /// 点关闭按钮时的询问弹窗（浮层，盖住整个窗口）。
    fn render_close_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let remember = self.close_dialog_remember;

        deferred(
            div()
                .absolute()
                .inset_0()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(400.))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_5()
                        .rounded_lg()
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .shadow_lg()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("要关闭程序吗？"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(MUTED))
                                .child("可以直接关闭程序，也可以最小化到托盘继续运行。"),
                        )
                        .child(
                            div()
                                .id("close-remember")
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.close_dialog_remember = !view.close_dialog_remember;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .size(px(16.))
                                        .rounded_md()
                                        .border_1()
                                        .border_color(rgb(if remember { ACCENT } else { BORDER }))
                                        .bg(rgb(if remember { ACCENT } else { 0x11141a }))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.))
                                        .text_color(rgb(0xffffff))
                                        .child(if remember { "✓" } else { "" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .child("记住我的选择（之后可在设置里修改）"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .justify_end()
                                .child(
                                    div()
                                        .id("close-cancel")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0x11141a))
                                        .border_1()
                                        .border_color(rgb(BORDER))
                                        .text_size(px(13.))
                                        .cursor_pointer()
                                        .hover(|style| style.border_color(rgb(ACCENT)))
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.close_dialog_cancel(cx)
                                        }))
                                        .child("取消"),
                                )
                                .child(
                                    div()
                                        .id("close-tray")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0x11141a))
                                        .border_1()
                                        .border_color(rgb(ACCENT))
                                        .text_size(px(13.))
                                        .cursor_pointer()
                                        .hover(|style| style.bg(rgb(CARD_HOVER)))
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.close_dialog_choose(false, cx)
                                        }))
                                        .child("最小化到托盘"),
                                )
                                .child(
                                    div()
                                        .id("close-quit")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(DANGER))
                                        .text_color(rgb(0xffffff))
                                        .text_size(px(13.))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.close_dialog_choose(true, cx)
                                        }))
                                        .child("关闭程序"),
                                ),
                        ),
                ),
        )
        .priority(3)
    }

    /// 设置项（开关）。不带卡片样式，用在合并后的区块里。
    fn render_setting_row(
        &self,
        key: SettingKey,
        title: &'static str,
        description: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let checked = key.get(&self.settings);
        div()
            .id(title)
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .py_3()
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, _, cx| view.toggle(key, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(description),
                    ),
            )
            .child(
                div()
                    .w(px(44.))
                    .h(px(24.))
                    .rounded_full()
                    .p(px(3.))
                    .bg(rgb(if checked { ACCENT } else { 0x3a4152 }))
                    .flex()
                    .items_center()
                    .justify_end()
                    .when(!checked, |this| this.justify_start())
                    .child(div().size(px(18.)).rounded_full().bg(rgb(0xffffff))),
            )
    }

    /// 设置页的"版本更新"：开关 + 立即检查。
    fn render_update_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .mt_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("版本更新"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "当前版本 v{}。检查更新直接读取 GitHub Release，不需要自建服务。",
                        update::current_version()
                    )),
            )
            .child(self.render_setting_row(
                SettingKey::AutoCheckUpdate,
                "启动时自动检查更新",
                "启动时向 GitHub 查询最新 Release，有新版本才提示",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id("update-check")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(if self.update_checking {
                                rgb(BORDER)
                            } else {
                                rgb(ACCENT)
                            })
                            .text_color(rgb(0xffffff))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(ACCENT_HOVER)))
                            .on_click(cx.listener(|view, _, _, cx| view.check_update(true, cx)))
                            .child(if self.update_checking {
                                "正在检查…"
                            } else {
                                "立即检查"
                            }),
                    ),
            )
    }

    /// 设置页的"启动与托盘"：一个框里放开机自启、静默启动、托盘图标、允许多开、关闭按钮行为。
    fn render_startup_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        let divider = || div().h(px(1.)).bg(rgb(BORDER));

        div()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .pb(px(6.))
                    .child("启动与托盘"),
            )
            .child(self.render_setting_row(
                SettingKey::AutoStart,
                "开机自启",
                "登录 Windows 后自动启动本程序",
                cx,
            ))
            .child(divider())
            .child(self.render_setting_row(
                SettingKey::SilentStart,
                "静默启动",
                "开机自启时不弹主窗口，只驻留托盘",
                cx,
            ))
            .child(divider())
            .child(self.render_setting_row(
                SettingKey::ShowTray,
                "显示托盘图标",
                "在系统托盘显示图标，可随时打开主界面",
                cx,
            ))
            .child(divider())
            .child(self.render_setting_row(
                SettingKey::AllowMultiple,
                "允许多开",
                "默认关闭：重复点击只会有一个程序在运行",
                cx,
            ))
            .child(divider())
            .child(self.render_close_action_row(cx))
    }

    fn render_settings_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.render_startup_section(cx))
            .child(self.render_backup_section(cx))
            .child(self.render_update_section(cx))
            .when(self.update.is_some(), |this| {
                let info = self.update.as_ref().expect("update checked above");
                this.child(self.render_update_banner(info, cx))
            })
            .child(self.render_more_section(cx))
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .child(self.render_header(cx))
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p_5()
                    // 点内容区任意位置都收起所有下拉（触发器和选项会 stop_propagation）
                    .on_click(cx.listener(|view, _, _, cx| {
                        let mut changed = false;
                        if view.dropdown_open {
                            view.dropdown_open = false;
                            changed = true;
                        }
                        if view.brand_open {
                            view.brand_open = false;
                            changed = true;
                        }
                        if view.series_open {
                            view.series_open = false;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    }))
                    .when(self.tab == Tab::Gpus, |this| {
                        this.child(self.render_gpu_tab(window, cx))
                    })
                    .when(self.tab == Tab::Settings, |this| {
                        this.child(self.render_settings_tab(cx))
                    }),
            )
            // 右下角临时提示（浮层，盖在内容之上）
            .when(self.toast.is_some(), |this| {
                let toast = self.toast.as_ref().expect("toast checked above");
                let color = match toast.kind {
                    StatusKind::Info => ACCENT,
                    StatusKind::Success => SUCCESS,
                    StatusKind::Warn => WARN,
                    StatusKind::Error => DANGER,
                };
                this.child(
                    deferred(
                        div()
                            .absolute()
                            .bottom_4()
                            .right_4()
                            .w(px(320.))
                            .flex()
                            .items_start()
                            .gap_3()
                            .p_3()
                            .rounded_lg()
                            .bg(rgb(CARD))
                            .border_1()
                            .border_color(rgb(color))
                            .shadow_lg()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(px(13.))
                                    .text_color(rgb(color))
                                    .child(toast.text.clone()),
                            )
                            .child(
                                div()
                                    .id("toast-close")
                                    .flex_shrink_0()
                                    .px_1()
                                    .text_size(px(13.))
                                    .text_color(rgb(MUTED))
                                    .cursor_pointer()
                                    .hover(|style| style.text_color(rgb(TEXT)))
                                    .on_click(cx.listener(|view, _, _, cx| view.dismiss_toast(cx)))
                                    .child("✕"),
                            ),
                    )
                    .priority(2),
                )
            })
            // 点关闭按钮时的询问弹窗
            .when(self.close_dialog_open, |this| {
                this.child(self.render_close_dialog(cx))
            })
    }
}

/// 后台线程里执行改名 / 恢复。
///
/// 已经是管理员就直接做；否则把请求写进临时文件，用 runas 提权启动自己来执行，再等结果。
fn run_job_blocking(job: Job, can_write: bool) -> Result<ApplyReport, String> {
    let request = match job {
        Job::Apply {
            index,
            name,
            keep_after_reboot,
        } => Request {
            mode: RequestMode::Apply,
            index,
            name,
            keep_after_reboot,
        },
        Job::Restore => Request {
            mode: RequestMode::Restore,
            index: String::new(),
            name: String::new(),
            keep_after_reboot: true,
        },
    };

    if can_write {
        let result = match request.mode {
            RequestMode::Apply => {
                gpu::apply_name(&request.index, &request.name, request.keep_after_reboot)
            }
            RequestMode::Restore => gpu::restore_all(),
        };
        return result.map_err(|err| match request.mode {
            RequestMode::Apply => format!("改名失败：{err}"),
            RequestMode::Restore => format!("恢复失败：{err}"),
        });
    }

    let request_path = elevate::write_request(&request)
        .map_err(|err| format!("无法准备提权请求：{err}"))?;
    let result_path = elevate::result_path();
    let _ = fs::remove_file(&result_path);

    let args = format!(
        "--request \"{}\" --result \"{}\"",
        request_path.display(),
        result_path.display()
    );
    elevate::launch_elevated(&settings::exe_path(), &args)
        .map_err(|err| format!("未获得管理员权限（可能已取消授权）：{err}"))?;

    elevate::wait_for_result(&result_path, Duration::from_secs(180))
        .ok_or_else(|| "提权进程没有返回结果（可能超时或被取消）".to_string())
}

/// 启动图形界面。`start_hidden` 为 true 时只驻留托盘、不显示窗口。
pub fn run(start_hidden: bool) {
    let settings = settings::load();

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            cx.bind_keys([
                KeyBinding::new("backspace", Backspace, None),
                KeyBinding::new("delete", Delete, None),
                KeyBinding::new("left", Left, None),
                KeyBinding::new("right", Right, None),
                KeyBinding::new("shift-left", SelectLeft, None),
                KeyBinding::new("shift-right", SelectRight, None),
                KeyBinding::new("home", Home, None),
                KeyBinding::new("end", End, None),
                KeyBinding::new("ctrl-a", SelectAll, None),
                KeyBinding::new("ctrl-v", Paste, None),
                KeyBinding::new("ctrl-c", Copy, None),
                KeyBinding::new("ctrl-x", Cut, None),
            ]);

            let bounds = Bounds::centered(None, size(px(900.0), px(700.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("YOMIOS-显卡名称修改".into()),
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    show: !start_hidden,
                    window_min_size: Some(size(px(760.0), px(560.0))),
                    ..Default::default()
                },
                |window, cx| {
                    // 记下主窗口句柄，托盘线程用它来显示/隐藏窗口。
                    if let Ok(handle) = window.window_handle() {
                        if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                            tray::MAIN_HWND.store(handle.hwnd.get(), Ordering::SeqCst);
                        }
                    }

                    let view = cx.new(AppView::new);
                    let weak = view.downgrade();
                    // 返回 false = 这次不关（弹窗询问或最小化到托盘）；true = 允许关闭。
                    window.on_window_should_close(cx, move |_window, cx| {
                        match weak.upgrade() {
                            Some(entity) => {
                                entity.update(cx, |view, cx| view.handle_close_request(cx))
                            }
                            None => true,
                        }
                    });

                    view
                },
            )
            .detach_and_log_err(cx);

            if !start_hidden {
                cx.activate(true);
            }

            if settings.show_tray {
                tray::spawn();
            }
        });
}

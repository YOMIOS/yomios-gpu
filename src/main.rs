//! YOMIOS-显卡名称修改 —— 入口。
//!
//! 两种运行模式：
//! * 普通模式（默认 / `--silent`）：启动 GPUI 界面；
//! * 提权模式（`--request <json> --result <json>`）：由主进程用 runas 拉起，
//!   只执行注册表写入并把结果写回 JSON，不开界面。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod elevate;
mod gpu;
mod paths;
mod registry;
mod reapply;
mod settings;
mod single_instance;
mod text_input;
mod tray;
mod update;

use std::fs;

use gpu::ApplyReport;

const USAGE: &str = "\
YOMIOS-显卡名称修改

用法:
  yomios-gpu                 启动界面
  yomios-gpu --silent        静默启动（只驻留托盘，不显示窗口）
  yomios-gpu --list          以 JSON 打印当前显卡信息后退出（排查用）
  yomios-gpu --reapply       重新应用被驱动还原的名称（登录时由计划任务调用，需要管理员）
  yomios-gpu --check-update  向 GitHub 查询最新 Release 并打印结果后退出（排查用）
  yomios-gpu --request <请求.json> --result <结果.json>
                             以管理员身份执行改名/恢复（内部使用）
  yomios-gpu --help          显示本帮助
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        return;
    }

    if args.iter().any(|arg| arg == "--list") {
        print_list();
        return;
    }

    // 排查用：查一次 GitHub 最新 Release。
    if args.iter().any(|arg| arg == "--check-update") {
        print_update();
        return;
    }

    // 登录时由计划任务以管理员身份调用：把被驱动还原的名称写回去，不开界面。
    if args.iter().any(|arg| arg == "--reapply") {
        std::process::exit(match gpu::reapply_if_needed() {
            Ok(_) => 0,
            Err(_) => 1,
        });
    }

    if let Some(request_path) = value_of(&args, "--request") {
        let result_path = value_of(&args, "--result").unwrap_or_default();
        std::process::exit(run_elevated(&request_path, &result_path));
    }

    // 单实例：默认不允许重复启动（设置里可以打开"允许多开"）。
    // 注意 --request 提权子进程在上面已经返回，不会被这里拦住。
    let settings = settings::load();
    if !settings.allow_multiple && !single_instance::acquire() {
        single_instance::activate_existing();
        std::process::exit(0);
    }

    let silent = args.iter().any(|arg| arg == "--silent");
    app::run(silent);
}

/// 诊断用：把读到的显卡信息以 JSON 打印出来。
fn print_list() {
    let adapters = gpu::list_adapters().unwrap_or_default();
    let settings = settings::load();
    let payload = serde_json::json!({
        "adapters": adapters,
        "dxgi": gpu::dxgi_names(),
        "can_write": gpu::can_write_registry(),
        "backup": gpu::backup_path().display().to_string(),
        "boot_time": paths::system_boot_time(),
        "pending_restart": settings.pending_restart,
        "pending_boot_time": settings.pending_boot_time,
    });
    println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
}

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

/// 排查用：查一次 GitHub 最新 Release 并打印结果。
fn print_update() {
    match update::check() {
        Ok(Some(info)) => {
            let payload = serde_json::json!({
                "repo": info.repo,
                "current": info.current,
                "latest": info.latest,
                "newer": info.newer,
                "page_url": info.page_url,
                "download_url": info.download_url,
                "notes": info.notes,
            });
            println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
        }
        Ok(None) => println!("GitHub 上还没有发布任何 Release"),
        Err(err) => {
            println!("检查更新失败：{err:#}");
        }
    }
}

/// 提权子进程：读请求 → 改注册表 → 写结果。
fn run_elevated(request_path: &str, result_path: &str) -> i32 {
    let outcome = (|| -> anyhow::Result<ApplyReport> {
        let text = fs::read_to_string(request_path)?;
        let request: elevate::Request = serde_json::from_str(&text)?;
        match request.mode {
            elevate::RequestMode::Apply => {
                gpu::apply_name(&request.index, &request.name, request.keep_after_reboot)
            }
            elevate::RequestMode::Restore => gpu::restore_all(),
        }
    })();

    let report = match outcome {
        Ok(report) => report,
        Err(err) => ApplyReport {
            ok: false,
            message: format!("{err}"),
            steps: Vec::new(),
            needs_restart: false,
        },
    };

    if !result_path.is_empty() {
        if let Ok(text) = serde_json::to_string(&report) {
            let _ = fs::write(result_path, text);
        }
    }

    if report.ok { 0 } else { 1 }
}

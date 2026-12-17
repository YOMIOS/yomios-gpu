use std::{env, fs, path::PathBuf};

/// 把 assets/icon.ico 以资源形式嵌进 exe，让任务栏/资源管理器显示图标。
/// 缺少 rc.exe（没装 Windows SDK）时只警告，不中断构建。
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon = manifest_dir.join("assets").join("icon.ico");
    if !icon.exists() {
        println!("cargo:warning=未找到 assets/icon.ico，跳过图标嵌入");
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let rc_path = out_dir.join("app_icon.rc");
    let icon_escaped = icon.to_string_lossy().replace('\\', "\\\\");
    if let Err(err) = fs::write(&rc_path, format!("1 ICON \"{icon_escaped}\"\n")) {
        println!("cargo:warning=写入图标资源脚本失败: {err}");
        return;
    }

    match embed_resource::compile(&rc_path, embed_resource::NONE) {
        embed_resource::CompilationResult::Ok | embed_resource::CompilationResult::NotWindows => {}
        embed_resource::CompilationResult::NotAttempted(reason) => {
            println!("cargo:warning=跳过图标嵌入：{reason}");
        }
        embed_resource::CompilationResult::Failed(err) => {
            println!("cargo:warning=嵌入图标失败（可忽略）：{err}");
        }
    }
}

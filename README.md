# YOMIOS-显卡名称修改

Windows 上修改显卡名称的小工具（Rust + GPUI）。把「设备管理器 / 任务管理器」里显示的显卡名字改成你想要的名字，比如把显卡伪装成别的型号。

## 功能

- **读取显卡**：列出所有显示适配器，展示注册表名称、原始名称、硬件 ID、驱动版本、PnP 名称、DXGI 上报名称。
- **改名（两种方式）**
  - 「保存并应用（自动保持）」：写入注册表，并注册一个登录时运行的计划任务，重启后名称被还原时自动写回。
  - 「改名（不注册计划任务）」：只写注册表，不注册计划任务。注册表里的名称会一直保留（不更新 / 重装驱动就不会丢），但重启后任务管理器等位置会显示原名称。
- **恢复默认名称**：按备份把原始值原样写回，并删除计划任务。
- **硬件 ID 校验**：首次改名时把显卡的 `MatchingDeviceId`（如 `PCI\VEN_1002&DEV_73BF&SUBSYS_E4401DA2&REV_C0`）记进备份；改名、恢复、登录时重新应用都会先核对当前显卡的硬件 ID，对不上就拒绝并提示「备份对应的是另一块显卡」，避免换卡后把别的显卡的备份写过来。
- **备份**：默认在 `%USERPROFILE%\Documents\YomiOSGpu\backup.json`，可在设置里换目录（换目录时会自动把旧备份复制过去）。
- **更新检查**：直接读取 GitHub Release，不需要自建服务。启动时自动检查（可关），有新版本时在页面下方出现提示卡片；没有新版本或网络失败时用右下角小窗口提示。
- **托盘 / 开机自启**：可静默启动只驻留托盘，关闭窗口时可选择直接退出、最小化到托盘或每次询问。

## 界面

- 「显卡名称」页：选显卡 → 看详情 → 输入新名称（或点品牌 / 系列 / 型号预设）→ 选一种改名方式；「恢复默认名称」在按钮旁边。
- 「设置」页：「启动与托盘」（开机自启、静默启动、托盘图标、允许多开、关闭按钮行为合并在一个框里）、备份位置、版本更新、更多。
- 设置页最下面的「更多」里有项目地址和 QQ 群号。

主界面平时以普通权限运行；改名和恢复需要管理员时，会用 `runas` 拉起一个提权子进程来写注册表（会弹 UAC），结果通过临时 JSON 回传。

## 备份文件里有什么

```jsonc
{
  "version": 1,
  "saved_at": "1797518413",
  "adapters": {
    "0000": {
      "class_values": { "DriverDesc": { "kind": 1, "data": [] } },  // 原始类型 + 原始字节
      "enum_instance": "VEN_1002&DEV_73BF&...\\6&1d0b2177&0&00000008",
      "enum_values": { "DeviceDesc": { "kind": 1, "data": [] } },
      "applied_name": null,          // 计划任务登录时要写回的名称（不注册计划任务时为空）
      "written_name": "AMD Radeon RX 460", // 最后写进注册表的名称（界面显示"已修改"用）
      "matching_device_id": "PCI\\VEN_1002&DEV_73BF&SUBSYS_E4401DA2&REV_C0",
      "keep_after_reboot": false     // 是否参与登录时自动重新应用
    }
  }
}
```

## 构建与打包

需要 Rust 工具链；打包安装包还需要 [Inno Setup 6](https://jrsoftware.org/isinfo.php)。

```powershell
# 1) 免安装版：target\release\yomios-gpu.exe
cargo build --release

# 2) 安装包：dist\yomios-gpu-setup-<版本号>.exe（打包的就是上面那个 exe，所以要先跑第 1 步）
iscc installer\yomios-gpu.iss
```

版本号有两处，改的时候要一起改：`Cargo.toml` 的 `version` 和 `installer\yomios-gpu.iss` 的 `#define MyAppVersion`（安装包文件名用的是后者）。

## 更新检查是怎么工作的

`src/update.rs` 用系统自带的 WinHTTP（自动跟随系统代理 / PAC）请求 GitHub 的公开接口：

```
https://api.github.com/repos/YOMIOS/yomios-gpu/releases/latest
```

匿名即可，每个出口 IP 每小时 60 次。仓库坐标在 `src/update.rs` 的 `GITHUB_REPO`；发版时 tag 用 `v0.0.2` 这种格式，Release 里挂上 `yomios-gpu-setup-*.exe` 就会直接给下载直链。

## 目录结构

```
src/
  main.rs            入口：界面 / --silent / --list / --check-update / --reapply / 提权子进程
  app.rs             GPUI 主界面
  gpu.rs             显卡名称的读取、改名、备份、恢复、硬件 ID 校验
  registry.rs        注册表读写封装（原始类型 + 原始字节）
  reapply.rs         登录时自动重新应用的计划任务
  elevate.rs         提权执行、结果回传、重启
  update.rs          GitHub Release 更新检查
  settings.rs        设置与开机自启
  paths.rs           文档目录、开机时间、文件夹选择
  tray.rs            托盘图标
  text_input.rs      输入框
installer/           Inno Setup 安装脚本
assets/              图标
tools/               图标生成脚本
```

## 注意

- 修改的是注册表里的显示名称，不影响显卡性能、功能和驱动。
- 更新或重装显卡驱动后，驱动可能会把名称写回原样；需要长期保持就用「保存并应用（自动保持）」。
- 换显卡、换插槽导致序号对应的硬件变了时，改名和恢复都会被硬件 ID 校验拦下。

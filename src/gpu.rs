//! 显卡名称的读取、修改、备份与恢复。
//!
//! Windows 上"显卡名称"主要存在三处：
//! 1. 显示适配器类键 `DriverDesc` —— 设备管理器里显示的名字（主目标）；
//! 2. 同键下的 `HardwareInformation.AdapterString` —— 部分软件读取的适配器字符串；
//! 3. `Enum\PCI\...` 设备实例的 `DeviceDesc` / `FriendlyName` —— PnP 层面的名字，
//!    该键通常只有 TrustedInstaller 可写，这里只做"能写就写、写不了就跳过"。
//!
//! 第一次修改某块显卡前，会把上述值的**原始类型与原始字节**存进
//! 备份文件（默认 `%USERPROFILE%\Documents\YomiOSGpu\backup.json`，可在设置里改），
//! 同时记下这块显卡的硬件 ID（`MatchingDeviceId`）；"恢复默认"即原样写回。
//! 改名 / 恢复 / 登录时重新应用都会先核对硬件 ID，对不上就拒绝 —— 备份对应的是另一块显卡。

use std::{collections::BTreeMap, fs, path::PathBuf, time::SystemTime};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

use crate::registry::{Key, RegValue};

/// 显示适配器设备类 GUID。
pub const DISPLAY_CLASS_GUID: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

const CLASS_KEY_PATH: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const ENUM_PCI_PATH: &str = r"SYSTEM\CurrentControlSet\Enum\PCI";

const DRIVER_DESC: &str = "DriverDesc";
const ADAPTER_STRING: &str = "HardwareInformation.AdapterString";
const DEVICE_DESC: &str = "DeviceDesc";
const FRIENDLY_NAME: &str = "FriendlyName";
const MATCHING_DEVICE_ID: &str = "MatchingDeviceId";

/// 备份里记的硬件 ID 和当前显卡对不上时的提示（换过显卡 / 序号被别的设备占了）。
pub const OTHER_GPU: &str = "备份对应的是另一块显卡";

fn default_true() -> bool {
    true
}

/// 硬件 ID 是否一致（忽略大小写与首尾空白）。
fn ids_match(recorded: &str, current: &str) -> bool {
    recorded.trim().eq_ignore_ascii_case(current.trim())
}

/// 备份里是否还有需要"登录时自动重新应用"的显卡。
fn needs_reapply(backup: &Backup) -> bool {
    backup
        .adapters
        .values()
        .any(|entry| entry.keep_after_reboot && entry.applied_name.is_some())
}

/// 一块显卡的当前状态（供界面展示）。
#[derive(Clone, Debug, Default, Serialize)]
pub struct AdapterInfo {
    /// 类键下的序号，如 `0000`。
    pub index: String,
    /// 界面展示用的名称：改过名就用我们写入的名称，否则用注册表里的。
    pub name: String,
    /// 注册表里实际读到的名称（DriverDesc）。
    pub registry_name: String,
    /// 备份里记录的原始名称。
    pub original_name: Option<String>,
    /// 当前名称是否已被本程序改过。
    pub modified: bool,
    /// 名称被还原了（重启后驱动把注册表写了回去），登录时会自动重新应用。
    pub reverted: bool,
    /// 这块显卡是否开启了"登录时自动重新应用"（重启后保持改名）。
    pub auto_reapply: bool,
    /// 硬件 ID，如 `PCI\VEN_10DE&DEV_2504`。
    pub hardware_id: String,
    pub provider: String,
    pub driver_version: String,
    pub adapter_string: Option<String>,
    /// PnP 设备实例路径。
    pub enum_instance: Option<String>,
    pub enum_device_desc: Option<String>,
    pub enum_friendly_name: Option<String>,
}

/// 某块显卡的原始值备份。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdapterBackup {
    /// 类键下的值（DriverDesc / HardwareInformation.AdapterString）。
    pub class_values: BTreeMap<String, RegValue>,
    /// PnP 设备实例路径。
    pub enum_instance: Option<String>,
    /// 设备实例下的值（DeviceDesc / FriendlyName）。
    pub enum_values: BTreeMap<String, RegValue>,
    /// 我们最后一次写进去的名称。重启后驱动可能把它还原，登录时用它重新应用。
    #[serde(default)]
    pub applied_name: Option<String>,
    /// 我们最后一次写进注册表的名称（两种改名方式都会记）。
    /// 只用于界面展示"已修改"；登录时自动重新应用用的是 `applied_name`。
    #[serde(default)]
    pub written_name: Option<String>,
    /// 备份时这块显卡的硬件 ID（`MatchingDeviceId`，如 `PCI\VEN_1002&DEV_73BF`）。
    /// 改名 / 恢复 / 登录时重新应用都会核对它，对不上就拒绝 —— 免得把别的显卡的备份写过来。
    #[serde(default)]
    pub matching_device_id: Option<String>,
    /// 是否要在登录时自动重新应用（重启后保持改名）。
    /// 不注册计划任务时为 `false`：注册表里的名称会一直保留，
    /// 但重启后任务管理器等位置会显示原名称。
    #[serde(default = "default_true")]
    pub keep_after_reboot: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Backup {
    pub version: u32,
    pub saved_at: String,
    pub adapters: BTreeMap<String, AdapterBackup>,
}

/// 单个写入动作的结果。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StepResult {
    pub target: String,
    pub ok: bool,
    pub detail: String,
}

/// 一次"应用"或"恢复"的完整结果。
/// 提权子进程会把它序列化成 JSON 交回主进程。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ApplyReport {
    pub ok: bool,
    pub message: String,
    pub steps: Vec<StepResult>,
    /// 是否需要重启系统才能生效。
    pub needs_restart: bool,
}

struct EnumInstance {
    path: String,
    device_desc: Option<String>,
    friendly_name: Option<String>,
}

/// 备份文件位置：`%USERPROFILE%\Documents\YomiOSGpu\backup.json`，
/// 也可以在设置里改成别的目录（提权子进程读的是同一份设置，路径一致）。
pub fn backup_path() -> PathBuf {
    crate::settings::backup_dir(&crate::settings::load()).join("backup.json")
}

fn load_backup() -> Backup {
    fs::read_to_string(backup_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Backup>(&text).ok())
        .unwrap_or_default()
}

fn save_backup(backup: &Backup) -> Result<()> {
    let path = backup_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("创建目录 {dir:?} 失败"))?;
    }
    fs::write(&path, serde_json::to_string_pretty(backup)?)
        .with_context(|| format!("写入备份文件 {path:?} 失败"))?;
    Ok(())
}

/// 枚举 PnP 设备实例，建立"类键序号 -> 设备实例"的映射。
fn enum_instances() -> BTreeMap<String, EnumInstance> {
    let mut map = BTreeMap::new();
    let Ok(pci) = Key::open(HKEY_LOCAL_MACHINE, ENUM_PCI_PATH, false) else {
        return map;
    };
    for device in pci.subkeys().unwrap_or_default() {
        let Ok(device_key) = Key::open(
            HKEY_LOCAL_MACHINE,
            &format!("{ENUM_PCI_PATH}\\{device}"),
            false,
        ) else {
            continue;
        };
        for instance in device_key.subkeys().unwrap_or_default() {
            let path = format!("{device}\\{instance}");
            let Ok(instance_key) =
                Key::open(HKEY_LOCAL_MACHINE, &format!("{ENUM_PCI_PATH}\\{path}"), false)
            else {
                continue;
            };
            // Driver 形如 "{4d36e968-...}\0000"
            let Some(driver) = instance_key.string_value("Driver").ok().flatten() else {
                continue;
            };
            let Some(index) = driver.strip_prefix(&format!("{DISPLAY_CLASS_GUID}\\")) else {
                continue;
            };
            map.insert(
                index.to_string(),
                EnumInstance {
                    path,
                    device_desc: instance_key.string_value(DEVICE_DESC).ok().flatten(),
                    friendly_name: instance_key.string_value(FRIENDLY_NAME).ok().flatten(),
                },
            );
        }
    }
    map
}

/// 读取当前所有显示适配器。
pub fn list_adapters() -> Result<Vec<AdapterInfo>> {
    let instances = enum_instances();
    backfill_names(&instances);
    let class = Key::open(HKEY_LOCAL_MACHINE, CLASS_KEY_PATH, false)
        .context("读取显示适配器类键失败")?;
    let backup = load_backup();

    let mut adapters = Vec::new();
    for sub in class.subkeys()? {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(key) = Key::open(HKEY_LOCAL_MACHINE, &format!("{CLASS_KEY_PATH}\\{sub}"), false)
        else {
            continue;
        };
        let Some(registry_name) = key.string_value(DRIVER_DESC)? else {
            continue;
        };
        if registry_name.trim().is_empty() {
            continue;
        }

        let entry = backup.adapters.get(&sub);
        let original_name = entry
            .and_then(|entry| entry.class_values.get(DRIVER_DESC))
            .and_then(|value| value.to_string_lossy());
        // 我们最后一次写进去的名称（两种改名方式都记），界面以它为准：
        // 重启后驱动把注册表写回原样，界面仍然显示"已修改"。
        let written = entry
            .and_then(|entry| entry.written_name.clone().or_else(|| entry.applied_name.clone()));
        let name = written.clone().unwrap_or_else(|| registry_name.clone());
        let modified = original_name.as_deref().is_some_and(|original| original != name);
        let reverted = written
            .as_deref()
            .is_some_and(|written| written != registry_name);
        let instance = instances.get(&sub);

        adapters.push(AdapterInfo {
            index: sub.clone(),
            name,
            registry_name,
            original_name,
            modified,
            reverted,
            auto_reapply: entry.is_some_and(|entry| entry.keep_after_reboot),
            hardware_id: key.string_value("MatchingDeviceId")?.unwrap_or_default(),
            provider: key.string_value("ProviderName")?.unwrap_or_default(),
            driver_version: key.string_value("DriverVersion")?.unwrap_or_default(),
            adapter_string: key.string_value(ADAPTER_STRING)?,
            enum_instance: instance.map(|instance| instance.path.clone()),
            enum_device_desc: instance.and_then(|instance| instance.device_desc.clone()),
            enum_friendly_name: instance.and_then(|instance| instance.friendly_name.clone()),
        });
    }
    Ok(adapters)
}

/// 通过 DXGI 读取驱动当前上报的适配器名称（只读，用于对照）。
pub fn dxgi_names() -> Vec<String> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    let mut names = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = match CreateDXGIFactory1() {
            Ok(factory) => factory,
            Err(_) => return names,
        };
        let mut index = 0u32;
        while index < 32 {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            if let Ok(desc) = adapter.GetDesc1() {
                let units = desc.Description;
                let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
                let name = String::from_utf16_lossy(&units[..end]);
                if !name.trim().is_empty() {
                    names.push(name);
                }
            }
            index += 1;
        }
    }
    names
}

fn write_step_detail(
    key: &Key,
    name: &str,
    value: &RegValue,
    target: &str,
    ok_detail: &str,
) -> StepResult {
    match key.set_value(name, value) {
        Ok(()) => StepResult {
            target: target.to_string(),
            ok: true,
            detail: ok_detail.to_string(),
        },
        Err(err) => StepResult {
            target: target.to_string(),
            ok: false,
            detail: format!("{err}"),
        },
    }
}

fn now_string() -> String {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

/// 旧版本备份没记硬件 ID：用备份里的设备实例路径兜底核对
/// （路径形如 `VEN_1002&DEV_73BF&SUBSYS_…\实例`，带厂商 / 设备 / 子系统信息）。
/// 返回不一致时的说明；没法核对时返回 `None`。
fn legacy_instance_mismatch(entry: &AdapterBackup, current: Option<&EnumInstance>) -> Option<String> {
    let recorded = entry.enum_instance.as_deref()?;
    let current = current?;
    if recorded == current.path {
        None
    } else {
        Some(format!(
            "备份记录的设备实例：{recorded}，当前：{}",
            current.path
        ))
    }
}

/// 把某块显卡改名。**需要管理员权限**。
///
/// `keep_after_reboot = true`：注册"登录时自动重新应用"的计划任务，重启后被还原时自动写回；
/// `keep_after_reboot = false`：不注册计划任务，也不留下计划任务要用的备份值 ——
/// 注册表里的名称会一直保留（不更新 / 重装驱动就不会丢），但重启后任务管理器等位置会显示原名称。
pub fn apply_name(index: &str, new_name: &str, keep_after_reboot: bool) -> Result<ApplyReport> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        bail!("新名称不能为空");
    }
    if new_name.chars().count() > 120 {
        bail!("名称太长（最多 120 个字符）");
    }

    let class_path = format!("{CLASS_KEY_PATH}\\{index}");
    let class = Key::open(HKEY_LOCAL_MACHINE, &class_path, true)
        .with_context(|| format!("打开 {class_path} 失败（需要管理员权限）"))?;

    let instances = enum_instances();

    // 硬件 ID 校验：备份里记的显卡必须还是现在这一块。
    let current_id = class
        .string_value(MATCHING_DEVICE_ID)?
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut steps = Vec::new();

    // 首次修改前先备份原始值。
    let mut backup = load_backup();
    let mut backup_dirty = false;
    if let Some(entry) = backup.adapters.get_mut(index) {
        match entry.matching_device_id.as_deref() {
            Some(recorded) => {
                if !ids_match(recorded, &current_id) {
                    bail!(
                        "{OTHER_GPU}（备份记录：{recorded}，当前显卡：{current_id}），已拒绝改名"
                    );
                }
                steps.push(StepResult {
                    target: "硬件 ID 校验".to_string(),
                    ok: true,
                    detail: format!("与备份一致（{current_id}）"),
                });
            }
            // 旧版本备份没记硬件 ID：先用设备实例路径兜底核对，再按当前显卡补记。
            None => {
                if let Some(detail) = legacy_instance_mismatch(entry, instances.get(index)) {
                    bail!("{OTHER_GPU}（{detail}），已拒绝改名");
                }
                if !current_id.is_empty() {
                    entry.matching_device_id = Some(current_id.clone());
                    backup_dirty = true;
                    steps.push(StepResult {
                        target: "硬件 ID 校验".to_string(),
                        ok: true,
                        detail: format!("旧备份没有硬件 ID 记录，已按当前显卡补记（{current_id}）"),
                    });
                }
            }
        }
    } else {
        let mut entry = AdapterBackup::default();
        for name in [DRIVER_DESC, ADAPTER_STRING] {
            if let Some(value) = class.value(name)? {
                entry.class_values.insert(name.to_string(), value);
            }
        }
        if let Some(instance) = instances.get(index) {
            entry.enum_instance = Some(instance.path.clone());
            if let Ok(instance_key) = Key::open(
                HKEY_LOCAL_MACHINE,
                &format!("{ENUM_PCI_PATH}\\{}", instance.path),
                false,
            ) {
                for name in [DEVICE_DESC, FRIENDLY_NAME] {
                    if let Some(value) = instance_key.value(name)? {
                        entry.enum_values.insert(name.to_string(), value);
                    }
                }
            }
        }
        if !current_id.is_empty() {
            entry.matching_device_id = Some(current_id.clone());
        }
        backup.version = 1;
        backup.saved_at = now_string();
        backup.adapters.insert(index.to_string(), entry);
        backup_dirty = true;
    }
    if backup_dirty {
        save_backup(&backup)?;
    }

    let ok_detail = format!("已改成「{new_name}」");
    let primary = write_step_detail(
        &class,
        DRIVER_DESC,
        &RegValue::from_string(new_name),
        "设备管理器名称（DriverDesc）",
        &ok_detail,
    );
    let primary_ok = primary.ok;
    steps.push(primary);

    match class.value(ADAPTER_STRING)? {
        Some(original) => {
            let value = original.encode_like(new_name);
            steps.push(write_step_detail(
                &class,
                ADAPTER_STRING,
                &value,
                "适配器字符串（HardwareInformation.AdapterString）",
                &ok_detail,
            ));
        }
        None => steps.push(StepResult {
            target: "适配器字符串".to_string(),
            ok: true,
            detail: "该显卡没有此值，已跳过".to_string(),
        }),
    }

    if let Some(instance) = instances.get(index) {
        match Key::open(
            HKEY_LOCAL_MACHINE,
            &format!("{ENUM_PCI_PATH}\\{}", instance.path),
            true,
        ) {
            Ok(instance_key) => {
                steps.push(write_step_detail(
                    &instance_key,
                    DEVICE_DESC,
                    &RegValue::from_string(new_name),
                    "设备实例描述（DeviceDesc）",
                    &ok_detail,
                ));
                if instance_key.value(FRIENDLY_NAME)?.is_some() {
                    steps.push(write_step_detail(
                        &instance_key,
                        FRIENDLY_NAME,
                        &RegValue::from_string(new_name),
                        "设备友好名（FriendlyName）",
                        &ok_detail,
                    ));
                }
            }
            Err(err) => steps.push(StepResult {
                target: "设备实例（DeviceDesc / FriendlyName）".to_string(),
                ok: false,
                detail: format!("无写入权限，已跳过：{err}"),
            }),
        }
    }

    if primary_ok {
        if let Some(entry) = backup.adapters.get_mut(index) {
            // 两种方式都记下写进注册表的名称，界面靠它显示"已修改"。
            entry.written_name = Some(new_name.to_string());
            if keep_after_reboot {
                // 记下我们写进去的名称：重启后驱动可能把注册表还原，登录时要用它重新应用。
                entry.applied_name = Some(new_name.to_string());
                entry.keep_after_reboot = true;
            } else {
                // 不注册计划任务：把计划任务要用的值去掉。
                // 注册表里的名称会一直保留（不重装 / 不更新驱动就不会丢），
                // 只是重启后任务管理器等读取方会显示原名称。
                entry.applied_name = None;
                entry.keep_after_reboot = false;
            }
            if let Err(err) = save_backup(&backup) {
                steps.push(StepResult {
                    target: "记录已应用的名称".to_string(),
                    ok: false,
                    detail: format!("{err}"),
                });
            }
        }

        if keep_after_reboot {
            match crate::reapply::ensure_task() {
                Ok(()) => steps.push(StepResult {
                    target: "登录时自动重新应用".to_string(),
                    ok: true,
                    detail: "已注册计划任务（重启被还原时会自动写回）".to_string(),
                }),
                Err(err) => steps.push(StepResult {
                    target: "登录时自动重新应用".to_string(),
                    ok: false,
                    detail: format!("{err}"),
                }),
            }
        } else if !needs_reapply(&backup) && crate::reapply::task_exists() {
            // 没有哪块显卡需要登录时重新应用了：把之前注册的计划任务删掉。
            crate::reapply::remove_task();
            steps.push(StepResult {
                target: "登录时自动重新应用".to_string(),
                ok: true,
                detail: "未开启自动保持，已移除计划任务".to_string(),
            });
        } else {
            steps.push(StepResult {
                target: "登录时自动重新应用".to_string(),
                ok: true,
                detail: "未注册计划任务：注册表里的名称会一直保留，但重启后任务管理器等位置会显示原名称"
                    .to_string(),
            });
        }
    }

    Ok(ApplyReport {
        ok: primary_ok,
        message: if !primary_ok {
            "写入失败，请查看下方明细".to_string()
        } else if keep_after_reboot {
            format!("已把显卡名称改为「{new_name}」，重启后生效")
        } else {
            format!(
                "已把显卡名称「{new_name}」写入注册表：注册表里的值会一直保留（不更新 / 重装驱动就不会丢），但重启后任务管理器等位置会显示原名称"
            )
        },
        steps,
        // 不注册计划任务的改名：重启后任务管理器等位置会显示原名称，所以不提示重启。
        needs_restart: primary_ok && keep_after_reboot,
    })
}

/// 把所有被本程序改过的显卡恢复成原始名称。**需要管理员权限**。
pub fn restore_all() -> Result<ApplyReport> {
    let mut backup = load_backup();
    if backup.adapters.is_empty() {
        return Ok(ApplyReport {
            ok: true,
            message: "没有需要恢复的修改".to_string(),
            steps: Vec::new(),
            needs_restart: false,
        });
    }

    let mut steps = Vec::new();
    let mut restored = Vec::new();
    let mut refused = Vec::new();
    let instances = enum_instances();

    for (index, entry) in &backup.adapters {
        // 硬件 ID 校验：备份里记的显卡必须还是现在这一块，对不上就整块跳过。
        let mismatch = match entry.matching_device_id.as_deref() {
            Some(recorded) => {
                let current = Key::open(HKEY_LOCAL_MACHINE, &format!("{CLASS_KEY_PATH}\\{index}"), false)
                    .ok()
                    .and_then(|key| key.string_value(MATCHING_DEVICE_ID).ok().flatten())
                    .unwrap_or_default();
                (!ids_match(recorded, &current))
                    .then(|| format!("备份记录：{recorded}，当前显卡：{current}"))
            }
            // 旧版本备份没记硬件 ID：用设备实例路径兜底核对。
            None => legacy_instance_mismatch(entry, instances.get(index)),
        };
        if let Some(detail) = mismatch {
            refused.push(index.clone());
            steps.push(StepResult {
                target: format!("显卡 {index}"),
                ok: false,
                detail: format!("{OTHER_GPU}（{detail}），已拒绝恢复"),
            });
            continue;
        }

        let mut class_ok = true;
        let class_path = format!("{CLASS_KEY_PATH}\\{index}");
        match Key::open(HKEY_LOCAL_MACHINE, &class_path, true) {
            Ok(class) => {
                for (name, value) in &entry.class_values {
                    let step = write_step_detail(
                        &class,
                        name,
                        value,
                        &format!("恢复 {name}"),
                        "已恢复原始值",
                    );
                    class_ok &= step.ok;
                    steps.push(step);
                }
            }
            Err(err) => {
                class_ok = false;
                steps.push(StepResult {
                    target: format!("显卡 {index}"),
                    ok: false,
                    detail: format!("打开失败：{err}"),
                });
            }
        }

        if let Some(instance) = &entry.enum_instance {
            match Key::open(
                HKEY_LOCAL_MACHINE,
                &format!("{ENUM_PCI_PATH}\\{instance}"),
                true,
            ) {
                Ok(instance_key) => {
                    for (name, value) in &entry.enum_values {
                        steps.push(write_step_detail(
                            &instance_key,
                            name,
                            value,
                            &format!("恢复 {name}"),
                            "已恢复原始值",
                        ));
                    }
                }
                Err(err) => steps.push(StepResult {
                    target: format!("设备实例 {instance}"),
                    ok: false,
                    detail: format!("无写入权限，已跳过：{err}"),
                }),
            }
        }

        if class_ok {
            restored.push(index.clone());
        }
    }

    for index in &restored {
        backup.adapters.remove(index);
    }
    save_backup(&backup)?;

    // 没有需要维持的改名了，就把登录时的重新应用任务删掉。
    if !needs_reapply(&backup) {
        crate::reapply::remove_task();
    }

    // 全部恢复成功（备份里不再有残留条目）才算成功。
    let ok = backup.adapters.is_empty();

    Ok(ApplyReport {
        ok,
        message: if backup.adapters.is_empty() {
            format!("已恢复 {} 块显卡的默认名称，重启后生效", restored.len())
        } else if restored.is_empty() && !refused.is_empty() {
            format!("{OTHER_GPU}，已拒绝恢复（{} 块）", refused.len())
        } else {
            format!(
                "部分恢复完成：{} 块成功，{} 块未恢复",
                restored.len(),
                backup.adapters.len()
            )
        },
        steps,
        needs_restart: !restored.is_empty(),
    })
}

/// 旧版本备份里没有"写入的名称"，补齐它 —— 否则重启被驱动还原后就无从得知改成了什么。
fn backfill_names(instances: &BTreeMap<String, EnumInstance>) {
    let mut backup = load_backup();
    let mut changed = false;

    for (index, entry) in backup.adapters.iter_mut() {
        // 旧备份只有 applied_name：先补 written_name。
        if entry.written_name.is_none() {
            if let Some(applied) = entry.applied_name.clone() {
                entry.written_name = Some(applied);
                changed = true;
            }
        }

        let need_written = entry.written_name.is_none();
        let need_applied = entry.keep_after_reboot && entry.applied_name.is_none();
        if !need_written && !need_applied {
            continue;
        }

        // 候选 1：类键 DriverDesc 现在不是原始值 —— 那就是我们写进去的名称。
        let mut found: Option<String> = None;
        if let Some(original) = entry
            .class_values
            .get(DRIVER_DESC)
            .and_then(|value| value.to_string_lossy())
        {
            if let Ok(key) =
                Key::open(HKEY_LOCAL_MACHINE, &format!("{CLASS_KEY_PATH}\\{index}"), false)
            {
                if let Ok(Some(current)) = key.string_value(DRIVER_DESC) {
                    if current != original {
                        found = Some(current);
                    }
                }
            }
        }

        // 候选 2：类键已经被驱动写回原样，但 PnP 设备实例里还是我们写的名称
        //（只写注册表、不注册计划任务时重启后就是这样）。
        if found.is_none() {
            if let Some(instance) = instances.get(index) {
                for (current, name) in [
                    (instance.device_desc.as_deref(), DEVICE_DESC),
                    (instance.friendly_name.as_deref(), FRIENDLY_NAME),
                ] {
                    let Some(current) = current else {
                        continue;
                    };
                    let Some(original) = entry
                        .enum_values
                        .get(name)
                        .and_then(|value| value.to_string_lossy())
                    else {
                        continue;
                    };
                    if current != original.as_str() {
                        found = Some(current.to_string());
                        break;
                    }
                }
            }
        }

        if let Some(found) = found {
            if need_written {
                entry.written_name = Some(found.clone());
                changed = true;
            }
            if need_applied {
                entry.applied_name = Some(found);
                changed = true;
            }
        }
    }

    if changed {
        // 写不进去也没关系，下次再试。
        let _ = save_backup(&backup);
    }
}

/// 探测当前进程能否直接写显卡注册表键（等价于"是否已是管理员"）。
pub fn can_write_registry() -> bool {
    Key::open(HKEY_LOCAL_MACHINE, CLASS_KEY_PATH, true).is_ok()
}

/// 登录时由计划任务调用：把被驱动还原的名称重新写回去。**需要管理员权限**。
///
/// 只处理"我们改过名、但注册表现在不是那个名字"的显卡；已经是就跳过。
pub fn reapply_if_needed() -> Result<Vec<StepResult>> {
    let instances = enum_instances();
    backfill_names(&instances);
    let backup = load_backup();
    let mut steps = Vec::new();

    for (index, entry) in &backup.adapters {
        // 没注册计划任务（只写注册表）的显卡不参与登录时重新应用。
        if !entry.keep_after_reboot {
            continue;
        }
        let Some(applied) = entry.applied_name.as_deref() else {
            continue;
        };
        let class_path = format!("{CLASS_KEY_PATH}\\{index}");
        let Ok(class) = Key::open(HKEY_LOCAL_MACHINE, &class_path, true) else {
            steps.push(StepResult {
                target: format!("显卡 {index}"),
                ok: false,
                detail: "无法打开（需要管理员权限）".to_string(),
            });
            continue;
        };

        // 硬件 ID 校验：备份里记的显卡必须还是现在这一块。
        let mismatch = match entry.matching_device_id.as_deref() {
            Some(recorded) => {
                let current = class
                    .string_value(MATCHING_DEVICE_ID)?
                    .unwrap_or_default();
                (!ids_match(recorded, &current))
                    .then(|| format!("备份记录：{recorded}，当前显卡：{current}"))
            }
            None => legacy_instance_mismatch(entry, instances.get(index)),
        };
        if let Some(detail) = mismatch {
            steps.push(StepResult {
                target: format!("显卡 {index}"),
                ok: false,
                detail: format!("{OTHER_GPU}（{detail}），已跳过"),
            });
            continue;
        }

        let current = class.string_value(DRIVER_DESC)?.unwrap_or_default();
        if current == applied {
            continue;
        }

        let ok_detail = format!("已改成「{applied}」");
        steps.push(write_step_detail(
            &class,
            DRIVER_DESC,
            &RegValue::from_string(applied),
            "重新应用名称（DriverDesc）",
            &ok_detail,
        ));
        if let Some(original) = class.value(ADAPTER_STRING)? {
            steps.push(write_step_detail(
                &class,
                ADAPTER_STRING,
                &original.encode_like(applied),
                "重新应用适配器字符串",
                &ok_detail,
            ));
        }
        if let Some(instance) = instances.get(index) {
            if let Ok(instance_key) = Key::open(
                HKEY_LOCAL_MACHINE,
                &format!("{ENUM_PCI_PATH}\\{}", instance.path),
                true,
            ) {
                steps.push(write_step_detail(
                    &instance_key,
                    DEVICE_DESC,
                    &RegValue::from_string(applied),
                    "重新应用设备实例描述",
                    &ok_detail,
                ));
            }
        }
    }

    Ok(steps)
}

//! 注册表读写封装（基于 windows-rs）。
//!
//! 只暴露本程序需要的几个操作：打开键、枚举子键、读值、写值。
//! 值统一用 [`RegValue`]（原始类型 + 原始字节）表示，这样备份/恢复时能原样写回。

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};

/// 把字符串转成以 0 结尾的 UTF-16 缓冲区。
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 注册表值的原始形态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegValue {
    /// REG_* 类型值（1 = SZ，2 = EXPAND_SZ，3 = BINARY，4 = DWORD ...）
    pub kind: u32,
    pub data: Vec<u8>,
}

impl RegValue {
    /// 构造一个 REG_SZ 值（UTF-16LE，含结尾 0）。
    pub fn from_string(text: &str) -> Self {
        Self {
            kind: REG_SZ.0,
            data: wide(text)
                .iter()
                .flat_map(|unit| unit.to_le_bytes())
                .collect(),
        }
    }

    /// 尽量把值解码成字符串：SZ / EXPAND_SZ 直接按 UTF-16LE 解，
    /// BINARY 若看起来是 UTF-16 文本也解码。
    pub fn to_string_lossy(&self) -> Option<String> {
        let is_text_kind = self.kind == REG_SZ.0 || self.kind == REG_EXPAND_SZ.0;
        if !is_text_kind && self.kind != REG_BINARY.0 {
            return None;
        }
        if self.data.len() < 2 || self.data.len() % 2 != 0 {
            return None;
        }
        let units: Vec<u16> = self
            .data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        // 截到第一个 0
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        if !is_text_kind && text.chars().any(|c| c.is_control()) {
            return None;
        }
        Some(text)
    }

    /// 该值是否带结尾的 UTF-16 0。
    pub fn has_trailing_nul(&self) -> bool {
        self.data.len() >= 2 && self.data[self.data.len() - 2..] == [0, 0]
    }

    /// 按本值的类型编码一段新文本（保留原类型与是否带结尾 0）。
    pub fn encode_like(&self, text: &str) -> RegValue {
        let mut units = wide(text);
        if self.kind == REG_BINARY.0 && !self.has_trailing_nul() {
            units.pop();
        }
        RegValue {
            kind: self.kind,
            data: units.iter().flat_map(|unit| unit.to_le_bytes()).collect(),
        }
    }
}

/// 已打开的注册表键，Drop 时自动关闭。
pub struct Key(HKEY);

impl Key {
    /// 打开子键。`write = true` 时申请写权限（需要管理员）。
    pub fn open(root: HKEY, path: &str, write: bool) -> Result<Key> {
        let wide_path = wide(path);
        let mut handle = HKEY(std::ptr::null_mut());
        let access = if write {
            KEY_READ | KEY_SET_VALUE
        } else {
            KEY_READ
        };
        let status = unsafe {
            RegOpenKeyExW(root, PCWSTR(wide_path.as_ptr()), None, access, &mut handle)
        };
        if status != ERROR_SUCCESS {
            bail!("无法打开注册表键 {path}（错误码 {:#x}）", status.0);
        }
        Ok(Key(handle))
    }

    /// 枚举直接子键名。
    pub fn subkeys(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        let mut index = 0u32;
        loop {
            let mut buffer = vec![0u16; 256];
            let mut len = buffer.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status != ERROR_SUCCESS {
                bail!("枚举子键失败（错误码 {:#x}）", status.0);
            }
            names.push(String::from_utf16_lossy(&buffer[..len as usize]));
            index += 1;
        }
        Ok(names)
    }

    /// 读取一个值；不存在时返回 `None`。
    pub fn value(&self, name: &str) -> Result<Option<RegValue>> {
        let name = wide(name);
        let mut kind = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Ok(None);
        }

        let mut data = vec![0u8; size as usize];
        let mut size = data.len() as u32;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(anyhow!("读取注册表值失败（错误码 {:#x}）", status.0));
        }
        data.truncate(size as usize);
        Ok(Some(RegValue {
            kind: kind.0,
            data,
        }))
    }

    /// 读取并解码成字符串的值。
    pub fn string_value(&self, name: &str) -> Result<Option<String>> {
        Ok(self.value(name)?.and_then(|value| value.to_string_lossy()))
    }

    /// 删除一个值；值本来就不存在时也算成功。
    pub fn delete_value(&self, name: &str) -> Result<()> {
        let name = wide(name);
        let status = unsafe { RegDeleteValueW(self.0, PCWSTR(name.as_ptr())) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            bail!("删除注册表值失败（错误码 {:#x}）", status.0);
        }
        Ok(())
    }

    /// 写入一个值。
    pub fn set_value(&self, name: &str, value: &RegValue) -> Result<()> {
        let name = wide(name);
        let status = unsafe {
            RegSetValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                REG_VALUE_TYPE(value.kind),
                Some(value.data.as_slice()),
            )
        };
        if status != ERROR_SUCCESS {
            bail!("写入注册表值失败（错误码 {:#x}）", status.0);
        }
        Ok(())
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

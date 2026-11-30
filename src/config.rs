use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::model::Instance;

const BASE_FILE: &str = "base.yml";
const INSTANCES_DIR: &str = "instances";
const LEGACY_SINGLE_FILE: &str = "instances.yml";

/// 程序自身的配置（目前只有版本号，保留扩展位）。
#[derive(Debug, Serialize, Deserialize)]
struct BaseConfig {
    #[serde(default = "default_version")]
    version: u32,
}

impl Default for BaseConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
        }
    }
}

/// 旧版单文件/TOML 配置的兼容结构。
#[derive(Debug, Serialize, Deserialize)]
struct LegacyConfigFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    instances: Vec<Instance>,
}

fn default_version() -> u32 {
    1
}

pub fn config_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("无法确定可执行文件所在目录")?;
    let dir = exe.parent().context("可执行文件路径没有父目录")?;
    Ok(dir.join("configs"))
}

pub fn base_config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join(BASE_FILE))
}

pub fn instances_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join(INSTANCES_DIR))
}

fn legacy_single_path() -> Result<PathBuf> {
    Ok(config_dir()?.join(LEGACY_SINGLE_FILE))
}

/// 更旧版本的配置位置：%APPDATA%\dbconsole\db-console\config\instances.toml。
fn legacy_appdata_path() -> Option<PathBuf> {
    ProjectDirs::from("dev", "dbconsole", "db-console")
        .map(|dirs| dirs.config_dir().join("instances.toml"))
}

pub fn load() -> Result<Vec<Instance>> {
    let dir = instances_dir()?;
    if dir.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&dir)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("yml"))
            .collect();
        files.sort();
        let mut instances = Vec::new();
        for path in files {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("读取实例配置失败：{}", path.display()))?;
            if text.trim().is_empty() {
                continue;
            }
            let inst: Instance = serde_yaml::from_str(&text)
                .with_context(|| format!("解析实例配置失败：{}", path.display()))?;
            instances.push(inst);
        }
        return Ok(instances);
    }

    // 迁移旧版单文件 configs/instances.yml。
    let single = legacy_single_path()?;
    if single.is_file() {
        let text = fs::read_to_string(&single)
            .with_context(|| format!("读取旧配置失败：{}", single.display()))?;
        let legacy: LegacyConfigFile = serde_yaml::from_str(&text)
            .with_context(|| format!("解析旧配置失败：{}", single.display()))?;
        save(&legacy.instances)?;
        archive(&single);
        return Ok(legacy.instances);
    }

    // 迁移更旧版本的 %APPDATA% 下的 TOML 配置。
    if let Some(legacy) = legacy_appdata_path() {
        if legacy.is_file() {
            let text = fs::read_to_string(&legacy)
                .with_context(|| format!("读取旧配置失败：{}", legacy.display()))?;
            let legacy: LegacyConfigFile = toml::from_str(&text)
                .with_context(|| format!("解析旧配置失败：{}", legacy.display()))?;
            save(&legacy.instances)?;
            return Ok(legacy.instances);
        }
    }

    Ok(Vec::new())
}

pub fn save(instances: &[Instance]) -> Result<()> {
    let dir = instances_dir()?;
    fs::create_dir_all(&dir)
        .with_context(|| format!("创建实例配置目录失败：{}", dir.display()))?;

    let base_path = base_config_path()?;
    let base = load_base_config();
    write_yaml_atomic(&base_path, &base)?;

    let mut keep = HashSet::new();
    for inst in instances {
        let name = safe_file_name(&inst.id);
        keep.insert(name.clone());
        let path = dir.join(format!("{name}.yml"));
        write_yaml_atomic(&path, inst)?;
    }

    // 删除已经不存在的实例配置文件，只清理本程序生成的 .yml。
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("yml") {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if !keep.contains(stem) {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

fn load_base_config() -> BaseConfig {
    let Ok(path) = base_config_path() else {
        return BaseConfig::default();
    };
    if !path.is_file() {
        return BaseConfig::default();
    }
    let Ok(text) = fs::read_to_string(&path) else {
        return BaseConfig::default();
    };
    serde_yaml::from_str(&text).unwrap_or_default()
}

fn write_yaml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_yaml::to_string(value).context("序列化配置失败")?;
    let tmp = path.with_extension("yml.tmp");
    fs::write(&tmp, &text).with_context(|| format!("写临时配置失败：{}", tmp.display()))?;
    if fs::rename(&tmp, path).is_err() {
        // Windows 上目标文件已存在时 rename 会失败，删除后再重试。
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .with_context(|| format!("提交配置文件失败：{}", path.display()))?;
    }
    Ok(())
}

fn archive(path: &Path) {
    let bak = path.with_extension("yml.bak");
    let _ = fs::remove_file(&bak);
    let _ = fs::rename(path, &bak);
}

fn safe_file_name(id: &str) -> String {
    let name: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "instance".to_string()
    } else {
        name
    }
}

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::model::{DbKind, Instance};

/// YML 预览区的轻量校验结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigIssue {
    Name,
    Root,
    Port,
    User,
}

const BASE_FILE: &str = "base.yml";
const INSTANCES_DIR: &str = "instances";
const LEGACY_SINGLE_FILE: &str = "instances.yml";

/// 实例配置的最新落盘版本。旧版本只保留解析，写入永远用最新格式。
pub const LATEST_VERSION: u32 = 2;

/// 配置解析器：每个磁盘格式版本一个实现，向上统一成 `Instance`。
trait ConfigParser {
    fn parse(&self, text: &str) -> Result<Instance>;
    fn write(&self, inst: &Instance) -> Result<String>;
}

fn parser_for(version: u32) -> Option<&'static dyn ConfigParser> {
    match version {
        1 => Some(&FlatV1Parser),
        2 => Some(&GroupedV2Parser),
        _ => None,
    }
}

/// 只嗅探版本号；缺省或探测失败一律按 v1（旧扁平格式没有 version 字段）。
#[derive(Debug, Deserialize)]
struct VersionProbe {
    #[serde(default = "default_version")]
    version: u32,
}

fn default_version() -> u32 {
    1
}

/// 统一入口：嗅探版本 → 分派解析器 → `Instance`。
pub fn parse_instance(text: &str) -> Result<Instance> {
    let version = serde_yaml::from_str::<VersionProbe>(text)
        .map(|p| p.version)
        .unwrap_or_else(|_| default_version());
    let parser = parser_for(version)
        .with_context(|| format!("不支持的配置版本：{version}（最高支持 {LATEST_VERSION}）"))?;
    parser.parse(text)
}

/// 用最新版本格式序列化实例，供落盘与配置页预览共用。
pub fn instance_to_yaml(inst: &Instance) -> Result<String> {
    parser_for(LATEST_VERSION)
        .expect("LATEST_VERSION 必须有对应解析器")
        .write(inst)
}

// ---------- v1：历史扁平格式（无版本信封） ----------

struct FlatV1Parser;

impl ConfigParser for FlatV1Parser {
    fn parse(&self, text: &str) -> Result<Instance> {
        serde_yaml::from_str(text).context("解析配置失败")
    }
    fn write(&self, inst: &Instance) -> Result<String> {
        to_yaml(inst)
    }
}

// ---------- v2：分组层级格式（version + instance/connect/paths/behavior） ----------

struct GroupedV2Parser;

#[derive(Debug, Serialize, Deserialize)]
struct GroupedV2File {
    version: u32,
    instance: GroupedV2Instance,
}

#[derive(Debug, Serialize, Deserialize)]
struct GroupedV2Instance {
    id: String,
    name: String,
    kind: DbKind,
    connect: GroupedV2Connect,
    paths: GroupedV2Paths,
    behavior: GroupedV2Behavior,
}

#[derive(Debug, Serialize, Deserialize)]
struct GroupedV2Connect {
    port: u16,
    user: String,
    #[serde(default)]
    password: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GroupedV2Paths {
    root: PathBuf,
    #[serde(default)]
    data_dir: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
struct GroupedV2Behavior {
    #[serde(default)]
    auto_start: bool,
    #[serde(default)]
    port_is_custom: bool,
}

impl From<&Instance> for GroupedV2Instance {
    fn from(inst: &Instance) -> Self {
        Self {
            id: inst.id.clone(),
            name: inst.name.clone(),
            kind: inst.kind,
            connect: GroupedV2Connect {
                port: inst.port,
                user: inst.user.clone(),
                password: inst.password.clone(),
            },
            paths: GroupedV2Paths {
                root: inst.root.clone(),
                data_dir: inst.data_dir.clone(),
            },
            behavior: GroupedV2Behavior {
                auto_start: inst.auto_start,
                port_is_custom: inst.port_is_custom,
            },
        }
    }
}

impl From<GroupedV2Instance> for Instance {
    fn from(v: GroupedV2Instance) -> Self {
        Self {
            id: v.id,
            name: v.name,
            kind: v.kind,
            root: v.paths.root,
            data_dir: v.paths.data_dir,
            port: v.connect.port,
            user: v.connect.user,
            password: v.connect.password,
            auto_start: v.behavior.auto_start,
            port_is_custom: v.behavior.port_is_custom,
        }
    }
}

impl ConfigParser for GroupedV2Parser {
    fn parse(&self, text: &str) -> Result<Instance> {
        let file: GroupedV2File = serde_yaml::from_str(text).context("解析配置失败")?;
        Ok(file.instance.into())
    }
    fn write(&self, inst: &Instance) -> Result<String> {
        Ok(render_v2(inst))
    }
}

/// 手工渲染 v2 格式：serde_yaml 不支持输出注释，而字段集合固定且有限，
/// 用模板生成带注释的 YAML；注释是合法 YAML 语法，仍可按 v2 结构解析读回。
fn render_v2(inst: &Instance) -> String {
    let mut out = String::new();
    out.push_str("# 数据库实例配置文件（程序自动生成，可手工编辑后重新打开生效）\n");
    out.push_str("# version 由程序维护，请勿修改；各字段含义见其上方的注释。\n\n");
    out.push_str(&format!("version: {}\n\n", LATEST_VERSION));
    out.push_str("instance:\n");
    out.push_str(&kv(
        2,
        "id",
        &yml_scalar(&inst.id),
        "实例唯一标识，勿改",
    ));
    out.push_str(&kv(
        2,
        "name",
        &yml_scalar(&inst.name),
        "实例显示名称",
    ));
    out.push_str(&kv(
        2,
        "kind",
        &yml_scalar(&inst.kind),
        "数据库类型：MySql / Postgres",
    ));
    out.push('\n');
    out.push_str("  # ---------- 连接 ----------\n");
    out.push_str("  connect:\n");
    out.push_str(&kv(4, "port", &inst.port.to_string(), "监听端口"));
    out.push_str(&kv(4, "user", &yml_scalar(&inst.user), "连接用户名"));
    match &inst.password {
        Some(p) => out.push_str(&kv(4, "password", &yml_scalar(p), "密码（明文保存）")),
        None => out.push_str(&kv(4, "password", "~", "密码（未设置）")),
    }
    out.push('\n');
    out.push_str("  # ---------- 路径 ----------\n");
    out.push_str("  paths:\n");
    out.push_str(&kv(
        4,
        "root",
        &yml_scalar(&inst.root),
        "数据库程序根目录",
    ));
    out.push_str(&kv(
        4,
        "data_dir",
        &yml_scalar(&inst.data_dir),
        "数据目录（空 = 使用默认目录）",
    ));
    out.push('\n');
    out.push_str("  # ---------- 行为 ----------\n");
    out.push_str("  behavior:\n");
    out.push_str(&kv(
        4,
        "auto_start",
        &inst.auto_start.to_string(),
        "程序启动时自动启动该实例",
    ));
    out.push_str(&kv(
        4,
        "port_is_custom",
        &inst.port_is_custom.to_string(),
        "用户是否手动改过端口",
    ));
    out
}

/// 标量转 YAML 文本：由 serde_yaml 决定是否加引号，规避手工转义。
fn yml_scalar<T: Serialize>(value: &T) -> String {
    serde_yaml::to_string(value)
        .expect("标量序列化不会失败")
        .trim_end()
        .to_string()
}

/// 一行 `name: value`，注释独占一行放在其上方。
/// 注释不与值同行：避免值内紧贴 `#` 时被 YAML 并入普通标量。
fn kv(indent: usize, name: &str, value: &str, comment: &str) -> String {
    let pad = " ".repeat(indent);
    format!("{pad}# {comment}\n{pad}{name}: {value}\n")
}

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
            let inst = parse_instance(&text)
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

/// 实例配置目录的轻量签名（文件名 + 修改时间组合哈希）。
/// 主循环定期比对，用于检测对手动编辑 configs/*.yml 的改动。目录不存在时返回 None。
pub fn instances_signature() -> Option<u64> {
    let dir = instances_dir().ok()?;
    if !dir.is_dir() {
        return None;
    }
    let mut entries: Vec<(String, u64)> = Vec::new();
    for entry in fs::read_dir(&dir).ok()?.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("yml") {
            continue;
        }
        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        entries.push((name, mtime));
    }
    entries.sort();
    // FNV-1a 组合哈希：只用于变化检测，不要求密码学强度。
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (name, mtime) in &entries {
        for b in name.bytes().chain(mtime.to_le_bytes()) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    Some(hash)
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
        write_text_atomic(&path, instance_to_yaml(inst)?)?;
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

/// 与落盘文件共用同一套序列化格式，供配置页只读预览使用。
pub fn to_yaml<T: Serialize>(value: &T) -> Result<String> {
    serde_yaml::to_string(value).context("序列化配置失败")
}

/// 配置页只读预览的轻量校验。数据目录允许为空（使用数据库默认目录）。
pub fn validate_instance(inst: &Instance) -> Result<(), ConfigIssue> {
    if inst.name.trim().is_empty() {
        return Err(ConfigIssue::Name);
    }
    if inst.root.as_os_str().is_empty() || !inst.root.is_dir() {
        return Err(ConfigIssue::Root);
    }
    if inst.port == 0 {
        return Err(ConfigIssue::Port);
    }
    if inst.user.trim().is_empty() {
        return Err(ConfigIssue::User);
    }
    Ok(())
}

fn write_yaml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = to_yaml(value)?;
    write_text_atomic(path, text)
}

fn write_text_atomic(path: &Path, text: String) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DbKind;

    fn sample() -> Instance {
        Instance {
            id: "cfg-1".into(),
            name: "local".into(),
            kind: DbKind::MySql,
            root: std::env::temp_dir(),
            data_dir: PathBuf::new(),
            port: 3306,
            user: "root".into(),
            password: Some("secret".into()),
            auto_start: false,
            port_is_custom: false,
        }
    }

    #[test]
    fn yml_preview_round_trips_instance() {
        let inst = sample();
        let yaml = instance_to_yaml(&inst).expect("serialize instance");
        assert!(yaml.contains("version: 2"), "落盘格式应带版本信封：\n{yaml}");
        assert!(yaml.contains("# "), "落盘格式应带注释：\n{yaml}");
        assert!(yaml.starts_with('#'), "文件头应有说明注释：\n{yaml}");
        let back = parse_instance(&yaml).expect("parse instance yaml");

        assert_eq!(back.id, inst.id);
        assert_eq!(back.kind, inst.kind);
        assert_eq!(back.port, inst.port);
        assert_eq!(back.password.as_deref(), Some("secret"));
        assert!(!back.port_is_custom);
    }

    #[test]
    fn v1_flat_file_parses_without_version_field() {
        let inst = sample();
        let yaml = to_yaml(&inst).expect("serialize flat v1");
        let back = parse_instance(&yaml).expect("parse v1 yaml");
        assert_eq!(back, inst);
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let text = "version: 99\ninstance:\n  id: x\n";
        assert!(parse_instance(text).is_err());
    }

    #[test]
    fn validate_instance_reports_first_issue() {
        let mut inst = sample();
        inst.name.clear();
        assert_eq!(validate_instance(&inst), Err(ConfigIssue::Name));

        inst = sample();
        inst.root = PathBuf::from("");
        assert_eq!(validate_instance(&inst), Err(ConfigIssue::Root));

        inst = sample();
        inst.port = 0;
        assert_eq!(validate_instance(&inst), Err(ConfigIssue::Port));

        inst = sample();
        inst.user.clear();
        assert_eq!(validate_instance(&inst), Err(ConfigIssue::User));
    }
}

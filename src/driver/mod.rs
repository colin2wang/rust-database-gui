use std::ffi::OsString;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Result, bail};

use crate::model::DbKind;

/// 一次进程启动所需的全部信息。program 必须是绝对路径。
#[derive(Clone, Debug)]
pub struct SpawnSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, OsString)>,
}

impl SpawnSpec {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: vec![],
            cwd: None,
            env: vec![],
        }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }
}

/// 新增数据库只需实现本 trait，并在 registry() 中注册。
pub trait DbDriver: Send + Sync {
    fn kind(&self) -> DbKind;
    // 扩展点：协议级健康检查/端口回填时启用，当前 UI 使用 DbKind::default_port()。
    #[allow(dead_code)]
    fn default_port(&self) -> u16;

    /// 默认数据目录（实例未指定 data_dir 时使用）：MySQL = basedir/data；PG = PGDATA 环境变量或 _console/data。
    fn default_data_dir(&self, root: &Path) -> PathBuf;
    /// 生效数据目录：用户指定的 data_dir 优先，留空时回落到各驱动默认值。
    fn effective_data_dir(&self, inst: &crate::model::Instance) -> PathBuf;

    /// 检查 root 是否是本驱动的合法解压根目录，成功返回版本字符串。
    fn detect(&self, root: &Path) -> Result<Option<String>>;

    /// 幂等：创建 _console/{data,logs}、生成配置文件、必要时执行首次初始化。
    fn prepare(&self, inst: &crate::model::Instance, emit: &dyn Fn(String)) -> Result<()>;

    /// 前台长驻进程的启动规格（stdout/stderr 由 Engine 统一接管）。
    fn start_spec(&self, inst: &crate::model::Instance) -> Result<SpawnSpec>;

    /// 优雅停止的短命客户端命令规格；返回 None 表示由 Engine 直接发信号。
    fn stop_spec(&self, inst: &crate::model::Instance) -> Result<Option<SpawnSpec>>;

    /// 运行态探测，不得阻塞超过 500ms。
    // 扩展点：后续用 mysqladmin ping / pg_isready 替换端口探测时启用。
    #[allow(dead_code)]
    fn probe(&self, inst: &crate::model::Instance) -> Result<bool>;
}

pub fn registry() -> Vec<Box<dyn DbDriver>> {
    vec![
        Box::new(mysql::MySqlDriver),
        Box::new(postgres::PostgresDriver),
        // 扩展点：Box::new(redis::RedisDriver), ...
    ]
}

pub fn driver_for(kind: DbKind) -> Box<dyn DbDriver> {
    registry()
        .into_iter()
        .find(|d| d.kind() == kind)
        .expect("每个 DbKind 必须有对应驱动实现")
}

/// 按目录内容自动识别类型；都不匹配时返回带原因的错误。
pub fn auto_detect(root: &Path) -> Result<(DbKind, Option<String>)> {
    let mut reasons = Vec::new();
    for d in registry() {
        match d.detect(root) {
            Ok(Some(version)) => return Ok((d.kind(), Some(version))),
            Ok(None) => reasons.push(format!("{}：未找到可执行文件", d.kind().label())),
            Err(e) => reasons.push(format!("{}：{}", d.kind().label(), e)),
        }
    }
    bail!(
        "未识别为受支持的数据库解压根目录：{}；当前目录 = {}",
        reasons.join("；"),
        root.display()
    )
}

pub mod mysql;
pub mod postgres;

// ---------- 通用辅助 ----------
pub fn console_dir(inst: &crate::model::Instance) -> PathBuf {
    inst.root.join("_console")
}

pub fn logs_dir(inst: &crate::model::Instance) -> PathBuf {
    console_dir(inst).join("logs")
}

pub fn bin(inst: &crate::model::Instance, exe: &str) -> PathBuf {
    let name = if cfg!(windows) {
        format!("{exe}.exe")
    } else {
        exe.to_string()
    };
    inst.root.join("bin").join(name)
}

pub fn path_for_config(p: &Path) -> String {
    // MySQL my.ini 中路径必须用正斜杠，反斜杠会被当成转义符。
    p.to_string_lossy().replace('\\', "/")
}

/// 子进程输出优先按 UTF-8 解码，失败时按 GBK（Windows 简体中文代码页 936）解码。
pub fn decode_output(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GBK.decode(bytes);
            cow.into_owned()
        }
    }
}

/// 默认/生效数据目录：逻辑在各驱动的 default_data_dir / effective_data_dir 中实现。
pub fn default_data_dir(kind: DbKind, root: &Path) -> PathBuf {
    driver_for(kind).default_data_dir(root)
}

pub fn effective_data_dir(inst: &crate::model::Instance) -> PathBuf {
    driver_for(inst.kind).effective_data_dir(inst)
}

pub fn run_version(program: &Path) -> Result<String> {
    let mut cmd = Command::new(program);
    cmd.arg("--version");
    hide_console(&mut cmd);
    let out = cmd.output()?;
    let stdout = decode_output(&out.stdout);
    let stderr = decode_output(&out.stderr);
    let s = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    let line = s.lines().next().unwrap_or("unknown").trim();
    Ok(clean_version(line).unwrap_or_else(|| line.to_string()))
}

/// 从 `--version` 首行提取纯版本号，去掉 Windows 上 exe 全路径等前缀。
/// MySQL: `D:\...\mysqld.exe  Ver 8.0.44 for Win64 on x86_64 (...)` -> `8.0.44`
/// PG:    `postgres (PostgreSQL) 16.3` -> `16.3`
fn clean_version(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if let Some(v) = lower
        .find(" ver ")
        .and_then(|pos| first_version(&line[pos + 5..]))
    {
        return Some(v);
    }
    let tail = lower.rfind(".exe").map(|p| &line[p + 4..]).unwrap_or(line);
    first_version(tail).or_else(|| first_version(line))
}

fn first_version(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 >= b.len() || b[i] != b'.' || !b[i + 1].is_ascii_digit() {
            continue;
        }
        i += 1;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        let mut token = &s[start..i];
        while token.ends_with('.') {
            token = &token[..token.len() - 1];
        }
        return Some(token.to_string());
    }
    None
}

pub fn port_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// 隐藏黑框并使用独立进程组；不能用 DETACHED_PROCESS，否则管道无法稳定捕获。
pub(crate) fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        cmd.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_paths_use_forward_slash() {
        let p = Path::new(r"C:\db test\mysql\bin");
        assert_eq!(path_for_config(p), "C:/db test/mysql/bin");
    }

    #[test]
    fn version_output_strips_exe_path() {
        let mysql = r"D:\Software\Databases\mysql-8.0.44-winx64\bin\mysqld.exe  Ver 8.0.44 for Win64 on x86_64 (MySQL Community Server - GPL)";
        assert_eq!(clean_version(mysql).as_deref(), Some("8.0.44"));
        assert_eq!(
            clean_version("postgres (PostgreSQL) 16.3").as_deref(),
            Some("16.3")
        );
        assert_eq!(
            clean_version("mysqld.exe Ver 5.7.44-log").as_deref(),
            Some("5.7.44")
        );
        assert_eq!(clean_version("unknown").as_deref(), None);
    }

    #[test]
    fn auto_detect_rejects_empty_dir() {
        let dir = std::env::temp_dir().join(format!("db-console-no-db-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let result = auto_detect(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_err());
    }

    /// 可选集成测试：设置 DB_CONSOLE_TEST_ROOT 为真实解压根目录后才会执行。
    #[test]
    fn auto_detect_real_root_if_provided() {
        let Ok(root) = std::env::var("DB_CONSOLE_TEST_ROOT") else {
            return;
        };
        let (kind, version) = auto_detect(Path::new(&root)).unwrap();
        assert!(version.is_none() || !version.unwrap().is_empty());
        assert!(matches!(kind, DbKind::MySql | DbKind::Postgres));
    }
}

use std::path::PathBuf;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DbKind {
    MySql,
    Postgres,
}

impl DbKind {
    pub fn label(self) -> &'static str {
        match self {
            DbKind::MySql => "MySQL",
            DbKind::Postgres => "PostgreSQL",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            DbKind::MySql => 3306,
            DbKind::Postgres => 5432,
        }
    }
    // 扩展点：新增数据库在此追加，并在 driver::registry() 注册。
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Error(String),
}

impl RunState {
    pub fn busy(&self) -> bool {
        matches!(self, RunState::Starting | RunState::Stopping)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub kind: DbKind,
    pub root: PathBuf,
    pub data_dir: PathBuf,
    pub port: u16,
    pub user: String,
    pub password: Option<String>,
    pub auto_start: bool,
    /// 用户是否手动改过端口；为 true 时重新识别不会覆盖端口。
    #[serde(default)]
    pub port_is_custom: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Raw,
    Info,
    Warn,
    Error,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Stdout,
    Stderr,
    System,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub ts: DateTime<Local>,
    pub stream: StreamKind,
    pub level: LogLevel,
    pub text: String,
}

impl LogLine {
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            ts: Local::now(),
            stream: StreamKind::System,
            level: LogLevel::System,
            text: text.into(),
        }
    }
}

/// 识别请求的目标：来自添加表单的草稿（携带草稿 id，用于丢弃迟到事件），还是某个已存实例。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetectTarget {
    Draft(String),
    Instance(String),
}

impl DetectTarget {
    pub fn id(&self) -> &str {
        match self {
            DetectTarget::Draft(id) | DetectTarget::Instance(id) => id,
        }
    }
}

// ---------- UI -> Engine ----------
pub enum Command {
    Detect { target: DetectTarget, root: PathBuf },
    Prepare { id: String },
    Start { id: String },
    Stop { id: String },
    Restart { id: String },
    UpdateInstance { instance: Instance },
    RemoveInstance { id: String },
    ShutdownAll,
}

// ---------- Engine -> UI ----------
pub enum Event {
    Detected {
        target: DetectTarget,
        kind: Option<DbKind>,
        version: Option<String>,
        error: Option<String>,
    },
    State {
        id: String,
        state: RunState,
        detail: Option<String>,
    },
    Log {
        id: String,
        line: LogLine,
    },
    // 扩展点：引擎级不可恢复错误时构造，当前统一走 State(Error)。
    #[allow(dead_code)]
    Fatal {
        id: String,
        message: String,
    },
}

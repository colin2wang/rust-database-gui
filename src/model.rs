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
    pub fn label(&self) -> &str {
        match self {
            RunState::Stopped => "已停止",
            RunState::Starting => "启动中",
            RunState::Running => "运行中",
            RunState::Stopping => "停止中",
            RunState::Error(_) => "错误",
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, RunState::Starting | RunState::Stopping)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

// ---------- UI -> Engine ----------
pub enum Command {
    Detect { id: String, root: PathBuf },
    Prepare { id: String },
    Start { id: String },
    Stop { id: String },
    Restart { id: String },
    UpdateInstance { instance: Instance },
    ShutdownAll,
    // 扩展点：AddInstance / RemoveInstance
}

// ---------- Engine -> UI ----------
pub enum Event {
    Detected {
        id: String,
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

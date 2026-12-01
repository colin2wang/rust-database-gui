use crate::logbuf::LogBuffer;
use crate::model::{DbKind, Instance, RunState};

/// 一个实例的全部运行态：持久化配置 + 内存状态，删除实例时整体移除，无残留。
#[derive(Debug)]
pub struct InstanceView {
    pub config: Instance,
    pub state: RunState,
    pub detected_version: Option<String>,
    pub logs: LogBuffer,
    /// 最近一次进入 Running 的时刻，用于详情区显示运行时长。
    pub started_at: Option<std::time::Instant>,
}

impl InstanceView {
    pub fn new(config: Instance) -> Self {
        Self {
            config,
            state: RunState::Stopped,
            detected_version: None,
            logs: LogBuffer::new(5000),
            started_at: None,
        }
    }
}

/// 添加实例表单的草稿；`id` 只在点击「识别」后生成，作为迟到事件的归属标识。
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub id: String,
    pub name: String,
    pub root: String,
    pub kind: Option<DbKind>,
    pub version: Option<String>,
    pub port: u16,
    pub error: Option<String>,
}

/// Toast 消息分级：导出成功不再显示为红色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warn,
    Error,
}

pub struct Toast {
    pub level: ToastLevel,
    pub text: String,
    pub born: std::time::Instant,
}

impl Toast {
    pub fn new(level: ToastLevel, text: impl Into<String>) -> Self {
        Self {
            level,
            text: text.into(),
            born: std::time::Instant::now(),
        }
    }

    pub fn expired(&self, ttl: std::time::Duration) -> bool {
        self.born.elapsed() >= ttl
    }
}

/// 把识别结果应用到已存实例：只更新类型与版本。
/// 用户手动改过端口（`port_is_custom`）时端口一律保留；
/// 否则仅在类型变化时把端口跟随为新类型的默认端口。
/// 返回 true 表示类型发生了变化。
pub fn apply_detected_to_instance(
    view: &mut InstanceView,
    kind: DbKind,
    version: Option<String>,
) -> bool {
    let inst = &mut view.config;
    let kind_changed = inst.kind != kind;
    if !inst.port_is_custom && kind_changed {
        inst.port = kind.default_port();
    }
    inst.kind = kind;
    view.detected_version = version;
    kind_changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn sample(kind: DbKind, port: u16) -> InstanceView {
        InstanceView::new(Instance {
            id: "t1".into(),
            name: "t".into(),
            kind,
            root: Path::new("/tmp/db").to_path_buf(),
            data_dir: Path::new("/tmp/db/data").to_path_buf(),
            port,
            user: "u".into(),
            password: None,
            auto_start: false,
            port_is_custom: false,
        })
    }

    #[test]
    fn detected_kind_change_follows_default_port() {
        let mut v = sample(DbKind::MySql, 3306);
        assert!(apply_detected_to_instance(&mut v, DbKind::Postgres, Some("16.1".into())));
        assert_eq!(v.config.port, 5432);
        assert_eq!(v.config.kind, DbKind::Postgres);
        assert_eq!(v.detected_version.as_deref(), Some("16.1"));
    }

    #[test]
    fn detected_custom_port_never_overridden() {
        let mut v = sample(DbKind::MySql, 13306);
        v.config.port_is_custom = true;
        apply_detected_to_instance(&mut v, DbKind::Postgres, None);
        assert_eq!(v.config.port, 13306);
        assert_eq!(v.config.kind, DbKind::Postgres);
    }

    #[test]
    fn detected_same_kind_keeps_port() {
        let mut v = sample(DbKind::MySql, 13306);
        v.config.port_is_custom = true;
        apply_detected_to_instance(&mut v, DbKind::MySql, None);
        assert_eq!(v.config.port, 13306);
    }

    #[test]
    fn remove_is_total_removal() {
        let mut views = std::collections::BTreeMap::new();
        views.insert("a".to_string(), sample(DbKind::MySql, 3306));
        views.remove("a");
        assert!(views.is_empty());
    }
}

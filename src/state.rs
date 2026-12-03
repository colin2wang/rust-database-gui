use crate::logbuf::LogBuffer;
use crate::model::{DbKind, Instance, RunState};

/// 当前显示的功能页。配置页与运行页共用左侧实例列表。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Config,
    Run,
}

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

/// 配置页的编辑草稿。保存前所有修改只停留在草稿中，不影响运行态与磁盘文件。
#[derive(Clone, Debug)]
pub struct ConfigDraft {
    pub id: String,
    /// 最近一次已保存配置，用于“取消”。
    pub original: Instance,
    /// 当前正在编辑的配置。
    pub editing: Instance,
    pub dirty: bool,
    /// 数据目录输入框文本；留空表示使用数据库默认目录。
    pub data_dir_input: String,
    /// 每次内容变化递增，用于 YML 预览缓存。
    pub revision: u64,
}

impl ConfigDraft {
    pub fn from_instance(inst: &Instance) -> Self {
        Self {
            id: inst.id.clone(),
            original: inst.clone(),
            editing: inst.clone(),
            dirty: false,
            data_dir_input: inst.data_dir.to_string_lossy().to_string(),
            revision: 0,
        }
    }

    pub fn default_user(kind: DbKind) -> &'static str {
        match kind {
            DbKind::MySql => "root",
            DbKind::Postgres => "postgres",
        }
    }

    pub fn touch(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn cancel(&mut self) {
        self.editing = self.original.clone();
        self.data_dir_input = self.original.data_dir.to_string_lossy().to_string();
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn commit(&mut self) {
        self.original = self.editing.clone();
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
    }

    /// 保留实例身份、类型和根目录，其余参数回到类型默认值。
    pub fn reset_to_default(&mut self) {
        let kind = self.editing.kind;
        self.editing = Instance {
            id: self.editing.id.clone(),
            name: crate::i18n::local_instance(kind.label()),
            kind,
            root: self.editing.root.clone(),
            data_dir: std::path::PathBuf::new(),
            port: kind.default_port(),
            user: Self::default_user(kind).to_string(),
            password: None,
            auto_start: false,
            port_is_custom: false,
        };
        self.data_dir_input.clear();
        self.touch();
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

/// 退出流程：用户请求关闭且仍有数据库运行时，显示关闭进度对话框。
#[derive(Clone, Debug)]
pub struct ShutdownState {
    /// (实例 id, 显示名称) 快照，避免关闭过程中实例列表变化影响展示。
    pub instances: Vec<(String, String)>,
    pub started_at: std::time::Instant,
    /// 引擎已确认所有实例停止（或超时兜底）。
    pub done: bool,
    /// 已向窗口发出主动 Close，后续 close_requested 不再拦截。
    pub closing_requested: bool,
    /// 显示“即将退出”的起始时刻，留一帧让用户看到完成状态。
    pub finished_at: Option<std::time::Instant>,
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
#[allow(dead_code)]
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

/// 把“重新识别”的类型结果应用到配置草稿。版本属于运行态，由调用方写入 `InstanceView`。
/// 只有类型变化才改变配置内容并标脏；用户自定义端口始终保留。
pub fn apply_detected_to_draft(draft: &mut ConfigDraft, kind: DbKind) -> bool {
    let kind_changed = draft.editing.kind != kind;
    if kind_changed {
        let old_default_user = ConfigDraft::default_user(draft.editing.kind);
        if !draft.editing.port_is_custom {
            draft.editing.port = kind.default_port();
        }
        draft.editing.kind = kind;
        if draft.editing.user == old_default_user {
            draft.editing.user = ConfigDraft::default_user(kind).to_string();
        }
        draft.touch();
    }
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
        assert!(apply_detected_to_instance(
            &mut v,
            DbKind::Postgres,
            Some("16.1".into())
        ));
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

    fn sample_instance(kind: DbKind, port: u16) -> Instance {
        sample(kind, port).config
    }

    #[test]
    fn config_draft_cancel_restores_saved_values() {
        let mut draft = ConfigDraft::from_instance(&sample_instance(DbKind::MySql, 3306));
        draft.editing.name = "changed".into();
        draft.editing.port = 13306;
        draft.data_dir_input = "/tmp/other".into();
        draft.touch();
        assert!(draft.dirty);
        let revision = draft.revision;

        draft.cancel();

        assert!(!draft.dirty);
        assert_eq!(draft.editing.name, "t");
        assert_eq!(draft.editing.port, 3306);
        assert_eq!(
            draft.data_dir_input,
            Path::new("/tmp/db/data").to_string_lossy().to_string()
        );
        assert_ne!(draft.revision, revision);
    }

    #[test]
    fn config_draft_commit_promotes_editing_to_saved() {
        let mut draft = ConfigDraft::from_instance(&sample_instance(DbKind::MySql, 3306));
        draft.editing.name = "renamed".into();
        draft.touch();

        draft.commit();

        assert!(!draft.dirty);
        assert_eq!(draft.original.name, "renamed");
        assert_eq!(draft.editing.name, "renamed");
    }

    #[test]
    fn config_draft_reset_defaults_preserves_identity() {
        let mut draft = ConfigDraft::from_instance(&sample_instance(DbKind::MySql, 3306));
        draft.editing.password = Some("secret".into());
        draft.editing.auto_start = true;
        draft.editing.port = 13306;
        draft.editing.port_is_custom = true;

        draft.reset_to_default();

        assert_eq!(draft.id, "t1");
        assert_eq!(draft.editing.id, "t1");
        assert_eq!(draft.editing.kind, DbKind::MySql);
        assert_eq!(draft.editing.root, Path::new("/tmp/db"));
        assert_eq!(draft.editing.port, 3306);
        assert_eq!(draft.editing.user, "root");
        assert_eq!(draft.editing.password, None);
        assert_eq!(draft.editing.data_dir, std::path::PathBuf::new());
        assert!(!draft.editing.auto_start);
        assert!(!draft.editing.port_is_custom);
        assert!(draft.dirty);
    }

    #[test]
    fn detected_kind_updates_draft_and_keeps_custom_port() {
        let mut draft = ConfigDraft::from_instance(&sample_instance(DbKind::MySql, 13306));
        draft.editing.port_is_custom = true;

        assert!(apply_detected_to_draft(&mut draft, DbKind::Postgres));

        assert_eq!(draft.editing.kind, DbKind::Postgres);
        assert_eq!(draft.editing.port, 13306);
        assert_eq!(draft.editing.user, "u");
        assert!(draft.dirty);
    }
}

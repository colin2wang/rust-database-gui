mod en;
mod ja;
mod zh;

use crate::config::ConfigIssue;
use crate::model::{LogLevel, RunState};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
    Ja,
}

static LANG: AtomicU8 = AtomicU8::new(0); // 默认中文

pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Ja,
        _ => Lang::Zh,
    }
}

pub fn set_lang(l: Lang) {
    LANG.store(
        match l {
            Lang::Zh => 0,
            Lang::En => 1,
            Lang::Ja => 2,
        },
        Ordering::Relaxed,
    );
}

/// 语言自身名称（切换按钮用，不翻译）
pub fn lang_name(l: Lang) -> &'static str {
    match l {
        Lang::Zh => "中文",
        Lang::En => "English",
        Lang::Ja => "日本語",
    }
}

/// 当前语言的全部文案
pub fn t() -> &'static Strings {
    match lang() {
        Lang::Zh => &zh::S,
        Lang::En => &en::S,
        Lang::Ja => &ja::S,
    }
}

/// 运行状态文案（随语言切换）
pub fn state_label(state: &RunState) -> &'static str {
    let s = t();
    match state {
        RunState::Stopped => s.state_stopped,
        RunState::Starting => s.state_starting,
        RunState::Running => s.state_running,
        RunState::Stopping => s.state_stopping,
        RunState::Error(_) => s.state_error,
    }
}

/// 日志级别文案（随语言切换）
pub fn level_text(level: LogLevel) -> &'static str {
    let s = t();
    match level {
        LogLevel::Raw => s.level_all,
        LogLevel::Info => s.level_info,
        LogLevel::Warn => s.level_warn,
        LogLevel::Error => s.level_error,
        LogLevel::System => s.level_system,
    }
}

// ---------- 带参数的文案 ----------

pub fn count(n: usize) -> String {
    match lang() {
        Lang::Zh => format!("{} 个", n),
        Lang::En => format!("{} instance(s)", n),
        Lang::Ja => format!("{} 件", n),
    }
}

pub fn rows_shown(shown: usize, total: usize) -> String {
    match lang() {
        Lang::Zh => format!("显示 {} / 共 {} 行", shown, total),
        Lang::En => format!("Showing {} of {} lines", shown, total),
        Lang::Ja => format!("{} / {} 行を表示", shown, total),
    }
}

pub fn running(sec: u64) -> String {
    match lang() {
        Lang::Zh => {
            if sec >= 60 {
                format!("已运行 {}分{:02}秒", sec / 60, sec % 60)
            } else {
                format!("已运行 {} 秒", sec)
            }
        }
        Lang::En => format!("Up {}m{:02}s", sec / 60, sec % 60),
        Lang::Ja => {
            if sec >= 60 {
                format!("実行中 {}分{:02}秒", sec / 60, sec % 60)
            } else {
                format!("実行中 {} 秒", sec)
            }
        }
    }
}

pub fn export_ok(path: &str) -> String {
    match lang() {
        Lang::Zh => format!("日志已导出：{}", path),
        Lang::En => format!("Log exported: {}", path),
        Lang::Ja => format!("ログをエクスポートしました: {}", path),
    }
}

pub fn export_fail(e: &str) -> String {
    match lang() {
        Lang::Zh => format!("导出日志失败：{}", e),
        Lang::En => format!("Failed to export log: {}", e),
        Lang::Ja => format!("ログのエクスポートに失敗: {}", e),
    }
}

pub fn save_fail(e: &str) -> String {
    match lang() {
        Lang::Zh => format!("保存配置失败：{}", e),
        Lang::En => format!("Failed to save config: {}", e),
        Lang::Ja => format!("設定の保存に失敗: {}", e),
    }
}

pub fn yaml_lines(n: usize) -> String {
    match lang() {
        Lang::Zh => format!("共 {} 行", n),
        Lang::En => format!("{} lines", n),
        Lang::Ja => format!("{} 行", n),
    }
}

pub fn config_issue(issue: ConfigIssue) -> String {
    match (lang(), issue) {
        (Lang::Zh, ConfigIssue::Name) => "名称不能为空".to_string(),
        (Lang::Zh, ConfigIssue::Root) => "根目录不存在或不可用".to_string(),
        (Lang::Zh, ConfigIssue::Port) => "端口必须在 1–65535 之间".to_string(),
        (Lang::Zh, ConfigIssue::User) => "用户不能为空".to_string(),
        (Lang::En, ConfigIssue::Name) => "Name cannot be empty".to_string(),
        (Lang::En, ConfigIssue::Root) => "Root directory is missing or invalid".to_string(),
        (Lang::En, ConfigIssue::Port) => "Port must be between 1 and 65535".to_string(),
        (Lang::En, ConfigIssue::User) => "User cannot be empty".to_string(),
        (Lang::Ja, ConfigIssue::Name) => "名前は必須です".to_string(),
        (Lang::Ja, ConfigIssue::Root) => "ルートディレクトリが無効です".to_string(),
        (Lang::Ja, ConfigIssue::Port) => "ポートは 1〜65535 の範囲で指定してください".to_string(),
        (Lang::Ja, ConfigIssue::User) => "ユーザーは必須です".to_string(),
    }
}

pub fn port_adjust(p: u16) -> String {
    match lang() {
        Lang::Zh => format!("端口冲突，已自动调整为 {}", p),
        Lang::En => format!("Port conflict, auto-adjusted to {}", p),
        Lang::Ja => format!("ポート競合のため {} に自動調整しました", p),
    }
}

/// 默认实例名（如「本地 MySQL」）
pub fn local_instance(kind_label: &str) -> String {
    match lang() {
        Lang::Zh => format!("本地 {}", kind_label),
        Lang::En => format!("Local {}", kind_label),
        Lang::Ja => format!("ローカル {}", kind_label),
    }
}

/// 全部静态 UI 文案
pub struct Strings {
    pub app_title: &'static str,
    pub add_instance: &'static str,
    pub safety_hint: &'static str,
    // 添加实例 Modal
    pub add_instance_title: &'static str,
    pub pick_root_label: &'static str,
    pub browse: &'static str,
    pub no_dir: &'static str,
    pub detect_btn: &'static str,
    pub detecting: &'static str,
    pub reselect: &'static str,
    pub instance_name: &'static str,
    pub port: &'static str,
    pub version_unknown: &'static str,
    pub cancel: &'static str,
    pub step_select: &'static str,
    pub step_detect: &'static str,
    pub step_confirm: &'static str,
    // 侧栏
    pub instances: &'static str,
    pub search_hint: &'static str,
    pub delete_instance: &'static str,
    pub none_yet: &'static str,
    pub no_match: &'static str,
    pub deleted_toast: &'static str,
    // 详情
    pub select_first: &'static str,
    pub more: &'static str,
    pub unsaved: &'static str,
    pub conn_addr: &'static str,
    pub data_dir: &'static str,
    pub not_running: &'static str,
    pub default_data: &'static str,
    pub f_name: &'static str,
    pub f_root: &'static str,
    pub f_port: &'static str,
    pub f_user: &'static str,
    pub f_password: &'static str,
    pub f_autostart_hint: &'static str,
    pub hide_pw: &'static str,
    pub show_pw: &'static str,
    pub copy: &'static str,
    pub copy_path: &'static str,
    pub pick_root_dir: &'static str,
    pub pick_data_dir: &'static str,
    pub open: &'static str,
    pub open_dir: &'static str,
    pub reset_default: &'static str,
    pub reset_hint: &'static str,
    pub port_used: &'static str,
    pub port_free: &'static str,
    pub start: &'static str,
    pub stop: &'static str,
    pub restart: &'static str,
    pub initialize: &'static str,
    pub re_detect: &'static str,
    pub save_config: &'static str,
    // 状态
    pub state_stopped: &'static str,
    pub state_starting: &'static str,
    pub state_running: &'static str,
    pub state_stopping: &'static str,
    pub state_error: &'static str,
    // 日志
    pub console_log: &'static str,
    pub select_first_log: &'static str,
    pub export: &'static str,
    pub clear: &'static str,
    pub copy_btn: &'static str,
    pub autoscroll: &'static str,
    pub filter_hint: &'static str,
    pub empty_log: &'static str,
    pub live: &'static str,
    pub paused: &'static str,
    pub font_missing: &'static str,
    pub level_all: &'static str,
    pub level_info: &'static str,
    pub level_warn: &'static str,
    pub level_error: &'static str,
    pub level_system: &'static str,
    // 提示
    pub export_none: &'static str,
    pub copied: &'static str,
    // 配置 / 运行分离
    pub tab_config: &'static str,
    pub tab_run: &'static str,
    pub config_editor: &'static str,
    pub run_status: &'static str,
    pub restore_defaults: &'static str,
    pub config_saved: &'static str,
    pub unsaved_run_hint: &'static str,
    pub group_basic: &'static str,
    pub group_paths: &'static str,
    pub group_connection: &'static str,
    pub group_startup: &'static str,
    pub yaml_preview: &'static str,
    pub yaml_valid: &'static str,
    pub yaml_invalid: &'static str,
    pub wrap_lines: &'static str,
    // 关闭进度对话框
    pub closing_title: &'static str,
    pub closing_hint: &'static str,
    pub closing_progress: &'static str,
    pub closing_stopping: &'static str,
    pub closing_stopped: &'static str,
    pub closing_failed: &'static str,
    pub closing_done: &'static str,
}

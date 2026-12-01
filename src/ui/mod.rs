mod detail;
mod logs;
mod run;
mod sidebar;
mod toast;
mod top;
mod yaml_preview;
pub(crate) mod widgets;

use std::path::Path;

use eframe::egui;

use crate::app::DbConsoleApp;
use crate::state::AppMode;
use crate::theme;

impl DbConsoleApp {
    /// App Shell：固定顶栏 / 固定侧栏 / 中央区。
    /// 详情区按内容自然高度，日志区内部吃掉剩余高度。
    pub fn show_root(&mut self, ctx: &egui::Context) {
        // ---------- 48px 顶栏 ----------
        egui::TopBottomPanel::top("app_bar")
            .exact_height(theme::APP_BAR_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| self.ui_top(ui));

        // ---------- 240px 导航 ----------
        egui::SidePanel::left("nav")
            .exact_width(theme::NAV_W)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| self.ui_instances(ui));

        // ---------- 内容区：按模式只渲染配置页或运行页 ----------
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_APP)
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| match self.mode {
                AppMode::Config => self.ui_config_page(ui),
                AppMode::Run => self.ui_run_page(ui),
            });

        // ---------- 浮层必须最后绘制 ----------
        if self.show_add {
            self.ui_add_modal(ctx);
        }
        self.ui_toast(ctx);
    }
}

pub(crate) fn shorten(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let keep = max.saturating_sub(1);
        format!("{}…", chars[..keep].iter().collect::<String>())
    }
}

pub(crate) fn open_dir(path: &Path) {
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let program = "xdg-open";
    let _ = std::process::Command::new(program).arg(path).spawn();
}

/// 供 app.rs 生成新实例时复用的默认端口冲突调整。
pub(crate) fn adjust_port(taken: &[crate::model::Instance], mut port: u16) -> (u16, bool) {
    let mut adjusted = false;
    while taken.iter().any(|i| i.port == port) && port < u16::MAX {
        port += 1;
        adjusted = true;
    }
    (port, adjusted)
}

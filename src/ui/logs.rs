use eframe::egui;

use super::widgets;
use crate::app::DbConsoleApp;
use crate::model::LogLevel;
use crate::theme;

impl DbConsoleApp {
    /// 终端风格分区：分组工具条 + 单列等宽日志行 + 底部状态条。
    /// 终端底色铺满剩余高度，空状态画在中间。
    pub fn ui_logs(&mut self, ui: &mut egui::Ui) {
        let t = crate::i18n::t();
        let Some(id) = self.selected.clone() else {
            widgets::section(ui, t.console_log, |ui| {
                ui.add(egui::Label::new(
                    egui::RichText::new(t.select_first_log).color(theme::TEXT_MUTED),
                ));
            });
            return;
        };
        if !self.views.contains_key(&id) {
            return;
        }

        let mut export_clicked = false;
        let mut copy_clicked = false;
        let mut clear_clicked = false;

        widgets::section(ui, t.console_log, |ui| {
            // ---------- 工具条：action_row，不再裸 with_layout ----------
            {
                let buf = &mut self.views.get_mut(&id).unwrap().logs;
                widgets::action_row(ui, |ui| {
                    if ui.add(widgets::ghost_button(t.export)).clicked() {
                        export_clicked = true;
                    }
                    if ui.add(widgets::ghost_button(t.clear)).clicked() {
                        clear_clicked = true;
                    }
                    if ui.add(widgets::ghost_button(t.copy_btn)).clicked() {
                        copy_clicked = true;
                    }
                    ui.add_space(theme::SM);
                    ui.checkbox(&mut buf.auto_scroll, t.autoscroll);
                    ui.add_space(theme::SM);
                    egui::ComboBox::from_id_salt(format!("log-level-{id}"))
                        .selected_text(crate::i18n::level_text(buf.level_min))
                        .width(84.0)
                        .show_ui(ui, |ui| {
                            for lv in [
                                LogLevel::Raw,
                                LogLevel::Info,
                                LogLevel::Warn,
                                LogLevel::Error,
                            ] {
                                ui.selectable_value(
                                    &mut buf.level_min,
                                    lv,
                                    crate::i18n::level_text(lv).to_owned(),
                                );
                            }
                        });
                    ui.add_space(theme::SM);
                    ui.add_sized(
                        egui::vec2(150.0, theme::CTRL_H),
                        egui::TextEdit::singleline(&mut buf.filter).hint_text(t.filter_hint),
                    );
                });
            }
            ui.add_space(theme::SM);

            if clear_clicked {
                self.views.get_mut(&id).unwrap().logs.lines.clear();
            }

            // ---------- 之后全程只读 ----------
            let buf = &self.views[&id].logs;
            if copy_clicked && let Some(text) = export_text(buf) {
                ui.ctx().copy_text(text);
                self.toast = Some(crate::state::Toast::new(
                    crate::state::ToastLevel::Success,
                    crate::i18n::t().copied,
                ));
            }
            let idx = buf.visible();
            let total = buf.lines.len();
            let auto_scroll = buf.auto_scroll;

            // 终端底色铺满剩余高度，但必须为底部状态条留出空间。
            // Frame 总高度 = 内容高度 + 上下各 6px 内边距 + 1px 上下描边。
            // 这里必须锁定内容高度（min = max），否则 ScrollArea 的
            // auto_shrink(false) 会把 Frame 重新撑满父容器，状态行仍会被裁掉。
            const TERMINAL_FRAME_MARGIN: f32 = 13.0;
            const STATUS_GAP: f32 = 4.0;
            let h = (ui.available_height() - theme::CTRL_H - STATUS_GAP).max(120.0);
            egui::Frame::new()
                .fill(theme::BG_TERMINAL)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_height((h - TERMINAL_FRAME_MARGIN).max(0.0));

                    if idx.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.add(egui::Label::new(
                                egui::RichText::new(t.empty_log)
                                    .size(theme::FS_SMALL)
                                    .color(theme::TEXT_MUTED),
                            ));
                        });
                        return;
                    }

                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 3.0;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .stick_to_bottom(auto_scroll)
                        .animated(false)
                        .show_rows(ui, row_h, idx.len(), |ui, range| {
                            for (n, &i) in idx
                                .iter()
                                .skip(range.start)
                                .take(range.end - range.start)
                                .enumerate()
                            {
                                let l = &buf.lines[i];
                                let (tag, color) = level_style(l.level);
                                let line = format!(
                                    "{:>4} │ {} │ {:<5} │ {}",
                                    range.start + n + 1,
                                    l.ts.format("%H:%M:%S%.3f"),
                                    tag,
                                    l.text
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(line)
                                            .monospace()
                                            .size(theme::FS_SMALL)
                                            .color(color),
                                    )
                                    .truncate()
                                    .selectable(true),
                                );
                            }
                        });
                });

            ui.add_space(STATUS_GAP);
            widgets::action_row(ui, |ui| {
                let t = if auto_scroll { t.live } else { t.paused };
                ui.add(egui::Label::new(
                    egui::RichText::new(crate::i18n::rows_shown(idx.len(), total))
                        .size(theme::FS_SMALL)
                        .color(theme::TEXT_MUTED),
                ));
                ui.add(egui::Label::new(
                    egui::RichText::new(t)
                        .size(theme::FS_SMALL)
                        .color(if auto_scroll { theme::OK } else { theme::WARN }),
                ));
            });
        });

        if export_clicked {
            // 先把文本算成 owned 值，避免 self.views 的不可变借用
            // 与 save_export(&mut self) 在同一表达式里打架。
            let text = export_text(&self.views.get(&id).unwrap().logs);
            self.save_export(text);
        }
    }

    /// 保持原有导出逻辑不变。
    fn save_export(&mut self, text: Option<String>) {
        use crate::state::ToastLevel;
        let Some(text) = text else {
            self.toast = Some(crate::state::Toast::new(
                ToastLevel::Warn,
                crate::i18n::t().export_none,
            ));
            return;
        };
        let name = format!(
            "db-console-{}-{}.log",
            self.selected.clone().unwrap_or_else(|| "instance".into()),
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let Some(path) = rfd::FileDialog::new().set_file_name(&name).save_file() else {
            return;
        };
        match std::fs::write(&path, &text) {
            Ok(()) => {
                self.toast = Some(crate::state::Toast::new(
                    ToastLevel::Success,
                    crate::i18n::export_ok(&path.display().to_string()),
                ));
            }
            Err(e) => {
                self.toast = Some(crate::state::Toast::new(
                    ToastLevel::Error,
                    crate::i18n::export_fail(&e.to_string()),
                ));
            }
        }
    }
}

fn level_style(level: LogLevel) -> (&'static str, egui::Color32) {
    match level {
        LogLevel::Error => ("ERROR", theme::DANGER),
        LogLevel::Warn => ("WARN", theme::WARN),
        LogLevel::System => ("SYS", theme::INFO),
        LogLevel::Info => ("INFO", theme::TEXT_PRIMARY),
        LogLevel::Raw => ("RAW", theme::TEXT_MUTED),
    }
}

fn export_text(buf: &crate::logbuf::LogBuffer) -> Option<String> {
    let idx = buf.visible();
    if idx.is_empty() {
        return None;
    }
    let mut text = String::new();
    for i in idx {
        let l = &buf.lines[i];
        text.push_str(&format!(
            "{} [{:?}/{:?}] {}\n",
            l.ts.format("%Y-%m-%d %H:%M:%S%.3f"),
            l.stream,
            l.level,
            l.text
        ));
    }
    Some(text)
}

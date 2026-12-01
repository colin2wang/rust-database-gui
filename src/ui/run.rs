use eframe::egui;

use super::{open_dir, shorten, widgets};
use crate::app::DbConsoleApp;
use crate::driver;
use crate::i18n;
use crate::model::{Command, DetectTarget, RunState};
use crate::theme;

impl DbConsoleApp {
    /// 运行页：状态概览、运行按钮与日志集中展示，不提供配置编辑。
    pub fn ui_run_page(&mut self, ui: &mut egui::Ui) {
        let t = i18n::t();
        let Some(id) = self.selected.clone() else {
            widgets::section(ui, t.run_status, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t.select_first)
                            .color(theme::TEXT_MUTED),
                    ),
                );
            });
            return;
        };
        if !self.views.contains_key(&id) {
            return;
        }

        let (name, kind, root, port, state, runtime, data_dir, version) = {
            let v = &self.views[&id];
            (
                v.config.name.clone(),
                v.config.kind,
                v.config.root.clone(),
                v.config.port,
                v.state.clone(),
                v.started_at.map(|t| t.elapsed()),
                driver::effective_data_dir(&v.config),
                v.detected_version.clone().unwrap_or_default(),
            )
        };
        let dirty = self.has_dirty_draft(&id);
        let busy = state.busy();
        let can_start = !busy && matches!(state, RunState::Stopped | RunState::Error(_));
        let can_stop = matches!(state, RunState::Running);

        let mut action: Option<Command> = None;
        let mut open_root = false;

        widgets::section(ui, t.run_status, |ui| {
            egui::Frame::new()
                .fill(theme::BG_CARD)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                .inner_margin(egui::Margin::symmetric(theme::MD as i8, theme::SM as i8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(shorten(&name, 42))
                                    .size(theme::FS_H1)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                        ui.add_space(theme::MD);
                        widgets::status_badge(ui, &state);
                        widgets::kind_text(ui, kind);
                        if !version.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(version)
                                        .size(theme::FS_SMALL)
                                        .color(theme::TEXT_MUTED),
                                ),
                            );
                        }
                    });
                    ui.add_space(theme::SM);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(t.conn_addr)
                                    .size(theme::FS_SMALL)
                                    .color(theme::TEXT_MUTED),
                            ),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!("127.0.0.1 : {port}"))
                                    .size(theme::FS_BODY)
                                    .color(theme::TEXT_PRIMARY),
                            ),
                        );
                        ui.add_space(theme::LG);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    runtime
                                        .map(|d| i18n::running(d.as_secs()))
                                        .unwrap_or_else(|| t.not_running.to_string()),
                                )
                                .size(theme::FS_SMALL)
                                .color(if runtime.is_some() {
                                    theme::OK
                                } else {
                                    theme::TEXT_MUTED
                                }),
                            ),
                        );
                    });
                    ui.add_space(theme::XS);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(t.data_dir)
                                    .size(theme::FS_SMALL)
                                    .color(theme::TEXT_MUTED),
                            ),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(data_dir.to_string_lossy().to_string())
                                    .size(theme::FS_SMALL)
                                    .color(theme::TEXT_MUTED),
                            )
                            .truncate(),
                        );
                    });
                });

            if dirty {
                ui.add_space(theme::SM);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t.unsaved_run_hint)
                            .size(theme::FS_SMALL)
                            .color(theme::WARN),
                    )
                    .wrap(),
                );
            }

            ui.add_space(theme::MD);
            widgets::action_row(ui, |ui| {
                ui.menu_button(t.more, |ui| {
                    if ui.add_enabled(!busy, egui::Button::new(t.initialize)).clicked() {
                        action = Some(Command::Prepare { id: id.clone() });
                        ui.close_menu();
                    }
                    if ui.button(t.re_detect).clicked() {
                        action = Some(Command::Detect {
                            target: DetectTarget::Instance(id.clone()),
                            root: root.clone(),
                        });
                        ui.close_menu();
                    }
                    if ui.button(t.open_dir).clicked() {
                        open_root = true;
                        ui.close_menu();
                    }
                });
                if ui
                    .add_enabled(!busy, widgets::secondary_button(t.restart))
                    .clicked()
                {
                    action = Some(Command::Restart { id: id.clone() });
                }
                if ui
                    .add_enabled(can_stop, widgets::danger_button(t.stop))
                    .clicked()
                {
                    action = Some(Command::Stop { id: id.clone() });
                }
                if ui
                    .add_enabled(can_start, widgets::primary_button(t.start))
                    .clicked()
                {
                    action = Some(Command::Start { id: id.clone() });
                }
            });
        });

        ui.add_space(14.0);
        self.ui_logs(ui);

        if open_root {
            open_dir(&root);
        }
        if let Some(cmd) = action {
            let _ = self.engine.cmd_tx.send(cmd);
        }
    }
}

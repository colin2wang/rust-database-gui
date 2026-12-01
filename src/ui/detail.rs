use eframe::egui;

use super::{open_dir, shorten};
use super::widgets;
use crate::app::DbConsoleApp;
use crate::driver;
use crate::model::{Command, DetectTarget, RunState};
use crate::theme;

impl DbConsoleApp {
    /// 详情区：加粗小标题 + 动作槽 / 左只读概览 / 右编辑 / 底部操作条。
    pub fn ui_actions(&mut self, ui: &mut egui::Ui) {
        let t = crate::i18n::t();
        let Some(id) = self.selected.clone() else {
            widgets::section(ui, t.overview, |ui| {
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

        // 先把只读快照取出来：左列概览只用局部变量，不碰 self；
        // 全函数只有右列编辑区需要 &mut self.views，借用关系干净。
        let (name, kind, root, port, _version, state, runtime, data_dir) = {
            let v = &self.views[&id];
            (
                v.config.name.clone(),
                v.config.kind,
                v.config.root.clone(),
                v.config.port,
                v.detected_version.clone().unwrap_or_default(),
                v.state.clone(),
                v.started_at.map(|t| t.elapsed()),
                driver::effective_data_dir(&v.config),
            )
        };
        let unsaved = self.save_due.is_some();
        let busy = state.busy();
        let port_used = self.probe_port(port);
        let mut dirty = false;
        let mut toggle_password = false;
        let mut action: Option<Command> = None;
        let mut open_root = false;

        widgets::section(ui, t.overview, |ui| {
            // ---------- 动作槽：action_row 把高度锁死为内容高度，「更多」回到右上角 ----------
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
                    if ui.button(t.save_config).clicked() {
                        dirty = true;
                        ui.close_menu();
                    }
                });
                if unsaved {
                    ui.add_space(theme::SM);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t.unsaved)
                                .size(theme::FS_SMALL)
                                .color(theme::WARN),
                        ),
                    );
                }
            });
            ui.add_space(theme::SM);

            // ---------- 左右两列 ----------
            ui.columns(2, |cols| {
                // ===== 左：只读概览 =====
                cols[0].vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(shorten(&name, 30))
                                .size(theme::FS_H1)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        )
                        .truncate(),
                    );
                    ui.add_space(theme::SM);
                    ui.horizontal(|ui| {
                        widgets::status_badge(ui, &state);
                        widgets::kind_text(ui, kind);
                    });
                    ui.add_space(theme::MD);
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
                    ui.add_space(theme::SM);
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
                    ui.add_space(theme::SM);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                runtime
                                    .map(|s| crate::i18n::running(s.as_secs()))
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

                // ===== 右：参数编辑 =====
                cols[1].vertical(|ui| {
                    let view = &mut self.views.get_mut(&id).unwrap().config;
                    egui::Grid::new(format!("editor-{id}"))
                        .num_columns(2)
                        .spacing([theme::MD, theme::SM])
                        .show(ui, |ui| {
                            // 名称
                            widgets::field_label(ui, t.f_name);
                            dirty |= ui
                                .add_sized(
                                    egui::vec2(ui.available_width(), theme::CTRL_H),
                                    egui::TextEdit::singleline(&mut view.name),
                                )
                                .changed();
                            ui.end_row();

                            // 根目录（文件夹对话框选择 / 可复制 / 可打开）
                            widgets::field_label(ui, t.f_root);
                            let root_text = view.root.to_string_lossy().to_string();
                            widgets::path_row(ui, &root_text, |ui| {
                                if widgets::icon_button(ui, t.open, t.open_dir).clicked() {
                                    open_root = true;
                                }
                                if widgets::icon_button(ui, t.copy, t.copy_path).clicked() {
                                    ui.ctx().copy_text(root_text.clone());
                                }
                                if widgets::icon_button(ui, t.pick_root_dir, t.pick_root_dir).clicked() {
                                    let mut dlg = rfd::FileDialog::new();
                                    if view.root.is_dir() {
                                        dlg = dlg.set_directory(&view.root);
                                    }
                                    if let Some(dir) = dlg.pick_folder() {
                                        view.root = dir;
                                        dirty = true;
                                    }
                                }
                            });
                            ui.end_row();

                            // 数据目录：📁 对话框选择；「默认」= 留空，使用数据库默认目录
                            widgets::field_label(ui, t.data_dir);
                            if self.data_dir_buf.0 != id {
                                self.data_dir_buf = (
                                    id.clone(),
                                    view.data_dir.to_string_lossy().to_string(),
                                );
                            }
                            let shown = if self.data_dir_buf.1.is_empty() {
                                t.default_data.to_string()
                            } else {
                                self.data_dir_buf.1.clone()
                            };
                            widgets::path_row(ui, &shown, |ui| {
                                if widgets::icon_button(ui, t.open, t.open_dir).clicked() {
                                    open_root = true;
                                }
                                if widgets::icon_button(ui, t.reset_default, t.reset_hint).clicked() {
                                    view.data_dir = std::path::PathBuf::new();
                                    self.data_dir_buf.1 = String::new();
                                    dirty = true;
                                }
                                if widgets::icon_button(ui, t.pick_data_dir, t.pick_data_dir).clicked() {
                                    let start = if self.data_dir_buf.1.is_empty() {
                                        view.root.clone()
                                    } else {
                                        std::path::PathBuf::from(&self.data_dir_buf.1)
                                    };
                                    let mut dlg = rfd::FileDialog::new();
                                    if start.is_dir() {
                                        dlg = dlg.set_directory(start);
                                    }
                                    if let Some(dir) = dlg.pick_folder() {
                                        view.data_dir = dir.clone();
                                        self.data_dir_buf.1 = dir.to_string_lossy().to_string();
                                        dirty = true;
                                    }
                                }
                            });
                            ui.end_row();

                            // 端口 + 占用提示
                            widgets::field_label(ui, t.f_port);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        egui::vec2(96.0, theme::CTRL_H),
                                        egui::DragValue::new(&mut view.port)
                                            .range(1..=65535)
                                            .speed(1.0),
                                    )
                                    .changed()
                                {
                                    view.port_is_custom = true;
                                    dirty = true;
                                }
                                let used = port_used;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(if used {
                                            t.port_used
                                        } else {
                                            t.port_free
                                        })
                                        .size(theme::FS_SMALL)
                                        .color(if used { theme::DANGER } else { theme::OK }),
                                    ),
                                );
                            });
                            ui.end_row();

                            // 用户
                            widgets::field_label(ui, t.f_user);
                            dirty |= ui
                                .add_sized(
                                    egui::vec2(180.0, theme::CTRL_H),
                                    egui::TextEdit::singleline(&mut view.user),
                                )
                                .changed();
                            ui.end_row();

                            // 密码
                            widgets::field_label(ui, t.f_password);
                            let show_pw = self.show_password;
                            ui.horizontal(|ui| {
                                let pw = view.password.get_or_insert_with(String::new);
                                dirty |= ui
                                    .add_sized(
                                        egui::vec2(180.0, theme::CTRL_H),
                                        egui::TextEdit::singleline(pw).password(!show_pw),
                                    )
                                    .changed();
                                if widgets::icon_button(
                                    ui,
                                    if show_pw { "🙈" } else { "👁" },
                                    if show_pw { t.hide_pw } else { t.show_pw },
                                )
                                .clicked()
                                {
                                    toggle_password = true;
                                }
                            });
                            ui.end_row();

                            // 启动项
                            widgets::field_label(ui, t.f_autostart);
                            dirty |= ui
                                .checkbox(&mut view.auto_start, t.f_autostart_hint)
                                .changed();
                            ui.end_row();
                        });
                });
            });

            // ---------- 底部操作条 ----------
            ui.add_space(theme::MD);
            widgets::action_row(ui, |ui| {
                let can_start =
                    !busy && matches!(state, RunState::Stopped | RunState::Error(_));
                let can_stop = matches!(state, RunState::Running);
                if ui
                    .add_enabled(can_start, widgets::primary_button(t.start))
                    .clicked()
                {
                    action = Some(Command::Start { id: id.clone() });
                }
                if ui
                    .add_enabled(can_stop, widgets::danger_button(t.stop))
                    .clicked()
                {
                    action = Some(Command::Stop { id: id.clone() });
                }
                if ui
                    .add_enabled(!busy, widgets::secondary_button(t.restart))
                    .clicked()
                {
                    action = Some(Command::Restart { id: id.clone() });
                }
            });
        });

        if toggle_password {
            self.show_password = !self.show_password;
        }
        if open_root {
            open_dir(&root);
        }
        if let Some(cmd) = action {
            let _ = self.engine.cmd_tx.send(cmd);
        }
        if dirty {
            if let Some(v) = self.views.get(&id) {
                let _ = self.engine.cmd_tx.send(Command::UpdateInstance {
                    instance: v.config.clone(),
                });
            }
            self.mark_save();
        }
    }
}



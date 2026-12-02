use std::path::PathBuf;

use eframe::egui;

use super::{open_dir, widgets};
use crate::app::DbConsoleApp;
use crate::config;
use crate::i18n;
use crate::model::{Command, DbKind, DetectTarget};
use crate::state::ConfigDraft;
use crate::theme;

#[derive(Clone, Copy)]
enum ConfigAction {
    Save,
    Cancel,
    Reset,
    Prepare,
    Detect,
}

impl DbConsoleApp {
    /// 配置页：左侧可视化表单 + 右侧只读 YML 预览，不显示运行按钮和日志。
    pub fn ui_config_page(&mut self, ui: &mut egui::Ui) {
        let t = i18n::t();
        let Some(id) = self.selected.clone() else {
            widgets::section(ui, t.config_editor, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t.select_first)
                            .color(theme::TEXT_MUTED),
                    ),
                );
            });
            return;
        };
        let Some(saved) = self.views.get(&id).map(|v| v.config.clone()) else {
            return;
        };
        let busy = self.views.get(&id).is_some_and(|v| v.state.busy());

        let mut draft = self
            .config_drafts
            .remove(&id)
            .unwrap_or_else(|| ConfigDraft::from_instance(&saved));
        let port_used = self.probe_port(draft.editing.port);
        let yaml = self.yaml_preview(&id, &draft);
        let issue = config::validate_instance(&draft.editing).err();
        let valid = issue.is_none();
        let status = match issue {
            Some(issue) => format!("{} · {}", t.yaml_invalid, i18n::config_issue(issue)),
            None => t.yaml_valid.to_string(),
        };

        let mut action: Option<ConfigAction> = None;
        let mut open_root = false;
        let mut open_data: Option<PathBuf> = None;
        let mut copy_yaml = false;
        let mut show_pw = self.show_password;
        let mut wrap = self.yaml_wrap;
        let root_to_open = draft.editing.root.clone();

        widgets::section(ui, t.config_editor, |ui| {
            widgets::action_row(ui, |ui| {
                if ui.add(widgets::secondary_button(t.re_detect)).clicked() {
                    action = Some(ConfigAction::Detect);
                }
                if ui
                    .add_enabled(!busy, widgets::secondary_button(t.initialize))
                    .clicked()
                {
                    action = Some(ConfigAction::Prepare);
                }
                ui.add_space(theme::LG);
                if draft.dirty {
                    ui.add_space(theme::SM);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t.unsaved)
                                .size(theme::FS_SMALL)
                                .color(theme::WARN),
                        ),
                    );
                }
                if ui.add(widgets::primary_button(t.save_config)).clicked() {
                    action = Some(ConfigAction::Save);
                }
                if ui.add(widgets::secondary_button(t.cancel)).clicked() {
                    action = Some(ConfigAction::Cancel);
                }
                if ui.add(widgets::ghost_button(t.restore_defaults)).clicked() {
                    action = Some(ConfigAction::Reset);
                }
            });
            ui.add_space(theme::SM);

            ui.columns(2, |cols| {
                config_form(
                    &id,
                    &mut cols[0],
                    &mut draft,
                    port_used,
                    &mut show_pw,
                    &mut open_root,
                    &mut open_data,
                );
                super::yaml_preview::show(
                    &mut cols[1],
                    &yaml,
                    t.yaml_preview,
                    &status,
                    valid,
                    &mut wrap,
                    &mut copy_yaml,
                );
            });
        });

        self.show_password = show_pw;
        self.yaml_wrap = wrap;
        self.config_drafts.insert(id.clone(), draft);

        if open_root {
            open_dir(&root_to_open);
        }
        if let Some(path) = open_data {
            open_dir(&path);
        }
        if copy_yaml {
            ui.ctx().copy_text(yaml);
            self.toast = Some(crate::state::Toast::new(
                crate::state::ToastLevel::Success,
                t.copied,
            ));
        }
        match action {
            Some(ConfigAction::Save) => self.save_config_draft(&id),
            Some(ConfigAction::Cancel) => self.cancel_config_draft(&id),
            Some(ConfigAction::Reset) => self.reset_config_draft(&id),
            Some(ConfigAction::Prepare) => {
                let _ = self.engine.cmd_tx.send(Command::Prepare { id: id.clone() });
            }
            Some(ConfigAction::Detect) => {
                let _ = self.engine.cmd_tx.send(Command::Detect {
                    target: DetectTarget::Instance(id.clone()),
                    root: root_to_open.clone(),
                });
            }
            None => {}
        }
    }
}

fn config_form(
    id: &str,
    ui: &mut egui::Ui,
    draft: &mut ConfigDraft,
    port_used: bool,
    show_pw: &mut bool,
    open_root: &mut bool,
    open_data: &mut Option<PathBuf>,
) {
    let t = i18n::t();

    card(ui, t.group_basic, |ui| {
        egui::Grid::new(format!("config-basic-{id}"))
            .num_columns(2)
            .spacing([theme::MD, theme::SM])
            .show(ui, |ui| {
                widgets::field_label(ui, t.f_name);
                let mut name_changed = false;
                widgets::editable_scope(ui, |ui| {
                    name_changed = ui
                        .add_sized(
                            egui::vec2(ui.available_width(), theme::CTRL_H),
                            egui::TextEdit::singleline(&mut draft.editing.name).frame(true),
                        )
                        .changed();
                });
                if name_changed {
                    draft.touch();
                }
                ui.end_row();

                widgets::field_label(ui, "类型");
                let mut kind = draft.editing.kind;
                let mut picked_kind = None;
                widgets::editable_scope(ui, |ui| {
                    egui::ComboBox::from_id_salt(format!("config-kind-{id}"))
                        .selected_text(kind.label())
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for k in [DbKind::MySql, DbKind::Postgres] {
                                if ui.selectable_value(&mut kind, k, k.label()).changed() {
                                    picked_kind = Some(k);
                                }
                            }
                        });
                });
                if let Some(k) = picked_kind {
                    let old_default_user = ConfigDraft::default_user(draft.editing.kind);
                    if !draft.editing.port_is_custom {
                        draft.editing.port = k.default_port();
                    }
                    draft.editing.kind = k;
                    if draft.editing.user == old_default_user {
                        draft.editing.user = ConfigDraft::default_user(k).to_string();
                    }
                    draft.touch();
                }
                ui.end_row();
            });
    });

    card(ui, t.group_paths, |ui| {
        // 两行标签取最大宽度，保证右对齐到同一条线。
        let label_w = [t.f_root, t.data_dir]
            .iter()
            .map(|s| widgets::label_width(ui, s))
            .fold(0.0_f32, f32::max);

        let root_text = draft.editing.root.to_string_lossy().to_string();
        widgets::path_field(ui, t.f_root, label_w, &root_text, |ui| {
            if widgets::icon_button(ui, t.pick_root_dir, t.pick_root_dir).clicked() {
                let mut dlg = rfd::FileDialog::new();
                if draft.editing.root.is_dir() {
                    dlg = dlg.set_directory(&draft.editing.root);
                }
                if let Some(dir) = dlg.pick_folder() {
                    draft.editing.root = dir;
                    draft.touch();
                }
            }
            if widgets::icon_button(ui, t.copy, t.copy_path).clicked() {
                ui.ctx().copy_text(root_text.clone());
            }
            if widgets::icon_button(ui, t.open, t.open_dir).clicked() {
                *open_root = true;
            }
        });

        ui.add_space(theme::SM);

        // PGDATA 存在时数据目录由环境变量决定：只读展示，不提供选择与重置。
        let pgdata = if draft.editing.kind == DbKind::Postgres {
            crate::driver::postgres::pgdata_env()
        } else {
            None
        };
        let shown = if let Some(p) = pgdata.as_ref() {
            p.to_string_lossy().to_string()
        } else if draft.data_dir_input.is_empty() {
            t.default_data.to_string()
        } else {
            draft.data_dir_input.clone()
        };
        widgets::path_field(ui, t.data_dir, label_w, &shown, |ui| {
            if let Some(p) = pgdata.as_ref() {
                if widgets::icon_button(ui, t.open, t.open_dir).clicked() {
                    *open_data = Some(if p.is_absolute() {
                        p.clone()
                    } else {
                        draft.editing.root.join(p)
                    });
                }
                return;
            }
            if widgets::icon_button(ui, t.pick_data_dir, t.pick_data_dir).clicked() {
                let start = if draft.data_dir_input.is_empty() {
                    draft.editing.root.clone()
                } else {
                    std::path::PathBuf::from(&draft.data_dir_input)
                };
                let mut dlg = rfd::FileDialog::new();
                if start.is_dir() {
                    dlg = dlg.set_directory(start);
                }
                if let Some(dir) = dlg.pick_folder() {
                    draft.editing.data_dir = dir.clone();
                    draft.data_dir_input = dir.to_string_lossy().to_string();
                    draft.touch();
                }
            }
            if widgets::icon_button(ui, t.reset_default, t.reset_hint).clicked() {
                draft.editing.data_dir = std::path::PathBuf::new();
                draft.data_dir_input.clear();
                draft.touch();
            }
            if widgets::icon_button(ui, t.open, t.open_dir).clicked() {
                *open_data = Some(crate::driver::effective_data_dir(&draft.editing));
            }
        });
    });

    card(ui, t.group_connection, |ui| {
        egui::Grid::new(format!("config-conn-{id}"))
            .num_columns(2)
            .spacing([theme::MD, theme::SM])
            .show(ui, |ui| {
                widgets::field_label(ui, t.f_port);
                ui.horizontal(|ui| {
                    let mut port_changed = false;
                    widgets::editable_scope(ui, |ui| {
                        port_changed = ui
                            .add_sized(
                                egui::vec2(96.0, theme::CTRL_H),
                                egui::DragValue::new(&mut draft.editing.port)
                                    .range(1..=65535)
                                    .speed(1.0),
                            )
                            .changed();
                    });
                    if port_changed {
                        draft.editing.port_is_custom = true;
                        draft.touch();
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if port_used {
                                t.port_used
                            } else {
                                t.port_free
                            })
                            .size(theme::FS_SMALL)
                            .color(if port_used { theme::DANGER } else { theme::OK }),
                        ),
                    );
                });
                ui.end_row();

                widgets::field_label(ui, t.f_user);
                let mut user_changed = false;
                widgets::editable_scope(ui, |ui| {
                    user_changed = ui
                        .add_sized(
                            egui::vec2(180.0, theme::CTRL_H),
                            egui::TextEdit::singleline(&mut draft.editing.user).frame(true),
                        )
                        .changed();
                });
                if user_changed {
                    draft.touch();
                }
                ui.end_row();

                widgets::field_label(ui, t.f_password);
                let mut pw = draft.editing.password.clone().unwrap_or_default();
                ui.horizontal(|ui| {
                    let mut pw_changed = false;
                    widgets::editable_scope(ui, |ui| {
                        pw_changed = ui
                            .add_sized(
                                egui::vec2(180.0, theme::CTRL_H),
                                egui::TextEdit::singleline(&mut pw)
                                    .password(!*show_pw)
                                    .frame(true),
                            )
                            .changed();
                    });
                    if pw_changed {
                        draft.editing.password = Some(pw);
                        draft.touch();
                    }
                    if widgets::icon_button(
                        ui,
                        if *show_pw { "🙈" } else { "👁" },
                        if *show_pw { t.hide_pw } else { t.show_pw },
                    )
                    .clicked()
                    {
                        *show_pw = !*show_pw;
                    }
                });
                ui.end_row();
            });
    });

    card(ui, t.group_startup, |ui| {
        if ui
            .checkbox(&mut draft.editing.auto_start, t.f_autostart_hint)
            .changed()
        {
            draft.touch();
        }
    });
}

fn card<R>(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> R) {
    egui::Frame::new()
        .fill(theme::BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(theme::MD as i8, theme::SM as i8))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .size(theme::FS_BODY)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                ),
            );
            ui.add_space(theme::SM);
            body(ui);
        });
    ui.add_space(theme::SM);
}

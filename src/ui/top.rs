use eframe::egui;

use crate::app::DbConsoleApp;
use crate::model::{Command, DetectTarget};
use crate::state::{AppMode, Draft};
use crate::theme;
use super::widgets;

impl DbConsoleApp {
    /// 固定 48px 顶栏：品牌 + 版本 + 安全提示 tooltip + 右侧全局动作。
    pub fn ui_top(&mut self, ui: &mut egui::Ui) {
        let t = crate::i18n::t();
        ui.horizontal_centered(|ui| {
            if let Some(tex) = self.logo.clone() {
                ui.add(egui::Image::new(&tex).max_size(egui::vec2(22.0, 22.0)));
            }
            ui.add_space(theme::SM);
            // 标题固定英文，不随语言切换
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.app_title)
                        .size(theme::FS_H1)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                ),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new("v0.1")
                        .size(theme::FS_SMALL)
                        .color(theme::TEXT_MUTED),
                ),
            );

            // 安全提示收进一个 ⓘ 的 tooltip，不做胶囊、不单独占一行
            let hint = ui.add(
                egui::Label::new(
                    egui::RichText::new("ⓘ")
                        .size(theme::FS_SMALL)
                        .color(theme::TEXT_MUTED),
                ),
            );
            hint.on_hover_text(t.safety_hint);

            // 配置 / 运行页签：左侧实例列表在两种模式下共享。
            let any_dirty = self.any_dirty_draft();
            ui.add_space(theme::LG);
            if ui
                .add(widgets::mode_tab(t.tab_config, self.mode == AppMode::Config))
                .clicked()
            {
                self.mode = AppMode::Config;
            }
            if ui
                .add(widgets::mode_tab(t.tab_run, self.mode == AppMode::Run))
                .clicked()
            {
                self.mode = AppMode::Run;
            }
            if any_dirty {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("●")
                            .size(theme::FS_SMALL)
                            .color(theme::WARN),
                    ),
                )
                .on_hover_text(t.unsaved);
            }

            widgets::action_row(ui, |ui| {
                if ui.add(widgets::primary_button(t.add_instance)).clicked() {
                    self.show_add = !self.show_add;
                    self.draft = Draft::default();
                }
                // 语言切换：下拉框选择
                let current = crate::i18n::lang();
                let mut selected = current;
                egui::ComboBox::from_id_salt("lang-select")
                    .selected_text(crate::i18n::lang_name(current))
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for l in [crate::i18n::Lang::Zh, crate::i18n::Lang::En, crate::i18n::Lang::Ja] {
                            ui.selectable_value(
                                &mut selected,
                                l,
                                crate::i18n::lang_name(l),
                            );
                        }
                    });
                if selected != current {
                    crate::i18n::set_lang(selected);
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    /// 添加实例 Modal：三步向导（① 选目录 → ② 识别 → ③ 确认）。
    /// 步骤由既有字段推导，无需改 state.rs：
    ///   d.kind.is_some() → 3；d.id 非空（已点识别）→ 2；否则 → 1。
    pub fn ui_add_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_add;
        let mut add_clicked = false;
        let mut cancel_clicked = false;
        let t = crate::i18n::t();
        egui::Window::new(t.add_instance)
            .id(egui::Id::new("add-instance-modal"))
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .fixed_size([540.0, 360.0])
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(theme::XL as i8, theme::LG as i8)),
            )
            .show(ctx, |ui| {
                let mut d = std::mem::take(&mut self.draft);
                let step = if d.kind.is_some() { 3 } else if !d.id.is_empty() { 2 } else { 1 };

                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t.add_instance_title)
                            .size(theme::FS_H1)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    ),
                );
                ui.add_space(theme::LG);
                step_indicator(ui, step);
                ui.add_space(theme::XL);

                match step {
                    1 => {
                        ui.add(egui::Label::new(
                            egui::RichText::new(t.pick_root_label)
                                .size(theme::FS_BODY)
                                .color(theme::TEXT_MUTED),
                        ));
                        ui.add_space(theme::SM);
                        ui.horizontal(|ui| {
                            let shown = if d.root.trim().is_empty() {
                                t.no_dir.to_string()
                            } else {
                                d.root.clone()
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(shown)
                                        .size(theme::FS_SMALL)
                                        .color(if d.root.trim().is_empty() {
                                            theme::TEXT_MUTED
                                        } else {
                                            theme::TEXT_PRIMARY
                                        }),
                                )
                                .truncate(),
                            );
                            if ui.add(widgets::secondary_button(t.browse)).clicked() {
                                let mut dlg = rfd::FileDialog::new();
                                if std::path::Path::new(&d.root).is_dir() {
                                    dlg = dlg.set_directory(&d.root);
                                }
                                if let Some(dir) = dlg.pick_folder() {
                                    d.root = dir.to_string_lossy().to_string();
                                    d.kind = None;
                                    d.version = None;
                                    d.error = None;
                                }
                            }
                        });
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui
                                    .add_enabled(
                                        !d.root.trim().is_empty(),
                                        widgets::primary_button(t.detect_btn),
                                    )
                                    .clicked()
                                {
                                    d.id = uuid::Uuid::new_v4().simple().to_string();
                                    d.error = None;
                                    let _ = self.engine.cmd_tx.send(Command::Detect {
                                        target: DetectTarget::Draft(d.id.clone()),
                                        root: std::path::PathBuf::from(&d.root),
                                    });
                                }
                            },
                        );
                    }
                    2 => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.add(egui::Label::new(
                                egui::RichText::new(t.detecting)
                                    .size(theme::FS_BODY)
                                    .color(theme::TEXT_MUTED),
                            ));
                        });
                        ui.add_space(theme::MD);
                        if let Some(e) = &d.error {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(e)
                                        .size(theme::FS_BODY)
                                        .color(theme::DANGER),
                                )
                                .wrap(),
                            );
                            ui.add_space(theme::SM);
                            if ui.add(widgets::secondary_button(t.reselect)).clicked() {
                                d = Draft::default();
                            }
                        }
                    }
                    _ => {
                        let kind = d.kind.unwrap();
                        widgets::kind_text(ui, kind);
                        ui.add(egui::Label::new(
                            egui::RichText::new(
                                d.version.clone().unwrap_or_else(|| t.version_unknown.into()),
                            )
                            .size(theme::FS_BODY)
                            .color(theme::TEXT_PRIMARY),
                        ));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(d.root.as_str())
                                    .size(theme::FS_SMALL)
                                    .color(theme::TEXT_MUTED),
                            )
                            .truncate(),
                        );
                        ui.add_space(theme::LG);
                        egui::Grid::new("add-confirm-grid")
                            .num_columns(2)
                            .spacing([theme::MD, theme::SM])
                            .show(ui, |ui| {
                                widgets::field_label(ui, t.instance_name);
                                ui.add_sized(
                                    egui::vec2(280.0, theme::CTRL_H),
                                    egui::TextEdit::singleline(&mut d.name)
                                        .hint_text(crate::i18n::local_instance(kind.label()))
                                        .margin(egui::Margin::symmetric(theme::SM as i8, 0)),
                                );
                                ui.end_row();

                                widgets::field_label(ui, t.port);
                                ui.add_sized(
                                    egui::vec2(120.0, theme::CTRL_H),
                                    egui::DragValue::new(&mut d.port)
                                        .range(1..=65535)
                                        .speed(1.0),
                                );
                                ui.end_row();
                            });
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.add(widgets::primary_button(t.add_instance)).clicked() {
                                    add_clicked = true;
                                }
                                if ui.add(widgets::ghost_button(t.cancel)).clicked() {
                                    cancel_clicked = true;
                                }
                            },
                        );
                    }
                }
                if add_clicked {
                    d = self.add_from_draft(d);
                }
                if cancel_clicked {
                    self.show_add = false;
                    d = Draft::default();
                }
                self.draft = d;
            });

        if !open {
            self.show_add = false;
            self.draft = Draft::default();
        }
    }
}

/// 三步进度条：完成的圆点用主色实底，未到的用描边。
fn step_indicator(ui: &mut egui::Ui, step: u8) {
    let t = crate::i18n::t();
    let labels = [t.step_select, t.step_detect, t.step_confirm];
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 28.0),
        egui::Sense::hover(),
    );
    let painter = ui.painter();
    let n = labels.len();
    let seg = rect.width() / n as f32;
    for (i, label) in labels.iter().enumerate() {
        let cx = rect.left() + seg * (i as f32 + 0.5);
        let cy = rect.top() + 8.0;
        let done = (i as u8) < step;
        let color = if done { theme::ACCENT } else { theme::BORDER };
        if i > 0 {
            let prev_cx = cx - seg;
            painter.line_segment(
                [egui::pos2(prev_cx + 8.0, cy), egui::pos2(cx - 8.0, cy)],
                egui::Stroke::new(2.0_f32, if (i as u8) <= step { theme::ACCENT } else { theme::BORDER }),
            );
        }
        if done {
            painter.circle_filled(egui::pos2(cx, cy), 7.0, color);
        } else {
            painter.circle_stroke(egui::pos2(cx, cy), 7.0, egui::Stroke::new(2.0_f32, color));
        }
        painter.text(
            egui::pos2(cx, rect.top() + 20.0),
            egui::Align2::CENTER_TOP,
            *label,
            egui::FontId::new(theme::FS_SMALL, egui::FontFamily::Proportional),
            if done { theme::TEXT_PRIMARY } else { theme::TEXT_MUTED },
        );
    }
}

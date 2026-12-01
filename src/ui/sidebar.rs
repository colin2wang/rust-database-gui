use eframe::egui;

use crate::app::DbConsoleApp;
use crate::model::Command;
use crate::state::ToastLevel;
use crate::theme;
use super::widgets;

impl DbConsoleApp {
    pub fn ui_instances(&mut self, ui: &mut egui::Ui) {
        let t = crate::i18n::t();
        // ---------- 顶部：标题 + 数量 + 搜索 ----------
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.instances)
                        .size(theme::FS_H1)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                ),
            );
            widgets::action_row(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::i18n::count(self.views.len()))
                            .size(theme::FS_SMALL)
                            .color(theme::TEXT_MUTED),
                    ),
                );
            });
        });
        ui.add_space(theme::MD);
        ui.add_sized(
            egui::vec2(ui.available_width(), theme::CTRL_H),
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(t.search_hint)
                .margin(egui::Margin::symmetric(theme::SM as i8, 0)),
        );
        ui.add_space(theme::LG);

        let filter = self.search.trim().to_ascii_lowercase();
        let matches = |name: &str, port: u16, kind: &str| -> bool {
            filter.is_empty()
                || name.to_ascii_lowercase().contains(&filter)
                || port.to_string().contains(&filter)
                || kind.to_ascii_lowercase().contains(&filter)
        };

        let mut to_select = None;
        let mut to_delete = None;

        // ---------- 列表吃掉上下之间的全部高度 ----------
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let ids: Vec<String> = self.views.keys().cloned().collect();
                for (idx, id) in ids.iter().enumerate() {
                    let Some(view) = self.views.get(id) else { continue };
                    let inst = &view.config;
                    if !matches(&inst.name, inst.port, inst.kind.label()) {
                        continue;
                    }
                    let state = view.state.clone();
                    let version = view.detected_version.clone().unwrap_or_default();
                    let selected = self.selected.as_deref() == Some(id.as_str());
                    let name = inst.name.clone();

                    let resp = widgets::nav_item(
                        ui,
                        egui::Id::new(("nav", idx)),
                        selected,
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&name)
                                            .size(theme::FS_BODY)
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(inst.port.to_string())
                                                    .size(theme::FS_SMALL)
                                                    .color(theme::TEXT_MUTED),
                                            ),
                                        );
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                widgets::status_badge(ui, &state); // 色点 + 状态文字
                                widgets::kind_text(ui, inst.kind); // 普通小字 MySQL / PostgreSQL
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
                        },
                    );

                    if name.chars().count() > 16 {
                        resp.clone().on_hover_text(&name);
                    }
                    if resp.clicked() {
                        to_select = Some(id.clone());
                    }
                    resp.context_menu(|ui| {
                        if ui.button(t.delete_instance).clicked() {
                            to_delete = Some(id.clone());
                            ui.close_menu();
                        }
                    });
                    ui.add_space(theme::XS);
                }

                let any_visible = self.views.values().any(|v| {
                    matches(&v.config.name, v.config.port, v.config.kind.label())
                });
                if !any_visible {
                    ui.add_space(theme::XL);
                    ui.vertical_centered(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if filter.is_empty() {
                                    t.none_yet
                                } else {
                                    t.no_match
                                })
                                .size(theme::FS_BODY)
                                .color(theme::TEXT_MUTED),
                            )
                            .wrap(),
                        );
                    });
                }
            });

        // ---------- 底部固定入口 ----------
        ui.add_space(theme::SM);
        let y = ui.cursor().min.y;
        let r = ui.available_rect_before_wrap();
        ui.painter().line_segment(
            [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
            egui::Stroke::new(1.0_f32, theme::BORDER),
        );
        ui.add_space(theme::SM);
        ui.horizontal(|ui| {
            if ui.add(widgets::ghost_button(t.add_instance)).clicked() {
                self.show_add = true;
                self.draft = Default::default();
            }
        });

        if let Some(id) = to_select {
            self.selected = Some(id);
        }
        if let Some(id) = to_delete {
            let _ = self.engine.cmd_tx.send(Command::RemoveInstance { id: id.clone() });
            self.views.remove(&id);
            self.config_drafts.remove(&id);
            self.yaml_preview_cache = None;
            if self.selected.as_deref() == Some(id.as_str()) {
                self.selected = self.views.keys().next().cloned();
            }
            self.save_config();
            self.toast = Some(crate::state::Toast::new(
                ToastLevel::Success,
                t.deleted_toast,
            ));
        }
    }
}

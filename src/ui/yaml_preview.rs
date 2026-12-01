use eframe::egui;

use super::widgets;
use crate::theme;

/// 配置页右侧只读 YML 面板：状态芯片、行数、复制、换行切换与代码文本。
pub(super) fn show(
    ui: &mut egui::Ui,
    yaml: &str,
    title: &str,
    status: &str,
    valid: bool,
    wrap: &mut bool,
    copy_clicked: &mut bool,
) {
    let t = crate::i18n::t();

    egui::Frame::new()
        .fill(theme::BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(theme::MD as i8, theme::SM as i8))
        .show(ui, |ui| {
            widgets::action_row(ui, |ui| {
                if widgets::icon_button(
                    ui,
                    if *wrap { "↩ 换行" } else { "↩ 不换行" },
                    t.wrap_lines,
                )
                .clicked()
                {
                    *wrap = !*wrap;
                }
                if widgets::icon_button(ui, t.copy, t.copy).clicked() {
                    *copy_clicked = true;
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::i18n::yaml_lines(yaml.lines().count()))
                            .size(theme::FS_SMALL)
                            .color(theme::TEXT_MUTED),
                    ),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(status)
                            .size(theme::FS_SMALL)
                            .strong()
                            .color(if valid { theme::OK } else { theme::DANGER }),
                    ),
                );
            });

            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .size(theme::FS_BODY)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                ),
            );
            ui.add_space(theme::SM);

            let available = ui.available_height().max(160.0);
            let wrap_width = if *wrap {
                ui.available_width()
            } else {
                f32::INFINITY
            };
            let rows = yaml.lines().count().clamp(8, 40);
            let mut preview = yaml.to_string();
            egui::Frame::new()
                .fill(theme::BG_TERMINAL)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_BTN))
                .inner_margin(egui::Margin::symmetric(theme::SM as i8, theme::SM as i8))
                .show(ui, |ui| {
                    egui::ScrollArea::both()
                        .auto_shrink([false; 2])
                        .max_height(available)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut preview)
                                    .interactive(false)
                                    .frame(false)
                                    .desired_width(wrap_width)
                                    .desired_rows(rows)
                                    .code_editor()
                                    .text_color(theme::TEXT_PRIMARY),
                            );
                        });
                });
        });
}

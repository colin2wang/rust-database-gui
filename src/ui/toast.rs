use eframe::egui;

use crate::app::{DbConsoleApp, TOAST_TTL};
use crate::theme;

impl DbConsoleApp {
    /// 右上角浮层：分级配色 + 剩余时间进度条 + 点击关闭。
    /// 不再是顶栏里的一行文字，也不再挤占顶栏高度。
    pub fn ui_toast(&mut self, ctx: &egui::Context) {
        // 一次性把渲染所需数据拷出来，让 self.toast 的不可变借用在这条 let 结束，
        // 否则下面「× 关闭」闭包里的 self.toast = None 会撞上借用检查。
        let Some((level, text, remain)) = self.toast.as_ref().and_then(|t| {
            if t.expired(TOAST_TTL) {
                return None; // 由 update() 统一清理，这里只不绘制
            }
            let r = 1.0
                - (t.born.elapsed().as_secs_f32() / TOAST_TTL.as_secs_f32())
                    .clamp(0.0, 1.0);
            Some((t.level, t.text.clone(), r))
        }) else {
            return;
        };
        let color = theme::toast_color(level);

        egui::Area::new(egui::Id::new("toast-stack"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, theme::APP_BAR_H + 12.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.6)))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_BTN))
                    .inner_margin(egui::Margin::symmetric(theme::MD as i8, theme::SM as i8))
                    .show(ui, |ui| {
                        ui.set_width(320.0);
                        ui.horizontal(|ui| {
                            ui.painter().circle_filled(
                                ui.cursor().center(),
                                4.0,
                                color,
                            );
                            ui.add_space(theme::SM);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .size(theme::FS_BODY)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .wrap(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.add(super::widgets::ghost_button("×")).clicked() {
                                        self.toast = None;
                                    }
                                },
                            );
                        });
                        ui.add_space(theme::SM);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 2.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                rect.min,
                                egui::vec2(rect.width() * remain, 2.0),
                            ),
                            egui::CornerRadius::same(1),
                            color,
                        );
                    });
            });
    }
}

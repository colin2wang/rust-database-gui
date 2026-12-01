use eframe::egui::{self, Color32, CornerRadius, Stroke};

use crate::model::{DbKind, RunState};
use crate::theme;

/// 极轻的分区：加粗小标题 + 一条 1px 细线 + 内容。
/// 无背景、无圆角、无描边、不强制高度 —— 空内容时不会变成「空盒子」。
pub fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.add(
        egui::Label::new(
            egui::RichText::new(title)
                .size(theme::FS_BODY)
                .strong()
                .color(theme::TEXT_PRIMARY),
        ),
    );
    ui.add_space(6.0);
    let y = ui.cursor().min.y;
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
        Stroke::new(1.0_f32, theme::BORDER),
    );
    ui.add_space(10.0);
    body(ui)
}

/// 右对齐动作槽。
/// 必须包在 ui.horizontal 里：裸用 ui.with_layout(right_to_left, Align::Center)
/// 会让子 Ui 继承整块剩余高度，按钮被垂直居中，后续内容从卡片中部开始画。
pub fn action_row<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), f)
            .inner
    })
    .inner
}

/// 路径行（两行式）：
/// 第一行 = 标签 + 路径，同一水平容器内垂直居中，路径吃满剩余宽度；
/// 第二行 = 动作按钮，靠右排列，给路径留出整行空间。
/// `actions` 按「从右到左」的顺序添加。
/// `label_width` 为该卡片内所有标签的最大宽度，保证各行标签右对齐到同一条线。
pub fn path_field<R>(
    ui: &mut egui::Ui,
    label: &str,
    label_width: f32,
    path: &str,
    actions: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.allocate_ui(egui::vec2(label_width, theme::CTRL_H), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(label)
                                .size(theme::FS_SMALL)
                                .color(theme::TEXT_MUTED),
                        ),
                    );
                });
            });
            let width = ui.available_width().max(0.0);
            ui.add_sized(
                egui::vec2(width, theme::CTRL_H),
                egui::Label::new(
                    egui::RichText::new(path)
                        .size(theme::FS_SMALL)
                        .color(theme::TEXT_MUTED),
                )
                .truncate()
                .halign(egui::Align::LEFT),
            );
        });
    });
    action_row(ui, actions)
}

/// 测量标签文本宽度（不换行），用于多行标签右对齐到同一列宽。
pub fn label_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(theme::FS_SMALL),
            theme::TEXT_MUTED,
        )
        .size()
        .x
}

/// 状态：一个 6px 色点 + 文字，不加胶囊背景。
pub fn status_badge(ui: &mut egui::Ui, state: &RunState) {
    let color = theme::state_color(state);
    ui.horizontal(|ui| {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(8.0, 12.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, color);
        ui.add(
            egui::Label::new(
                egui::RichText::new(crate::i18n::state_label(state))
                    .size(theme::FS_SMALL)
                    .color(color),
            ),
        );
    });
}

/// 类型用普通小字，不再做彩色 capsule。
pub fn kind_text(ui: &mut egui::Ui, kind: DbKind) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(kind.label())
                .size(theme::FS_SMALL)
                .color(theme::TEXT_MUTED),
        ),
    );
}

/// 侧栏导航条目：无边框，选中 = 极淡底 + 左侧 3px 主色竖条，hover 有反馈。
/// 返回可点击 Response，由调用方决定选中 / 右键菜单。
pub fn nav_item(
    ui: &mut egui::Ui,
    id: egui::Id,
    selected: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), 52.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let resp = ui.interact(rect, id, egui::Sense::click());

    let bg = if selected {
        theme::ACCENT_SOFT
    } else if resp.hovered() {
        theme::BG_HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_BTN), bg);

    if selected {
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.top() + 9.0),
            egui::vec2(3.0, rect.height() - 18.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
    }

    let inner = egui::Rect::from_min_size(
        rect.min + egui::vec2(theme::MD, theme::SM),
        rect.size() - egui::vec2(theme::MD * 2.0, theme::SM * 2.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    content(&mut child);
    resp
}

// ---------- 四级按钮 ----------
pub fn primary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text)
            .color(Color32::WHITE)
            .size(theme::FS_BODY),
    )
    .fill(theme::ACCENT)
    .stroke(Stroke::NONE)
    .min_size(egui::vec2(84.0, theme::CTRL_H))
}

pub fn secondary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text).color(theme::TEXT_PRIMARY).size(theme::FS_BODY),
    )
    .min_size(egui::vec2(72.0, theme::CTRL_H))
}

pub fn danger_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text).color(theme::DANGER).size(theme::FS_BODY),
    )
    .min_size(egui::vec2(72.0, theme::CTRL_H))
}

pub fn ghost_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text)
            .color(theme::TEXT_MUTED)
            .size(theme::FS_SMALL),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
}

/// 顶栏页签：选中态使用主色淡底与加粗文字，未选中态保持轻量。
pub fn mode_tab(text: &str, active: bool) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text)
            .color(if active { theme::ACCENT } else { theme::TEXT_MUTED })
            .size(theme::FS_BODY)
            .strong(),
    )
    .fill(if active {
        theme::ACCENT_SOFT
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(theme::RADIUS_BTN))
    .min_size(egui::vec2(64.0, theme::CTRL_H))
}

/// 带边框的文字小按钮（📁 选择 / ⧉ 复制 / 打开 / 默认）。
/// 独立小内边距：全局 button_padding 偏大，行内多枚按钮会超宽被裁剪。
/// egui 0.31 的 Button 没有 padding 方法，这里在作用域内临时收紧后恢复。
pub fn icon_button(ui: &mut egui::Ui, text: &str, hint: &str) -> egui::Response {
    let old_padding = ui.style().spacing.button_padding;
    ui.style_mut().spacing.button_padding = egui::vec2(8.0, 2.0);
    let resp = ui.add(
        egui::Button::new(
            egui::RichText::new(text)
                .size(theme::FS_SMALL)
                .color(theme::TEXT_PRIMARY),
        )
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_BTN)),
    );
    ui.style_mut().spacing.button_padding = old_padding;
    resp.on_hover_text(hint)
}

/// 右对齐 muted 标签（Grid 左列）。
pub fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(text)
                    .size(theme::FS_SMALL)
                    .color(theme::TEXT_MUTED),
            ),
        );
    });
}

/// 可编辑控件的局部样式作用域：未激活也有浅灰描边，悬停/聚焦改用主色。
/// 只在该作用域内生效，避免污染按钮、复选框、日志工具条等全局控件。
pub fn editable_scope<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let previous = (**ui.style()).clone();
    let mut style = previous.clone();
    style.visuals.extreme_bg_color = theme::BG_CARD;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, theme::BORDER);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, theme::ACCENT);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, theme::ACCENT);

    ui.set_style(style);
    let result = add(ui);
    ui.set_style(previous);
    result
}

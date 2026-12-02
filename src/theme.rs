use eframe::egui;

use crate::model::RunState;

// ---------- 底色 ----------
pub const BG_APP: egui::Color32      = egui::Color32::from_rgb(0xF5, 0xF7, 0xFA);
pub const BG_SIDEBAR: egui::Color32  = egui::Color32::from_rgb(0xF0, 0xF3, 0xF7);
pub const BG_CARD: egui::Color32     = egui::Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const BG_TERMINAL: egui::Color32 = egui::Color32::from_rgb(0xF8, 0xFA, 0xFC);
pub const BG_HOVER: egui::Color32    = egui::Color32::from_rgb(0xE9, 0xEE, 0xF4);

// ---------- 描边 / 文字 ----------
pub const BORDER: egui::Color32        = egui::Color32::from_rgb(0xDC, 0xE2, 0xEA);
pub const TEXT_PRIMARY: egui::Color32  = egui::Color32::from_rgb(0x1F, 0x29, 0x33);
pub const TEXT_MUTED: egui::Color32    = egui::Color32::from_rgb(0x66, 0x73, 0x7F);

// ---------- 语义色（白底上必须加深） ----------
pub const ACCENT: egui::Color32      = egui::Color32::from_rgb(0x25, 0x63, 0xEB);
pub const ACCENT_SOFT: egui::Color32 = egui::Color32::from_rgb(0xE8, 0xF0, 0xFE);
pub const OK: egui::Color32          = egui::Color32::from_rgb(0x15, 0x80, 0x3D);
pub const WARN: egui::Color32        = egui::Color32::from_rgb(0xB4, 0x53, 0x09);
pub const DANGER: egui::Color32      = egui::Color32::from_rgb(0xDC, 0x26, 0x26);
pub const INFO: egui::Color32        = egui::Color32::from_rgb(0x03, 0x69, 0xA1);

// ---------- 尺寸 / 字号（保持不变） ----------
pub const FS_BODY: f32 = 13.0;
pub const FS_H1: f32 = 18.0;
pub const FS_SMALL: f32 = 11.5;
pub const CTRL_H: f32 = 28.0;
pub const APP_BAR_H: f32 = 48.0;
pub const NAV_W: f32 = 240.0;
pub const RADIUS_BTN: u8 = 6;
pub const RADIUS_CARD: u8 = 10;
pub const XS: f32 = 4.0;
pub const SM: f32 = 8.0;
pub const MD: f32 = 12.0;
pub const LG: f32 = 16.0;
pub const XL: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Light,
}

/// 固定浅色。控件皮肤交给 egui 原生 light()，不逐字段覆盖 WidgetVisuals
/// —— 这正是之前出现「深色界面 + 白色输入框」的原因。
/// 参数 _kind 暂时保留，避免改动调用方；以后要恢复双主题时再加分支。
pub fn apply_theme(ctx: &egui::Context, _kind: ThemeKind) -> bool {
    let mut style = (*ctx.style()).clone();
    let mut v = egui::Visuals::light();

    v.panel_fill = BG_APP;
    v.window_fill = BG_CARD;
    v.extreme_bg_color = BG_TERMINAL;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    v.hyperlink_color = ACCENT;
    // 不设 override_text_color：设了会覆盖所有 RichText::color()，
    // 导致精心调的语义色全部失效。
    style.visuals = v;

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 5.0);
    // egui 默认允许选中 Label 文字，侧栏条目/页签里的标签会把点击变成拖选文字，
    // 抢掉外层可点击区域的响应。全局关闭，只读文本区按需显式开启。
    style.interaction.selectable_labels = false;
    style.interaction.multi_widget_text_select = false;
    ctx.set_style(style);

    setup_fonts(ctx)
}

pub fn state_color(state: &RunState) -> egui::Color32 {
    match state {
        RunState::Stopped => TEXT_MUTED,
        RunState::Starting => INFO,
        RunState::Running => OK,
        RunState::Stopping => WARN,
        RunState::Error(_) => DANGER,
    }
}

pub fn toast_color(level: crate::state::ToastLevel) -> egui::Color32 {
    use crate::state::ToastLevel;
    match level {
        ToastLevel::Info => INFO,
        ToastLevel::Success => OK,
        ToastLevel::Warn => WARN,
        ToastLevel::Error => DANGER,
    }
}

/// 中文字体只做 Proportional 兜底，Monospace 垫底，保住日志列对齐。
/// 另外补载 Windows 的 Emoji/符号字体：📁👁🌓 等字形不在中文字体里，
/// 缺失时会显示成方块。返回 false 表示没找到中文字体。
pub fn setup_fonts(ctx: &egui::Context) -> bool {
    let candidates = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msyhl.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    let found = candidates.iter().find_map(|p| {
        std::fs::read(p).ok().map(|b| (format!("cjk-{p}"), b))
    });
    let Some((name, bytes)) = found else { return false };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert(name.clone(), egui::FontData::from_owned(bytes).into());
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, name.clone());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push(name.clone());

    // Emoji / 符号回退：egui 不做系统字体回退，📁👁🌓⭦ 等字形
    // 不在中文字体内，必须显式补载（egui 以单色绘制，形状可正常显示）。
    let symbol_fonts = [
        ("emoji-segoe", "C:/Windows/Fonts/seguiemj.ttf"),
        ("symbol-segoe", "C:/Windows/Fonts/seguisym.ttf"),
    ];
    for (name, path) in symbol_fonts {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(name.to_string());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push(name.to_string());
        }
    }

    ctx.set_fonts(fonts);
    true
}

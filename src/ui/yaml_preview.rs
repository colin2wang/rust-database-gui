use eframe::egui;

use super::widgets;
use crate::theme;

// ---------- YML 语法色（浅底，全部复用现有语义色板，白底可读） ----------
const SYN_KEY: egui::Color32 = theme::ACCENT;
const SYN_STRING: egui::Color32 = theme::OK;
const SYN_NUMBER: egui::Color32 = theme::WARN;
const SYN_KEYWORD: egui::Color32 = theme::INFO;
const SYN_COMMENT: egui::Color32 = theme::TEXT_MUTED;

/// 配置页右侧只读 YML 面板：状态芯片、行数、复制、换行切换与高亮代码文本。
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
            let font = egui::TextStyle::Monospace.resolve(ui.style());
            egui::Frame::new()
                .fill(theme::BG_TERMINAL)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_BTN))
                .inner_margin(egui::Margin::symmetric(theme::SM as i8, theme::SM as i8))
                .show(ui, |ui| {
                    if *wrap {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false; 2])
                            .max_height(available)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(highlight(yaml, &font))
                                        .wrap_mode(egui::TextWrapMode::Wrap)
                                        .selectable(true),
                                );
                            });
                    } else {
                        egui::ScrollArea::both()
                            .auto_shrink([false; 2])
                            .max_height(available)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(highlight(yaml, &font))
                                        .wrap_mode(egui::TextWrapMode::Extend)
                                        .selectable(true),
                                );
                            });
                    }
                });
        });
}

fn push(job: &mut egui::text::LayoutJob, font: &egui::FontId, text: &str, color: egui::Color32) {
    job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
}

/// 把 YML 文本整体着色成一个 LayoutJob。
/// 预览内容是程序自己序列化出来的，行级着色足够，不需要完整解析器。
fn highlight(yaml: &str, font: &egui::FontId) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let last = yaml.lines().count().saturating_sub(1);
    for (i, line) in yaml.lines().enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        highlight_line(&mut job, font, line);
        if i < last {
            push(&mut job, font, "\n", theme::TEXT_PRIMARY);
        }
    }
    job
}

fn highlight_line(job: &mut egui::text::LayoutJob, font: &egui::FontId, line: &str) {
    let (code, comment) = split_comment(line);
    if !code.is_empty() {
        highlight_code(job, font, code);
    }
    if !comment.is_empty() {
        push(job, font, comment, SYN_COMMENT);
    }
}

/// 拆出行内注释：不在引号内的 `#`（行首或前面是空白）之后视为注释。
fn split_comment(line: &str) -> (&str, &str) {
    let mut quote: Option<char> = None;
    let mut prev_space = true;
    for (i, ch) in line.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '#' && prev_space {
            return (&line[..i], &line[i..]);
        }
        prev_space = ch == ' ' || ch == '\t';
    }
    (line, "")
}

/// 着色一段去掉注释的代码：缩进、列表标记、键、值。
fn highlight_code(job: &mut egui::text::LayoutJob, font: &egui::FontId, code: &str) {
    let indent_len = code.len() - code.trim_start().len();
    if indent_len > 0 {
        push(job, font, &code[..indent_len], theme::TEXT_PRIMARY);
    }
    let rest = &code[indent_len..];

    // 剥掉行首的 "- " 列表标记（可嵌套，如 "- - key:"）。
    let mut rest = rest;
    loop {
        if rest == "-" {
            push(job, font, rest, theme::ACCENT);
            return;
        }
        match rest.strip_prefix("- ") {
            Some(stripped) => {
                push(job, font, "- ", theme::ACCENT);
                rest = stripped;
            }
            None => break,
        }
    }

    // 键：引号外的第一个后跟空格或行尾的冒号。
    if let Some((key_end, colon_len)) = find_key_colon(rest) {
        push(job, font, &rest[..key_end], SYN_KEY);
        push(
            job,
            font,
            &rest[key_end..key_end + colon_len],
            theme::TEXT_PRIMARY,
        );
        let value = &rest[key_end + colon_len..];
        if !value.is_empty() {
            push(job, font, value, value_color(value));
        }
    } else if !rest.is_empty() {
        push(job, font, rest, value_color(rest));
    }
}

/// 找到引号外第一个后跟空格或行尾的冒号，返回其下标与冒号长度（1）。
fn find_key_colon(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut quote: Option<char> = None;
    for (i, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == ':' {
            let after = bytes.get(i + 1);
            if after.is_none() || after == Some(&b' ') {
                return Some((i, 1));
            }
        }
    }
    None
}

fn value_color(value: &str) -> egui::Color32 {
    let t = value.trim();
    if t.starts_with('"') || t.starts_with('\'') {
        SYN_STRING
    } else if t.parse::<f64>().is_ok() {
        SYN_NUMBER
    } else if matches!(
        t,
        "true" | "false" | "null" | "~" | "True" | "False" | "Null" | "yes" | "no"
    ) {
        SYN_KEYWORD
    } else {
        theme::TEXT_PRIMARY
    }
}

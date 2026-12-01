use eframe::egui;

/// 窗口/任务栏图标：构建期由 build.rs 用 resvg 渲染 assets/icon.svg 生成。
pub fn window_icon() -> Option<egui::IconData> {
    let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon_128.png"));
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (width, height) = (img.width(), img.height());
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// 顶栏 24px logo：复用同一张 PNG 解码结果。
pub fn logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = window_icon()?;
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    Some(ctx.load_texture("app-logo", image, egui::TextureOptions::LINEAR))
}

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.svg");
    let svg = std::fs::read_to_string("assets/icon.svg").expect("读取 assets/icon.svg 失败");
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .expect("解析 assets/icon.svg 失败");
    let size = tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height()).expect("创建图标画布失败");
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("缺少 OUT_DIR"));
    pixmap
        .save_png(out.join("icon_128.png"))
        .expect("写出图标 PNG 失败");

    // Windows 资源管理器里的 exe 图标来自 PE 资源段：
    // 渲染多尺寸并以 BMP 编码写入 ICO（任务栏/标题栏按 BMP 解析，PNG 条目会解码失败）。
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let sizes: [u32; 4] = [16, 32, 48, 128];
        let entries: Vec<Vec<u8>> = sizes.iter().map(|&s| entry_bmp(&tree, s)).collect();
        let ico = build_ico(&sizes, &entries);
        let ico_path = out.join("icon.ico");
        std::fs::write(&ico_path, ico).expect("写出 icon.ico 失败");

        let ico_str = ico_path.to_str().expect("icon.ico 路径不是合法 UTF-8");
        winresource::WindowsResource::new()
            .set_icon(ico_str)
            .compile()
            .expect("嵌入 Windows 图标资源失败");
    }
}

/// 把 SVG 树渲染到 target×target，并编码为 ICO 的单条 BMP 条目。
fn entry_bmp(tree: &resvg::usvg::Tree, target: u32) -> Vec<u8> {
    let scale = target as f32 / 128.0;
    let mut pm = tiny_skia::Pixmap::new(target, target).expect("创建图标画布失败");
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pm.as_mut(),
    );

    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let data = pm.data(); // BGRA，预乘 alpha，自顶向下

    // BITMAPINFOHEADER：图标条目里 biHeight = 2 * 高（XOR + AND 两段）
    let mut header = [0u8; 40];
    header[0] = 40;
    header[4..8].copy_from_slice(&(w as i32).to_le_bytes());
    header[8..12].copy_from_slice(&((h as i32) * 2).to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes()); // planes
    header[14..16].copy_from_slice(&32u16.to_le_bytes()); // bpp

    // XOR 段：BGRA 自底向上，需要反预乘回原始色
    let mut xor = Vec::with_capacity(w * h * 4);
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let (b, g, r, a) = (data[i], data[i + 1], data[i + 2], data[i + 3]);
            // 预乘 alpha 反变换回原始色（a=0 时保持全透明黑）
            let un = |c: u8| ((c as u32 * 255 + a as u32 / 2) / a as u32) as u8;
            let (b, g, r) = if a == 0 {
                (0, 0, 0)
            } else {
                (un(b), un(g), un(r))
            };
            xor.extend_from_slice(&[b, g, r, a]);
        }
    }

    // AND 掩码：1bpp 自底向上，行按 32bit 对齐；全 0 表示按 alpha 通道判定
    let mask_row = w.div_ceil(32) * 4;
    let and = vec![0u8; mask_row * h];

    let mut out = Vec::with_capacity(40 + xor.len() + and.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&xor);
    out.extend_from_slice(&and);
    out
}

/// 组装 ICO 容器：目录头 + n 条目录项 + 各条目数据。
fn build_ico(sizes: &[u32], entries: &[Vec<u8>]) -> Vec<u8> {
    let n = sizes.len();
    let mut data_offset = (6 + 16 * n) as u32;
    let mut ico =
        Vec::with_capacity(data_offset as usize + entries.iter().map(|e| e.len()).sum::<usize>());
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    ico.extend_from_slice(&(n as u16).to_le_bytes());
    for (size, entry) in sizes.iter().zip(entries) {
        ico.push(*size as u8); // width
        ico.push(*size as u8); // height
        ico.push(0); // palette size
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        ico.extend_from_slice(&data_offset.to_le_bytes());
        data_offset += entry.len() as u32;
    }
    for entry in entries {
        ico.extend_from_slice(entry);
    }
    ico
}

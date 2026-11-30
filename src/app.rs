use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui;
use tokio::sync::mpsc::error::TryRecvError;
use uuid::Uuid;

use crate::config;
use crate::driver::effective_data_dir;
use crate::engine::EngineHandle;
use crate::logbuf::LogBuffer;
use crate::model::{Command, DbKind, Event, Instance, LogLevel, LogLine, RunState};

#[derive(Default)]
struct Draft {
    id: String,
    name: String,
    root: String,
    kind: Option<DbKind>,
    version: Option<String>,
    port: u16,
    error: Option<String>,
}

pub struct DbConsoleApp {
    engine: EngineHandle,
    instances: Vec<Instance>,
    states: HashMap<String, RunState>,
    logs: HashMap<String, LogBuffer>,
    detected: HashMap<String, String>,
    selected: Option<String>,
    toast: Option<String>,
    show_add: bool,
    draft: Draft,
}

impl DbConsoleApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: EngineHandle,
        instances: Vec<Instance>,
    ) -> Self {
        setup_fonts(&cc.egui_ctx);
        let mut states = HashMap::new();
        for inst in &instances {
            states.insert(inst.id.clone(), RunState::Stopped);
            if inst.auto_start {
                let _ = engine.cmd_tx.send(Command::Start {
                    id: inst.id.clone(),
                });
            }
        }
        let selected = instances.first().map(|i| i.id.clone());
        Self {
            engine,
            instances,
            states,
            logs: HashMap::new(),
            detected: HashMap::new(),
            selected,
            toast: None,
            show_add: false,
            draft: Draft::default(),
        }
    }

    fn apply(&mut self, ev: Event) {
        match ev {
            Event::Detected {
                id,
                kind,
                version,
                error,
            } => {
                if !id.is_empty() && self.draft.id == id {
                    self.draft.kind = kind;
                    self.draft.version = version;
                    self.draft.error = error;
                    if let Some(k) = kind {
                        if self.draft.port == 0 {
                            self.draft.port = k.default_port();
                        }
                        if self.draft.name.trim().is_empty() {
                            self.draft.name = format!("本地 {}", k.label());
                        }
                    }
                    return;
                }
                if let Some(e) = error {
                    self.toast = Some(e);
                } else if let Some(k) = kind {
                    if let Some(i) = self.instances.iter_mut().find(|i| i.id == id) {
                        i.kind = k;
                        i.port = k.default_port();
                        let updated = i.clone();
                        let _ = self
                            .engine
                            .cmd_tx
                            .send(Command::UpdateInstance { instance: updated });
                    }
                    self.detected.insert(id, version.unwrap_or_default());
                }
            }
            Event::State { id, state, detail } => {
                if let Some(d) = detail {
                    self.logbuf_mut(&id).push(LogLine::system(d));
                }
                if let RunState::Error(e) = &state {
                    self.logbuf_mut(&id)
                        .push(LogLine::system(format!("[ERROR] {e}")));
                }
                self.states.insert(id, state);
            }
            Event::Log { id, line } => self.logbuf_mut(&id).push(line),
            Event::Fatal { id, message } => {
                self.logbuf_mut(&id)
                    .push(LogLine::system(format!("[FATAL] {message}")));
                self.states.insert(id, RunState::Error(message));
            }
        }
    }

    fn logbuf_mut(&mut self, id: &str) -> &mut LogBuffer {
        self.logs
            .entry(id.to_string())
            .or_insert_with(|| LogBuffer::new(5000))
    }

    fn save_config(&mut self) {
        if let Err(e) = config::save(&self.instances) {
            self.toast = Some(format!("保存配置失败：{e}"));
        }
    }

    fn ui_draft(&mut self, ui: &mut egui::Ui) {
        let mut d = std::mem::take(&mut self.draft);

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("名称");
            ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(140.0));
            ui.label("解压根目录");
            ui.add(egui::TextEdit::singleline(&mut d.root).desired_width(260.0));
            if ui.button("浏览").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    d.root = dir.to_string_lossy().to_string();
                    d.kind = None;
                    d.version = None;
                    d.error = None;
                }
            }
            if ui.button("识别").clicked() {
                if d.root.trim().is_empty() {
                    d.error = Some("请先填写或选择解压根目录".into());
                } else {
                    if d.id.is_empty() {
                        d.id = Uuid::new_v4().simple().to_string();
                    }
                    d.error = None;
                    let _ = self.engine.cmd_tx.send(Command::Detect {
                        id: d.id.clone(),
                        root: PathBuf::from(&d.root),
                    });
                }
            }
            let can_add = d.kind.is_some() && !d.root.trim().is_empty();
            if ui.add_enabled(can_add, egui::Button::new("添加实例")).clicked() {
                if let Some(kind) = d.kind {
                    let mut port = if d.port == 0 { kind.default_port() } else { d.port };
                    let mut adjusted = false;
                    while self.instances.iter().any(|i| i.port == port) && port < u16::MAX {
                        port += 1;
                        adjusted = true;
                    }
                    let id = if d.id.is_empty() {
                        Uuid::new_v4().simple().to_string()
                    } else {
                        d.id.clone()
                    };
                    let root = PathBuf::from(&d.root);
                    let name = if d.name.trim().is_empty() {
                        format!("本地 {}", kind.label())
                    } else {
                        d.name.trim().to_string()
                    };
                    let user = match kind {
                        DbKind::MySql => "root",
                        DbKind::Postgres => "postgres",
                    };
                    let data_dir = if kind == DbKind::Postgres {
                        std::env::var_os("PGDATA")
                            .filter(|p| !p.is_empty())
                            .map(|p| {
                                let p = PathBuf::from(p);
                                if p.is_absolute() { p } else { root.join(p) }
                            })
                            .unwrap_or_else(|| root.join("_console").join("data"))
                    } else {
                        root.join("_console").join("data")
                    };
                    let instance = Instance {
                        id: id.clone(),
                        name,
                        kind,
                        root: root.clone(),
                        data_dir,
                        port,
                        user: user.to_string(),
                        password: None,
                        auto_start: false,
                    };
                    self.instances.push(instance.clone());
                    let _ = self
                        .engine
                        .cmd_tx
                        .send(Command::UpdateInstance { instance });
                    self.selected = Some(id.clone());
                    self.states.insert(id, RunState::Stopped);
                    self.save_config();
                    if adjusted {
                        self.toast = Some(format!("端口冲突，已自动调整为 {}", port));
                    }
                    self.show_add = false;
                    d = Draft::default();
                }
            }
            if ui.button("取消").clicked() {
                self.show_add = false;
                d = Draft::default();
            }
        });

        if let Some(v) = &d.version {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("识别结果：{v}")).color(egui::Color32::from_rgb(120, 190, 240)),
                )
                .wrap(),
            );
        }
        if let Some(e) = &d.error {
            ui.add(egui::Label::new(egui::RichText::new(e).color(error_color())).wrap());
        }
        self.draft = d;
    }

    fn ui_instances(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("实例");
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{} 个", self.instances.len()))
                        .color(egui::Color32::GRAY),
                ),
            );
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(6.0);

        let mut to_select = None;
        let mut to_delete = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for inst in &self.instances {
                let state = self
                    .states
                    .get(&inst.id)
                    .cloned()
                    .unwrap_or(RunState::Stopped);
                let (color, _) = state_color(&state);
                let is_selected = self.selected.as_deref() == Some(inst.id.as_str());
                ui.group(|ui| {
                    let resp = ui.horizontal(|ui| {
                        ui.colored_label(color, egui::RichText::new("●").size(15.0));
                        ui.selectable_label(
                            is_selected,
                            format!("{}  [{}]", shorten(&inst.name, 14), inst.kind.label()),
                        )
                    });
                    if resp.inner.clicked() {
                        to_select = Some(inst.id.clone());
                    }
                    resp.response.context_menu(|ui| {
                        if ui.button("删除实例").clicked() {
                            to_delete = Some(inst.id.clone());
                        }
                    });
                    ui.indent(format!("instance-{}", inst.id), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "127.0.0.1:{}  ·  {}",
                                    inst.port,
                                    state.label()
                                ))
                                .small()
                                .color(egui::Color32::GRAY),
                            )
                            .truncate(),
                        );
                    });
                });
                ui.add_space(4.0);
            }
            if self.instances.is_empty() {
                ui.add(
                    egui::Label::new("还没有实例，点击顶部「添加实例」开始。").wrap(),
                );
            }
        });
        if let Some(id) = to_select {
            self.selected = Some(id);
        }
        if let Some(id) = to_delete {
            self.instances.retain(|i| i.id != id);
            self.logs.remove(&id);
            self.states.remove(&id);
            if self.selected.as_deref() == Some(id.as_str()) {
                self.selected = self.instances.first().map(|i| i.id.clone());
            }
            self.save_config();
        }
    }

    fn ui_actions(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected.clone() else {
            ui.add(
                egui::Label::new("先在左侧添加或选择一个实例，这里会显示它的启动参数与操作按钮。")
                    .wrap(),
            );
            return;
        };
        let Some(idx) = self.instances.iter().position(|i| i.id == id) else {
            return;
        };
        let state = self.states.get(&id).cloned().unwrap_or(RunState::Stopped);
        let (color, _) = state_color(&state);
        let version = self.detected.get(&id).cloned().unwrap_or_default();
        let busy = state.busy();
        let mut dirty = false;

        ui.horizontal_wrapped(|ui| {
            ui.colored_label(color, egui::RichText::new("●").size(18.0));
            ui.heading(shorten(&self.instances[idx].name, 28));
            ui.add(egui::Label::new(egui::RichText::new(state.label()).color(color)));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "{} · {}",
                        self.instances[idx].kind.label(),
                        if version.is_empty() {
                            "版本未识别"
                        } else {
                            version.as_str()
                        }
                    ))
                    .color(egui::Color32::GRAY),
                ),
            );
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        ui.group(|ui| {
            let inst = &mut self.instances[idx];
            egui::Grid::new(format!("grid-{}", id))
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    ui.label("名称");
                    let w = ui.available_width().max(120.0);
                    dirty |= ui
                        .add(egui::TextEdit::singleline(&mut inst.name).desired_width(w))
                        .changed();
                    ui.end_row();

                    ui.label("根目录");
                    ui.add(egui::Label::new(inst.root.to_string_lossy().to_string()).truncate());
                    ui.end_row();

                    ui.label("数据目录");
                    ui.add(
                        egui::Label::new(effective_data_dir(inst).to_string_lossy().to_string())
                            .truncate(),
                    );
                    ui.end_row();

                    ui.label("端口");
                    dirty |= ui.add(egui::DragValue::new(&mut inst.port)).changed();
                    ui.end_row();

                    ui.label("用户");
                    let w = ui.available_width().min(180.0).max(100.0);
                    dirty |= ui
                        .add(egui::TextEdit::singleline(&mut inst.user).desired_width(w))
                        .changed();
                    ui.end_row();

                    ui.label("密码（可选）");
                    let pw = inst.password.get_or_insert_with(String::new);
                    let w = ui.available_width().min(180.0).max(100.0);
                    dirty |= ui
                        .add(egui::TextEdit::singleline(pw).password(true).desired_width(w))
                        .changed();
                    ui.end_row();

                    ui.label("启动项");
                    dirty |= ui
                        .checkbox(&mut inst.auto_start, "程序启动时自动运行")
                        .changed();
                    ui.end_row();
                });
        });

        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new("安全提示：本机开发配置，密码明文保存；请勿用于生产或公网。")
                    .color(warn_color()),
            )
            .wrap(),
        );
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            if ui.button("重新识别").clicked() {
                let _ = self.engine.cmd_tx.send(Command::Detect {
                    id: id.clone(),
                    root: self.instances[idx].root.clone(),
                });
            }
            if ui.button("打开目录").clicked() {
                open_dir(&self.instances[idx].root);
            }
            if ui.add_enabled(!busy, egui::Button::new("初始化")).clicked() {
                let _ = self.engine.cmd_tx.send(Command::Prepare { id: id.clone() });
            }
            if ui.add_enabled(!busy, egui::Button::new("启动")).clicked() {
                let _ = self.engine.cmd_tx.send(Command::Start { id: id.clone() });
            }
            if ui.add_enabled(!busy, egui::Button::new("停止")).clicked() {
                let _ = self.engine.cmd_tx.send(Command::Stop { id: id.clone() });
            }
            if ui.add_enabled(!busy, egui::Button::new("重启")).clicked() {
                let _ = self.engine.cmd_tx.send(Command::Restart { id: id.clone() });
            }
            if ui.button("保存配置").clicked() {
                dirty = true;
            }
        });
        if dirty {
            let updated = self.instances[idx].clone();
            let _ = self
                .engine
                .cmd_tx
                .send(Command::UpdateInstance { instance: updated });
            self.save_config();
        }
    }

    fn ui_logs(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected.clone() else {
            ui.add(
                egui::Label::new("先在左侧选择或添加一个实例，日志会显示在这里。").wrap(),
            );
            return;
        };
        // 暂时取出缓冲，避免 &mut self 与 HashMap 内的 &mut 借用冲突。
        let mut buf = self.logs.remove(&id).unwrap_or_else(|| LogBuffer::new(5000));

        let export_clicked = ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(egui::RichText::new("控制台日志").strong()));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("({})", shorten(&id, 10)))
                        .small()
                        .color(egui::Color32::GRAY),
                ),
            );
            ui.add_space(8.0);
            ui.checkbox(&mut buf.auto_scroll, "自动滚动");
            ui.label("级别");
            egui::ComboBox::from_id_salt(format!("log-level-{}", id))
                .selected_text(format!("{:?}", buf.level_min))
                .show_ui(ui, |ui| {
                    for lv in [
                        LogLevel::Raw,
                        LogLevel::Info,
                        LogLevel::Warn,
                        LogLevel::Error,
                    ] {
                        ui.selectable_value(&mut buf.level_min, lv, format!("{lv:?}"));
                    }
                });
            ui.label("搜索");
            ui.add(egui::TextEdit::singleline(&mut buf.filter).desired_width(150.0));
            if ui.button("清空").clicked() {
                buf.lines.clear();
            }
            ui.button("导出").clicked()
        });
        if export_clicked.inner {
            self.export_logs(&buf);
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        let idx = buf.visible();
        if idx.is_empty() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new("暂无日志。启动实例后，这里会实时显示数据库原始输出。")
                        .color(egui::Color32::GRAY),
                )
                .wrap(),
            );
        }
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .stick_to_bottom(buf.auto_scroll)
            .animated(false)
            .show_rows(ui, row_h, idx.len(), |ui, range| {
                for &i in idx.iter().skip(range.start).take(range.end - range.start) {
                    let l = &buf.lines[i];
                    let color = match l.level {
                        LogLevel::Error => error_color(),
                        LogLevel::Warn => warn_color(),
                        LogLevel::System => egui::Color32::from_rgb(120, 190, 240),
                        _ => egui::Color32::LIGHT_GRAY,
                    };
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{} ", l.ts.format("%H:%M:%S%.3f")));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(l.text.as_str())
                                    .monospace()
                                    .color(color),
                            )
                            .truncate(),
                        );
                    });
                }
            });

        self.logs.insert(id, buf);
    }

    fn export_logs(&mut self, buf: &LogBuffer) {
        let idx = buf.visible();
        if idx.is_empty() {
            self.toast = Some("当前没有可导出的日志".into());
            return;
        }
        let name = format!(
            "db-console-{}-{}.log",
            self.selected.clone().unwrap_or_else(|| "instance".into()),
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let Some(path) = rfd::FileDialog::new().set_file_name(&name).save_file() else {
            return;
        };
        let mut text = String::new();
        for i in idx {
            let l = &buf.lines[i];
            text.push_str(&format!(
                "{} [{:?}/{:?}] {}\n",
                l.ts.format("%Y-%m-%d %H:%M:%S%.3f"),
                l.stream,
                l.level,
                l.text
            ));
        }
        match std::fs::write(&path, &text) {
            Ok(()) => self.toast = Some(format!("日志已导出：{}", path.display())),
            Err(e) => self.toast = Some(format!("导出日志失败：{e}")),
        }
    }
}

impl eframe::App for DbConsoleApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut got = false;
        let mut count = 0;
        // 单帧最多处理 200 条事件，剩余留到下一帧，避免高频日志卡帧。
        while count < 200 {
            match self.engine.evt_rx.try_recv() {
                Ok(ev) => {
                    self.apply(ev);
                    got = true;
                    count += 1;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        if got {
            ctx.request_repaint();
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(egui::RichText::new("多数据库启动控制台").size(18.0).strong());
                    ui.add_space(10.0);
                    let label = if self.show_add { "收起" } else { "添加实例" };
                    if ui.button(label).clicked() {
                        self.show_add = !self.show_add;
                        self.draft = Draft::default();
                    }
                });
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "仅用于本机开发：MySQL root 空密码 / PostgreSQL trust 认证，勿用于生产或公网",
                        )
                        .color(warn_color()),
                    )
                    .wrap(),
                );
                if self.show_add {
                    self.ui_draft(ui);
                }
                if let Some(t) = self.toast.clone() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("关闭提示").clicked() {
                            self.toast = None;
                        }
                        ui.add(
                            egui::Label::new(egui::RichText::new(t).color(error_color()))
                                .wrap(),
                        );
                    });
                }
            });
        });

        egui::SidePanel::left("instances")
            .default_width(250.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .inner_margin(8.0)
                    .show(ui, |ui| self.ui_instances(ui));
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.vertical(|ui| {
                    self.ui_actions(ui);
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);
                    self.ui_logs(ui);
                });
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.engine.cmd_tx.send(Command::ShutdownAll);
        self.save_config();
        // 给引擎一点时间执行优雅停止；kill_on_drop 是最后兜底。
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

fn state_color(state: &RunState) -> (egui::Color32, &'static str) {
    match state {
        RunState::Stopped => (egui::Color32::GRAY, "停止"),
        RunState::Starting => (egui::Color32::from_rgb(90, 170, 240), "启动中"),
        RunState::Running => (egui::Color32::from_rgb(90, 210, 120), "运行中"),
        RunState::Stopping => (egui::Color32::from_rgb(235, 195, 90), "停止中"),
        RunState::Error(_) => (error_color(), "错误"),
    }
}

fn warn_color() -> egui::Color32 {
    egui::Color32::from_rgb(230, 190, 90)
}

fn error_color() -> egui::Color32 {
    egui::Color32::from_rgb(240, 110, 100)
}

fn shorten(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let keep = max.saturating_sub(1);
        format!("{}…", chars[..keep].iter().collect::<String>())
    }
}

fn open_dir(path: &Path) {
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let program = "xdg-open";
    let _ = std::process::Command::new(program).arg(path).spawn();
}

fn setup_fonts(ctx: &egui::Context) {
    // egui 默认字体不含中文，优先加载系统中文字体。
    let candidates = [
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msyhl.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    let mut chosen = None;
    for (i, p) in candidates.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(p) {
            chosen = Some((format!("cjk-{i}"), bytes));
            break;
        }
    }
    if let Some((name, bytes)) = chosen {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert(name.clone(), egui::FontData::from_owned(bytes).into());
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().insert(0, name.clone());
        }
        ctx.set_fonts(fonts);
    }
}

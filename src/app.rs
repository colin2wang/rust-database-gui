use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use tokio::sync::mpsc::error::TryRecvError;

use crate::config;
use crate::engine::EngineHandle;
use crate::i18n;
use crate::model::{Command, DbKind, DetectTarget, Event, Instance, LogLine, RunState};
use crate::state::{apply_detected_to_instance, Draft, InstanceView, Toast, ToastLevel};
use crate::theme::{self, ThemeKind};
use crate::ui;

pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
pub(crate) const TOAST_TTL: Duration = Duration::from_secs(4);
/// 端口占用探测的最小间隔：port_open 是阻塞 TCP 连接，不能每帧执行。
const PORT_PROBE_INTERVAL: Duration = Duration::from_secs(2);

pub struct DbConsoleApp {
    pub(crate) engine: EngineHandle,
    pub(crate) views: BTreeMap<String, InstanceView>,
    pub(crate) selected: Option<String>,
    pub(crate) toast: Option<Toast>,
    pub(crate) show_add: bool,
    pub(crate) draft: Draft,
    pub(crate) search: String,
    pub(crate) show_password: bool,
    /// (实例 id, 数据目录输入框文本)；留空 = 使用数据库默认数据目录。
    pub(crate) data_dir_buf: (String, String),
    pub(crate) logo: Option<egui::TextureHandle>,
    pub(crate) save_due: Option<Instant>,
    /// (探测时刻, 端口, 是否被占用)；详情区每帧读缓存，过期才重新探测。
    port_probe: Option<(Instant, u16, bool)>,
}

impl DbConsoleApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: EngineHandle,
        instances: Vec<Instance>,
    ) -> Self {
        // apply_theme 内部会调用 setup_fonts，返回值表示中文字体是否就绪
        let fonts_ok = theme::apply_theme(&cc.egui_ctx, ThemeKind::Light);
        let logo = crate::icons::logo_texture(&cc.egui_ctx);
        let mut views = BTreeMap::new();
        for inst in instances {
            if inst.auto_start {
                let _ = engine.cmd_tx.send(Command::Start { id: inst.id.clone() });
            }
            views.insert(inst.id.clone(), InstanceView::new(inst));
        }
        let selected = views.keys().next().cloned();
        let mut app = Self {
            engine,
            views,
            selected,
            toast: None,
            show_add: false,
            draft: Draft::default(),
            search: String::new(),
            show_password: false,
            data_dir_buf: (String::new(), String::new()),
            logo,
            save_due: None,
            port_probe: None,
        };
        if !fonts_ok {
            app.toast = Some(Toast::new(
                ToastLevel::Warn,
                i18n::t().font_missing,
            ));
        }
        app
    }

    fn apply(&mut self, ev: Event) {
        match ev {
            Event::Detected {
                target,
                kind,
                version,
                error,
            } => {
                let id = target.id().to_string();
                if let DetectTarget::Draft(_) = &target {
                    // 草稿已关闭（id 被重置为空）时，迟到的识别事件直接丢弃。
                    if self.draft.id == id && !id.is_empty() {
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
                    }
                    return;
                }
                if let Some(e) = error {
                    self.toast = Some(Toast::new(ToastLevel::Error, e));
                } else if let Some(k) = kind {
                    if let Some(view) = self.views.get_mut(&id) {
                        let changed = apply_detected_to_instance(view, k, version.clone());
                        if changed {
                            let _ = self
                                .engine
                                .cmd_tx
                                .send(Command::UpdateInstance { instance: view.config.clone() });
                        }
                    }
                }
            }
            Event::State { id, state, detail } => {
                if let Some(v) = self.views.get_mut(&id) {
                    if let Some(d) = detail {
                        v.logs.push(LogLine::system(d));
                    }
                    if let RunState::Error(e) = &state {
                        v.logs.push(LogLine::system(format!("[ERROR] {e}")));
                    }
                    match &state {
                        RunState::Running if v.started_at.is_none() => {
                            v.started_at = Some(Instant::now());
                        }
                        RunState::Stopped => v.started_at = None,
                        _ => {}
                    }
                    v.state = state;
                }
            }
            Event::Log { id, line } => {
                if let Some(v) = self.views.get_mut(&id) {
                    v.logs.push(line);
                }
            }
            Event::Fatal { id, message } => {
                if let Some(v) = self.views.get_mut(&id) {
                    v.logs.push(LogLine::system(format!("[FATAL] {message}")));
                    v.state = RunState::Error(message);
                }
            }
        }
    }

    /// 从草稿创建实例：端口冲突自动 +1，数据目录与驱动侧规则一致。
    pub(crate) fn add_from_draft(&mut self, d: Draft) -> Draft {
        let Some(kind) = d.kind else { return d };
        if d.root.trim().is_empty() {
            return d;
        }
        let port_base = if d.port == 0 { kind.default_port() } else { d.port };
        let taken: Vec<Instance> = self.views.values().map(|v| v.config.clone()).collect();
        let (port, adjusted) = ui::adjust_port(&taken, port_base);
        let id = if d.id.is_empty() {
            uuid::Uuid::new_v4().simple().to_string()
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
        let instance = Instance {
            id: id.clone(),
            name,
            kind,
            root: root.clone(),
            data_dir: crate::driver::default_data_dir(kind, &root),
            port,
            user: user.to_string(),
            password: None,
            auto_start: false,
            port_is_custom: false,
        };
        let _ = self
            .engine
            .cmd_tx
            .send(Command::UpdateInstance { instance: instance.clone() });
        self.views.insert(id.clone(), InstanceView::new(instance));
        self.selected = Some(id);
        self.mark_save();
        if adjusted {
            self.toast =
                Some(Toast::new(ToastLevel::Info, i18n::port_adjust(port)));
        }
        self.show_add = false;
        Draft::default()
    }

    pub(crate) fn mark_save(&mut self) {
        self.save_due = Some(Instant::now());
    }

    /// 端口占用探测（带 2 秒缓存）。port_open 是阻塞 TCP 连接，
    /// 详情区每帧调用会卡住 UI 线程，必须走缓存。
    pub(crate) fn probe_port(&mut self, port: u16) -> bool {
        if let Some((t, p, used)) = self.port_probe {
            if p == port && t.elapsed() < PORT_PROBE_INTERVAL {
                return used;
            }
        }
        let used = crate::driver::port_open(port);
        self.port_probe = Some((Instant::now(), port, used));
        used
    }

    fn save_config(&mut self) {
        let instances: Vec<Instance> =
            self.views.values().map(|v| v.config.clone()).collect();
        if let Err(e) = config::save(&instances) {
            self.toast = Some(Toast::new(ToastLevel::Error, i18n::save_fail(&e.to_string())));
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

        // Toast 自动消失：到期清除，未到期安排唤醒。
        if let Some(t) = &self.toast {
            if t.expired(TOAST_TTL) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(TOAST_TTL.saturating_sub(t.born.elapsed()));
            }
        }
        // 落盘 debounce：500ms 静默窗口内合并为一次写入。
        if let Some(due) = self.save_due {
            if due.elapsed() >= SAVE_DEBOUNCE {
                self.save_due = None;
                self.save_config();
            } else {
                ctx.request_repaint_after(SAVE_DEBOUNCE - due.elapsed());
            }
        }

        self.show_root(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.engine.cmd_tx.send(Command::ShutdownAll);
        self.save_config();
        // 给引擎一点时间执行优雅停止；kill_on_drop 是最后兜底。
        std::thread::sleep(Duration::from_millis(300));
    }
}

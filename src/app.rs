use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use tokio::sync::mpsc::error::TryRecvError;

use crate::config;
use crate::engine::EngineHandle;
use crate::i18n;
use crate::model::{Command, DetectTarget, Event, Instance, LogLine, RunState};
use crate::state::{
    AppMode, ConfigDraft, Draft, InstanceView, ShutdownState, Toast, ToastLevel,
    apply_detected_to_draft,
};
use crate::theme::{self, ThemeKind};
use crate::ui;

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
    pub(crate) mode: AppMode,
    /// 按实例 id 缓存未保存的配置草稿；切换页签或实例不会丢失。
    pub(crate) config_drafts: BTreeMap<String, ConfigDraft>,
    pub(crate) yaml_wrap: bool,
    /// (实例 id, 草稿版本, YML 文本)；仅草稿变化时重新序列化。
    pub(crate) yaml_preview_cache: Option<(String, u64, String)>,
    pub(crate) logo: Option<egui::TextureHandle>,
    /// (探测时刻, 端口, 是否被占用)；配置页每帧读缓存，过期才重新探测。
    port_probe: Option<(Instant, u16, bool)>,
    /// 退出前仍有数据库运行时显示关闭进度对话框。
    pub(crate) shutdown: Option<ShutdownState>,
    /// configs/instances 目录上次观察到的签名；变化即热重载。
    disk_signature: Option<u64>,
    /// 启动或热重载时的配置读取错误。错误存在期间禁止自动保存，
    /// 避免无效配置导致应用退出时覆盖或删除原文件。
    config_load_error: Option<String>,
}

impl DbConsoleApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: EngineHandle,
        instances: Vec<Instance>,
        startup_error: Option<String>,
    ) -> Self {
        // apply_theme 内部会调用 setup_fonts，返回值表示中文字体是否就绪
        let fonts_ok = theme::apply_theme(&cc.egui_ctx, ThemeKind::Light);
        let logo = crate::icons::logo_texture(&cc.egui_ctx);
        let mut views = BTreeMap::new();
        for inst in instances {
            if inst.auto_start {
                let _ = engine.cmd_tx.send(Command::Start {
                    id: inst.id.clone(),
                });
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
            mode: AppMode::Config,
            config_drafts: BTreeMap::new(),
            yaml_wrap: false,
            yaml_preview_cache: None,
            logo,
            port_probe: None,
            shutdown: None,
            disk_signature: config::instances_signature(),
            config_load_error: startup_error.clone(),
        };
        if let Some(error) = startup_error {
            app.toast = Some(Toast::new(
                ToastLevel::Error,
                format!("配置读取失败，已禁用保存以保护原文件：{error}"),
            ));
        } else if !fonts_ok {
            app.toast = Some(Toast::new(ToastLevel::Warn, i18n::t().font_missing));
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
                    let saved = self.views.get(&id).map(|v| v.config.clone());
                    if let Some(saved) = saved {
                        let draft = self
                            .config_drafts
                            .entry(id.clone())
                            .or_insert_with(|| ConfigDraft::from_instance(&saved));
                        let _ = apply_detected_to_draft(draft, k);
                    }
                    if let Some(view) = self.views.get_mut(&id) {
                        view.detected_version = version;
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
        let port_base = if d.port == 0 {
            kind.default_port()
        } else {
            d.port
        };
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
        let instance = Instance {
            id: id.clone(),
            name,
            kind,
            root: root.clone(),
            data_dir: crate::driver::default_data_dir(kind, &root),
            port,
            user: ConfigDraft::default_user(kind).to_string(),
            password: None,
            auto_start: false,
            port_is_custom: false,
        };
        let _ = self.engine.cmd_tx.send(Command::UpdateInstance {
            instance: instance.clone(),
        });
        self.views.insert(id.clone(), InstanceView::new(instance));
        self.selected = Some(id.clone());
        self.config_drafts.remove(&id);
        self.yaml_preview_cache = None;
        self.save_config();
        if adjusted {
            self.toast = Some(Toast::new(ToastLevel::Info, i18n::port_adjust(port)));
        }
        self.show_add = false;
        Draft::default()
    }

    /// 端口占用探测（带 2 秒缓存）。port_open 是阻塞 TCP 连接，
    /// 配置页每帧调用会卡住 UI 线程，必须走缓存。
    pub(crate) fn probe_port(&mut self, port: u16) -> bool {
        match self.port_probe {
            Some((t, p, used)) if p == port && t.elapsed() < PORT_PROBE_INTERVAL => {
                return used;
            }
            _ => {}
        }
        let used = crate::driver::port_open(port);
        self.port_probe = Some((Instant::now(), port, used));
        used
    }

    /// 磁盘配置变化后重载：更新已存实例、新增实例、移除已消失的实例。
    /// 存在未保存草稿的实例跳过覆盖，避免外部改动冲掉用户正在编辑的内容。
    pub(crate) fn reload_from_disk(&mut self) {
        let instances = match config::load() {
            Ok(list) => {
                self.config_load_error = None;
                list
            }
            Err(e) => {
                let message = e.to_string();
                self.config_load_error = Some(message.clone());
                self.toast = Some(Toast::new(ToastLevel::Error, message));
                return;
            }
        };
        let mut on_disk = std::collections::HashSet::new();
        for inst in instances {
            on_disk.insert(inst.id.clone());
            match self.views.get_mut(&inst.id) {
                Some(view) => {
                    if self
                        .config_drafts
                        .get(&inst.id)
                        .map(|d| d.dirty)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    if view.config != inst {
                        self.config_drafts.remove(&inst.id);
                        view.config = inst.clone();
                        let _ = self
                            .engine
                            .cmd_tx
                            .send(Command::UpdateInstance { instance: inst });
                    }
                }
                None => {
                    let _ = self.engine.cmd_tx.send(Command::UpdateInstance {
                        instance: inst.clone(),
                    });
                    self.views.insert(inst.id.clone(), InstanceView::new(inst));
                }
            }
        }
        // 移除磁盘上已消失且未在运行的实例；运行中的保留，等停止后再清。
        let removed: Vec<String> = self
            .views
            .iter()
            .filter(|(id, v)| {
                !on_disk.contains(*id) && !v.state.busy() && !matches!(v.state, RunState::Running)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &removed {
            self.views.remove(id);
            self.config_drafts.remove(id);
            let _ = self
                .engine
                .cmd_tx
                .send(Command::RemoveInstance { id: id.clone() });
        }
        if self
            .selected
            .as_ref()
            .map(|s| !self.views.contains_key(s))
            .unwrap_or(false)
        {
            self.selected = self.views.keys().next().cloned();
        }
        self.yaml_preview_cache = None;
    }

    /// 立即持久化当前已确认实例配置。结构操作（添加/删除）与退出时调用。
    pub(crate) fn save_config(&mut self) {
        if let Some(error) = &self.config_load_error {
            self.toast = Some(Toast::new(
                ToastLevel::Error,
                format!("配置读取失败，已禁用保存以保护原文件：{error}"),
            ));
            return;
        }
        let instances: Vec<Instance> = self.views.values().map(|v| v.config.clone()).collect();
        if let Err(e) = config::save(&instances) {
            self.toast = Some(Toast::new(
                ToastLevel::Error,
                i18n::save_fail(&e.to_string()),
            ));
        }
        // 落盘后刷新签名，避免自己的写入被当作外部修改触发重载。
        self.disk_signature = config::instances_signature();
    }

    /// 提交指定实例的配置草稿：写回运行视图、同步引擎并落盘。
    pub(crate) fn save_config_draft(&mut self, id: &str) {
        let saved = {
            let Some(draft) = self.config_drafts.get_mut(id) else {
                return;
            };
            debug_assert_eq!(draft.id, id);
            if !draft.dirty {
                return;
            }
            draft.commit();
            draft.editing.clone()
        };
        if let Some(view) = self.views.get_mut(id) {
            view.config = saved.clone();
        }
        let _ = self
            .engine
            .cmd_tx
            .send(Command::UpdateInstance { instance: saved });
        self.save_config();
        self.toast = Some(Toast::new(ToastLevel::Success, i18n::t().config_saved));
    }

    pub(crate) fn cancel_config_draft(&mut self, id: &str) {
        if let Some(draft) = self.config_drafts.get_mut(id) {
            draft.cancel();
        }
    }

    pub(crate) fn reset_config_draft(&mut self, id: &str) {
        let saved = self.views.get(id).map(|v| v.config.clone());
        if let Some(saved) = saved {
            let draft = self
                .config_drafts
                .entry(id.to_string())
                .or_insert_with(|| ConfigDraft::from_instance(&saved));
            draft.reset_to_default();
        }
    }

    pub(crate) fn has_dirty_draft(&self, id: &str) -> bool {
        self.config_drafts.get(id).map(|d| d.dirty).unwrap_or(false)
    }

    pub(crate) fn any_dirty_draft(&self) -> bool {
        self.config_drafts.values().any(|d| d.dirty)
    }

    /// 根据草稿版本缓存 YML 文本，避免每帧重复序列化。
    pub(crate) fn yaml_preview(&mut self, id: &str, draft: &ConfigDraft) -> String {
        match &self.yaml_preview_cache {
            Some((cached_id, revision, text)) if cached_id == id && *revision == draft.revision => {
                return text.clone();
            }
            _ => {}
        }
        let text = config::instance_to_yaml(&draft.editing)
            .unwrap_or_else(|e| format!("# YML 序列化失败: {e}\n"));
        self.yaml_preview_cache = Some((id.to_string(), draft.revision, text.clone()));
        text
    }

    /// 拦截窗口关闭：仍有运行中的数据库时先显示关闭进度对话框，
    /// 等引擎确认全部停止后再主动请求关闭窗口。
    pub(crate) fn handle_shutdown(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());

        if self.shutdown.is_none() && close_requested {
            let pending: Vec<(String, String)> = self
                .views
                .iter()
                .filter(|(_, v)| {
                    matches!(
                        v.state,
                        RunState::Running
                            | RunState::Starting
                            | RunState::Stopping
                            | RunState::Error(_)
                    )
                })
                .map(|(id, v)| (id.clone(), v.config.name.clone()))
                .collect();
            if !pending.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.shutdown = Some(ShutdownState {
                    instances: pending,
                    started_at: Instant::now(),
                    done: false,
                    closing_requested: false,
                    finished_at: None,
                });
                let _ = self.engine.cmd_tx.send(Command::ShutdownAll);
                ctx.request_repaint();
                return;
            }
        }

        let Some(state) = self.shutdown.as_mut() else {
            return;
        };

        // 用户再次点关闭按钮：完成前持续拦截。
        if close_requested && !state.closing_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        if !state.done
            && (self.engine.shutdown_done_rx.try_recv().is_ok()
                || state.started_at.elapsed() >= Duration::from_secs(60))
        {
            state.done = true;
        }

        if state.done {
            if state.finished_at.is_none() {
                state.finished_at = Some(Instant::now());
                ctx.request_repaint_after(Duration::from_millis(600));
            } else if state
                .finished_at
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(600))
                && !state.closing_requested
            {
                state.closing_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

impl eframe::App for DbConsoleApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 定期醒来轮询 configs/*.yml 的外部修改（手动编辑热重载）。
        ctx.request_repaint_after(Duration::from_secs(2));
        if config::instances_signature() != self.disk_signature {
            self.disk_signature = config::instances_signature();
            self.reload_from_disk();
        }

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
        self.show_root(ctx);
        self.handle_shutdown(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.engine.cmd_tx.send(Command::ShutdownAll);
        self.save_config();
        // 对话框流程已等待引擎确认，无需重复等待。
        if self.shutdown.is_none() {
            let _ = self
                .engine
                .shutdown_done_rx
                .recv_timeout(Duration::from_secs(60));
        }
    }
}

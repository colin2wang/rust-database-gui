use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::driver::{auto_detect, decode_output, driver_for, logs_dir};
use crate::model::{Command, Event, Instance, LogLevel, LogLine, RunState, StreamKind};

pub struct EngineHandle {
    pub cmd_tx: UnboundedSender<Command>,
    pub evt_rx: UnboundedReceiver<Event>,
    /// 引擎完成 ShutdownAll 后的确认信号，UI 退出前等待它以确保数据库已关闭。
    pub shutdown_done_rx: std_mpsc::Receiver<()>,
}

pub fn spawn_engine(instances: Vec<Instance>) -> EngineHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Command>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<Event>();
    let (done_tx, done_rx) = std_mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("db-engine".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(command_loop(instances, cmd_rx, evt_tx, done_tx));
        })
        .expect("spawn engine thread");
    EngineHandle {
        cmd_tx,
        evt_rx,
        shutdown_done_rx: done_rx,
    }
}

/// 运行中的实例：supervisor task 独占 Child，这里只保留强制终止令牌与存活标记。
struct Managed {
    cancel: CancellationToken,
    alive: Arc<AtomicBool>,
    /// 实际启动进程时使用的配置快照。运行中修改端口、密码或用户后，
    /// 停止命令仍必须使用这份配置，否则可能连接不到原进程。
    instance: Instance,
}

/// 子进程自然退出后 supervisor 只上报状态，不清 running 条目；
/// 用 alive 标记识别残留并在下次操作前清掉，避免「启动」被静默忽略。
fn prune_stale(running: &mut HashMap<String, Managed>, id: &str) -> bool {
    if running
        .get(id)
        .is_some_and(|m| !m.alive.load(Ordering::SeqCst))
    {
        running.remove(id);
        true
    } else {
        false
    }
}

async fn command_loop(
    instances: Vec<Instance>,
    mut cmd_rx: UnboundedReceiver<Command>,
    evt_tx: UnboundedSender<Event>,
    done_tx: std_mpsc::SyncSender<()>,
) {
    let mut table: HashMap<String, Instance> =
        instances.into_iter().map(|i| (i.id.clone(), i)).collect();
    let mut running: HashMap<String, Managed> = HashMap::new();

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            Command::Detect { target, root } => {
                // 版本探测会启动外部命令并等待其输出，放入阻塞线程池，
                // 避免卡住命令循环中的 Stop / ShutdownAll。
                let result = tokio::task::spawn_blocking(move || auto_detect(&root)).await;
                let event = match result {
                    Ok(Ok((kind, version))) => Event::Detected {
                        target,
                        kind: Some(kind),
                        version,
                        error: None,
                    },
                    Ok(Err(e)) => Event::Detected {
                        target,
                        kind: None,
                        version: None,
                        error: Some(e.to_string()),
                    },
                    Err(e) => Event::Detected {
                        target,
                        kind: None,
                        version: None,
                        error: Some(format!("识别任务异常终止：{e}")),
                    },
                };
                let _ = evt_tx.send(event);
            }
            Command::Prepare { id } => {
                if let Some(inst) = table.get(&id).cloned() {
                    match prepare_async(inst, evt_tx.clone()).await {
                        Ok(()) => {}
                        Err(e) => {
                            let _ = evt_tx.send(Event::State {
                                id,
                                state: RunState::Error(e.to_string()),
                                detail: None,
                            });
                        }
                    }
                }
            }
            Command::Start { id } => {
                if prune_stale(&mut running, &id) {
                    let _ = evt_tx.send(Event::Log {
                        id: id.clone(),
                        line: LogLine::system("[WARN] 检测到残留运行记录，已清理"),
                    });
                }
                if running.contains_key(&id) {
                    let _ = evt_tx.send(Event::Log {
                        id: id.clone(),
                        line: LogLine::system("[WARN] 实例已在运行，忽略重复启动"),
                    });
                    continue;
                }
                let Some(inst) = table.get(&id).cloned() else {
                    let _ = evt_tx.send(Event::Log {
                        id: id.clone(),
                        line: LogLine::system(
                            "[ERROR] 引擎配置中不存在该实例，请保存配置或重启程序",
                        ),
                    });
                    continue;
                };
                let _ = evt_tx.send(Event::State {
                    id: id.clone(),
                    state: RunState::Starting,
                    detail: None,
                });
                match start_async(inst, &mut running, evt_tx.clone()).await {
                    Ok(()) => {
                        let _ = evt_tx.send(Event::State {
                            id,
                            state: RunState::Running,
                            detail: None,
                        });
                    }
                    Err(e) => {
                        let _ = evt_tx.send(Event::State {
                            id,
                            state: RunState::Error(e.to_string()),
                            detail: None,
                        });
                    }
                }
            }
            Command::Stop { id } => {
                prune_stale(&mut running, &id);
                if !running.contains_key(&id) {
                    let _ = evt_tx.send(Event::State {
                        id,
                        state: RunState::Stopped,
                        detail: None,
                    });
                    continue;
                }
                let _ = evt_tx.send(Event::State {
                    id: id.clone(),
                    state: RunState::Stopping,
                    detail: None,
                });
                // Stopped 由 supervisor 在子进程真正退出时上报，此处只在失败时发 Error。
                if let Err(e) = stop_async(&id, &table, &mut running, evt_tx.clone()).await {
                    let _ = evt_tx.send(Event::State {
                        id,
                        state: RunState::Error(e.to_string()),
                        detail: None,
                    });
                }
            }
            Command::Restart { id } => {
                prune_stale(&mut running, &id);
                if running.contains_key(&id) {
                    match stop_async(&id, &table, &mut running, evt_tx.clone()).await {
                        Ok(()) => {}
                        Err(e) => {
                            let _ = evt_tx.send(Event::Log {
                                id: id.clone(),
                                line: LogLine::system(format!("[WARN] 重启前停止失败：{e}")),
                            });
                        }
                    }
                }
                let Some(inst) = table.get(&id).cloned() else {
                    continue;
                };
                let _ = evt_tx.send(Event::State {
                    id: id.clone(),
                    state: RunState::Starting,
                    detail: None,
                });
                match start_async(inst, &mut running, evt_tx.clone()).await {
                    Ok(()) => {
                        let _ = evt_tx.send(Event::State {
                            id,
                            state: RunState::Running,
                            detail: None,
                        });
                    }
                    Err(e) => {
                        let _ = evt_tx.send(Event::State {
                            id,
                            state: RunState::Error(e.to_string()),
                            detail: None,
                        });
                    }
                }
            }
            Command::UpdateInstance { instance } => {
                table.insert(instance.id.clone(), instance);
            }
            Command::RemoveInstance { id } => {
                // 运行中的实例先停止，再从 table 移除，避免残留可误启动的条目。
                // 已自然退出的陈旧记录必须先清理，不能再执行停止命令，
                // 否则可能误停占用同一端口的其他数据库进程。
                prune_stale(&mut running, &id);
                if running.contains_key(&id) {
                    let _ = stop_async(&id, &table, &mut running, evt_tx.clone()).await;
                }
                table.remove(&id);
            }
            Command::ShutdownAll => {
                let ids: Vec<String> = running.keys().cloned().collect();
                for id in ids {
                    prune_stale(&mut running, &id);
                    if !running.contains_key(&id) {
                        continue;
                    }
                    let _ = evt_tx.send(Event::State {
                        id: id.clone(),
                        state: RunState::Stopping,
                        detail: None,
                    });
                    if let Err(e) = stop_async(&id, &table, &mut running, evt_tx.clone()).await {
                        let _ = evt_tx.send(Event::Log {
                            id: id.clone(),
                            line: LogLine::system(format!("[WARN] 退出前停止失败：{e}")),
                        });
                        // 优雅停止失败时强制终止，避免残留数据库进程。
                        if let Some(m) = running.remove(&id) {
                            m.cancel.cancel();
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                }
                break;
            }
        }
    }
    // ShutdownAll 完成或命令通道关闭：通知 UI 可以安全退出。
    let _ = done_tx.try_send(());
}

async fn prepare_async(inst: Instance, tx: UnboundedSender<Event>) -> Result<()> {
    let d = driver_for(inst.kind);
    let id = inst.id.clone();
    let emit = move |s: String| {
        let _ = tx.send(Event::Log {
            id: id.clone(),
            line: LogLine::system(s),
        });
    };
    tokio::task::spawn_blocking(move || d.prepare(&inst, &emit)).await??;
    Ok(())
}

async fn start_async(
    inst: Instance,
    running: &mut HashMap<String, Managed>,
    tx: UnboundedSender<Event>,
) -> Result<()> {
    let d = driver_for(inst.kind);
    // 启动前自动做一次幂等 prepare，用户可以直接点「启动」。
    prepare_async(inst.clone(), tx.clone()).await?;
    let spec = d.start_spec(&inst)?;

    let mut cmd = tokio::process::Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        cmd.creation_flags(0x0800_0000 | 0x0000_0200);
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("启动 {} 失败：{}", inst.name, spec.program.display()))?;
    let stdout = child.stdout.take().context("stdout 未接管")?;
    let stderr = child.stderr.take().context("stderr 未接管")?;

    let cancel = CancellationToken::new();
    let alive = Arc::new(AtomicBool::new(true));
    let ldir = logs_dir(&inst);
    let _ = std::fs::create_dir_all(&ldir);
    pipe_to_logs(
        inst.id.clone(),
        StreamKind::Stdout,
        stdout,
        tx.clone(),
        ldir.join(format!("{}.stdout.log", inst.id)),
    );
    pipe_to_logs(
        inst.id.clone(),
        StreamKind::Stderr,
        stderr,
        tx.clone(),
        ldir.join(format!("{}.stderr.log", inst.id)),
    );

    // supervisor 独占 Child：同时等待「自然退出」与「强制终止」两个信号。
    let id2 = inst.id.clone();
    let tx2 = tx.clone();
    let cancel2 = cancel.clone();
    let alive2 = alive.clone();
    tokio::spawn(async move {
        let mut child = child;
        tokio::select! {
            status = child.wait() => {
                let state = match status {
                    Ok(s) if s.success() => RunState::Stopped,
                    Ok(s) => RunState::Error(format!("进程退出，code={:?}", s.code())),
                    Err(e) => RunState::Error(format!("wait 失败：{e}")),
                };
                let _ = tx2.send(Event::State { id: id2.clone(), state, detail: None });
            }
            _ = cancel2.cancelled() => {
                // 优雅命令超时后的兜底：先 kill 再 reap，避免僵尸进程。
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = tx2.send(Event::State {
                    id: id2.clone(),
                    state: RunState::Stopped,
                    detail: Some("优雅停止超时，已强制终止".into()),
                });
            }
        }
        alive2.store(false, Ordering::SeqCst);
    });

    running.insert(
        inst.id.clone(),
        Managed {
            cancel,
            alive,
            instance: inst,
        },
    );
    Ok(())
}

/// 全生命周期常驻读取管道，防止缓冲区写满把数据库进程卡死。
fn pipe_to_logs<R>(
    id: String,
    stream: StreamKind,
    reader: R,
    tx: UnboundedSender<Event>,
    log_file: PathBuf,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let mut reader = BufReader::new(reader);
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_file)
            .ok();
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf).await {
                Ok(0) => break,
                Ok(_) => {
                    while matches!(buf.last(), Some(&b'\n') | Some(&b'\r')) {
                        buf.pop();
                    }
                    // Windows 子进程输出为 GBK 时正确解码，UTF-8 时原样使用。
                    let text = decode_output(&buf);
                    if let Some(f) = f.as_mut() {
                        let _ = writeln!(f, "{text}");
                    }
                    let _ = tx.send(Event::Log {
                        id: id.clone(),
                        line: LogLine {
                            ts: chrono::Local::now(),
                            stream,
                            level: guess_level(&text),
                            text,
                        },
                    });
                }
                Err(_) => break,
            }
        }
    });
}

fn guess_level(s: &str) -> LogLevel {
    let u = s.to_ascii_uppercase();
    if u.contains("[ERROR]") || u.contains("ERROR:") || u.contains("FATAL") || u.contains("PANIC") {
        LogLevel::Error
    } else if u.contains("[WARNING]") || u.contains("WARNING:") || u.contains("[WARN]") {
        LogLevel::Warn
    } else {
        LogLevel::Raw
    }
}

async fn stop_async(
    id: &str,
    _table: &HashMap<String, Instance>,
    running: &mut HashMap<String, Managed>,
    tx: UnboundedSender<Event>,
) -> Result<()> {
    let Some(managed) = running.get(id) else {
        return Ok(());
    };
    if !managed.alive.load(Ordering::SeqCst) {
        running.remove(id);
        return Ok(());
    }

    // 必须使用实际启动时的配置快照。table 中保存的是最新编辑值，
    // 用户可能在运行期间修改端口、用户名或密码。
    let inst = managed.instance.clone();
    let cancel = managed.cancel.clone();
    let alive = managed.alive.clone();
    let d = driver_for(inst.kind);
    let mut graceful_error = None;
    let mut force_immediately = false;

    match d.stop_spec(&inst) {
        Ok(Some(spec)) => {
            let mut cmd = tokio::process::Command::new(&spec.program);
            cmd.args(&spec.args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if let Some(cwd) = &spec.cwd {
                cmd.current_dir(cwd);
            }
            for (k, v) in &spec.env {
                cmd.env(k, v);
            }
            #[cfg(windows)]
            {
                // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
                cmd.creation_flags(0x0800_0000 | 0x0000_0200);
            }

            match tokio::time::timeout(Duration::from_secs(10), cmd.output()).await {
                Ok(Ok(out)) => {
                    let stdout = decode_output(&out.stdout);
                    let stderr = decode_output(&out.stderr);
                    for line in stdout.lines().chain(stderr.lines()) {
                        let _ = tx.send(Event::Log {
                            id: id.to_string(),
                            line: LogLine::system(line.to_string()),
                        });
                    }
                    if !out.status.success() {
                        graceful_error = Some(anyhow::anyhow!(
                            "优雅停止命令返回 {:?}，进程可能仍在运行",
                            out.status.code()
                        ));
                    }
                }
                Ok(Err(e)) => graceful_error = Some(e.into()),
                Err(_) => graceful_error = Some(anyhow::anyhow!("优雅停止命令超时")),
            }
        }
        Ok(None) => {
            // 驱动没有独立停止客户端时，直接请求 supervisor 终止子进程。
            force_immediately = true;
        }
        Err(e) => graceful_error = Some(e),
    }

    if let Some(error) = &graceful_error {
        let _ = tx.send(Event::Log {
            id: id.to_string(),
            line: LogLine::system(format!("[WARN] 优雅停止失败：{error}")),
        });
    }

    // 等待 supervisor 观察到子进程真正退出（最多 10s），超时才 kill 兜底。
    if !force_immediately {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while alive.load(Ordering::SeqCst) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    if alive.load(Ordering::SeqCst) {
        cancel.cancel();
        let _ = tx.send(Event::Log {
            id: id.to_string(),
            line: LogLine::system("优雅停止未完成，执行强制终止"),
        });
        let kill_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while alive.load(Ordering::SeqCst) && tokio::time::Instant::now() < kill_deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    let still_alive = alive.load(Ordering::SeqCst);
    running.remove(id);
    // Stopped 由 supervisor 上报，不在此重复发状态。
    if still_alive {
        anyhow::bail!("强制终止后进程仍未退出，请检查任务管理器");
    }
    Ok(())
}

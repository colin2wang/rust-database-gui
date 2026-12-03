use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::model::{DbKind, Instance};

use super::{
    DbDriver, SpawnSpec, bin, decode_output, effective_data_dir, hide_console, logs_dir, port_open,
    run_version,
};

pub struct PostgresDriver;

/// 读取 PGDATA 环境变量（空值视为未设置）。
/// 设置后 PG 的数据目录由环境决定，实例配置中的 data_dir 不再生效。
pub(crate) fn pgdata_env() -> Option<PathBuf> {
    std::env::var_os("PGDATA")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

impl DbDriver for PostgresDriver {
    fn kind(&self) -> DbKind {
        DbKind::Postgres
    }

    fn default_port(&self) -> u16 {
        5432
    }

    /// PostgreSQL 默认数据目录：优先读取 PGDATA 环境变量，未设置时用 _console/data。
    fn default_data_dir(&self, root: &Path) -> PathBuf {
        if let Some(p) = pgdata_env() {
            return if p.is_absolute() { p } else { root.join(p) };
        }
        root.join("_console").join("data")
    }

    fn effective_data_dir(&self, inst: &Instance) -> PathBuf {
        // PGDATA 环境变量优先于实例配置；相对路径按实例根目录解析。
        if let Some(p) = pgdata_env() {
            return if p.is_absolute() {
                p
            } else {
                inst.root.join(p)
            };
        }
        if inst.data_dir.as_os_str().is_empty() {
            self.default_data_dir(&inst.root)
        } else {
            inst.data_dir.clone()
        }
    }

    fn detect(&self, root: &Path) -> Result<Option<String>> {
        let initdb = root.join("bin").join(if cfg!(windows) {
            "initdb.exe"
        } else {
            "initdb"
        });
        let postgres = root.join("bin").join(if cfg!(windows) {
            "postgres.exe"
        } else {
            "postgres"
        });
        if !initdb.is_file() || !postgres.is_file() {
            bail!("未找到 bin/initdb.exe 或 bin/postgres.exe");
        }
        Ok(Some(run_version(&postgres)?))
    }

    fn prepare(&self, inst: &Instance, emit: &dyn Fn(String)) -> Result<()> {
        fs::create_dir_all(logs_dir(inst))?;
        let data = effective_data_dir(inst);
        if pgdata_env().is_some() {
            emit(format!(
                "使用环境变量 PGDATA 指定的数据目录：{}",
                data.display()
            ));
        }
        if data.join("PG_VERSION").is_file() {
            emit("数据目录已存在，跳过 initdb".into());
            return Ok(());
        }
        if data.exists() && fs::read_dir(&data)?.next().is_some() {
            bail!("PGDATA 非空且缺少 PG_VERSION，拒绝覆盖：{}", data.display());
        }
        fs::create_dir_all(&data)
            .with_context(|| format!("创建 PGDATA 失败：{}", data.display()))?;

        emit("执行 initdb -E UTF8 -U postgres（本地 trust 认证，仅限本机开发）…".into());
        // 禁止 -W：交互式输入密码会永远卡住子进程。
        let mut cmd = std::process::Command::new(bin(inst, "initdb"));
        cmd.arg("-D")
            .arg(&data)
            .arg("-E")
            .arg("UTF8")
            .arg("-U")
            .arg(&inst.user)
            .arg("--auth-local=trust")
            .arg("--auth-host=trust")
            .current_dir(&inst.root)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        hide_console(&mut cmd);
        let out = cmd.output().context("执行 initdb 失败")?;
        let stdout = decode_output(&out.stdout);
        let stderr = decode_output(&out.stderr);
        for line in stdout.lines().chain(stderr.lines()) {
            emit(line.to_string());
        }
        if !out.status.success() {
            bail!(
                "initdb 失败（退出码 {:?}）。若提示 cannot be run as administrator，请以普通用户身份运行本控制台。详见上方输出",
                out.status.code()
            );
        }
        emit("initdb 完成".into());
        Ok(())
    }

    fn start_spec(&self, inst: &Instance) -> Result<SpawnSpec> {
        let data = effective_data_dir(inst);
        if !data.join("PG_VERSION").is_file() {
            bail!("数据目录未初始化，请先执行「初始化」");
        }
        if port_open(inst.port) {
            bail!("端口 {} 已被占用，请更换端口", inst.port);
        }
        // 前台运行；端口走命令行，不修改 postgresql.conf。
        Ok(SpawnSpec::new(bin(inst, "postgres"))
            .arg("-D")
            .arg(&data)
            .arg("-p")
            .arg(inst.port.to_string())
            .arg("-c")
            .arg("listen_addresses=localhost")
            .arg("-c")
            .arg("logging_collector=off"))
    }

    fn stop_spec(&self, inst: &Instance) -> Result<Option<SpawnSpec>> {
        let data = effective_data_dir(inst);
        // fast 会回滚活动事务并断开客户端，-w 等待完成。
        Ok(Some(
            SpawnSpec::new(bin(inst, "pg_ctl"))
                .arg("-D")
                .arg(&data)
                .arg("stop")
                .arg("-m")
                .arg("fast")
                .arg("-w"),
        ))
    }

    fn probe(&self, inst: &Instance) -> Result<bool> {
        Ok(port_open(inst.port))
    }
}

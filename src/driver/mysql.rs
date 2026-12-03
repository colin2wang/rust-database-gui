use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::model::{DbKind, Instance};

use super::{DbDriver, SpawnSpec};
use super::{
    bin, console_dir, decode_output, hide_console, logs_dir, path_for_config, port_open,
    run_version,
};

pub struct MySqlDriver;

impl DbDriver for MySqlDriver {
    fn kind(&self) -> DbKind {
        DbKind::MySql
    }

    fn default_port(&self) -> u16 {
        3306
    }

    /// MySQL 自带默认数据目录（basedir/data）；空值交给 mysqld 默认行为。
    fn default_data_dir(&self, root: &Path) -> PathBuf {
        root.join("data")
    }

    fn effective_data_dir(&self, inst: &Instance) -> PathBuf {
        if inst.data_dir.as_os_str().is_empty() {
            self.default_data_dir(&inst.root)
        } else {
            inst.data_dir.clone()
        }
    }

    fn detect(&self, root: &Path) -> Result<Option<String>> {
        let exe = root.join("bin").join(if cfg!(windows) {
            "mysqld.exe"
        } else {
            "mysqld"
        });
        if !exe.is_file() {
            let name = exe
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "mysqld".to_string());
            bail!("未找到 bin/{name}");
        }
        Ok(Some(run_version(&exe)?))
    }

    fn prepare(&self, inst: &Instance, emit: &dyn Fn(String)) -> Result<()> {
        let cdir = console_dir(inst);
        fs::create_dir_all(&cdir)?;
        fs::create_dir_all(logs_dir(inst))?;

        // 生效数据目录：data_dir 留空 = MySQL 自带默认（basedir/data）。
        let data_dir = super::effective_data_dir(inst);

        // 1) 生成 my.ini，必须先于 initialize。
        //    datadir 留空时不写该行，mysqld 使用自己默认的数据目录。
        let ini = cdir.join("my.ini");
        let data_line = if inst.data_dir.as_os_str().is_empty() {
            "# datadir 未指定，使用 MySQL 默认数据目录\n".to_string()
        } else {
            format!("datadir={}\n", path_for_config(&data_dir))
        };
        let content = format!(
            "[mysqld]\n\
             basedir={root}\n\
             {data_line}\
             port={port}\n\
             character-set-server=utf8mb4\n\
             collation-server=utf8mb4_0900_ai_ci\n\
             default-storage-engine=INNODB\n\
             log-error={err}\n\
             [client]\n\
             port={port}\n\
             default-character-set=utf8mb4\n",
            root = path_for_config(&inst.root),
            data_line = data_line,
            port = inst.port,
            err = path_for_config(&logs_dir(inst).join("mysql-error.log")),
        );
        fs::write(&ini, content).context("写 my.ini 失败")?;
        emit(format!("已生成配置 {}", ini.display()));

        // 2) 判定是否需要初始化。
        let initialized = data_dir.join("mysql").is_dir() || data_dir.join("ibdata1").is_file();
        if initialized {
            emit("数据目录已存在，跳过初始化".into());
            return Ok(());
        }
        if data_dir.exists() && fs::read_dir(&data_dir)?.next().is_some() {
            bail!(
                "数据目录非空但不是有效的 MySQL 数据目录，请手工检查：{}",
                data_dir.display()
            );
        }
        fs::create_dir_all(&data_dir)
            .with_context(|| format!("创建数据目录失败：{}", data_dir.display()))?;

        emit("执行 mysqld --initialize-insecure --console（root 空密码，仅限本机开发）…".into());
        // --defaults-file 必须是第一个参数。
        let mut cmd = std::process::Command::new(bin(inst, "mysqld"));
        cmd.arg(format!("--defaults-file={}", ini.display()))
            .arg("--initialize-insecure")
            .arg("--console")
            .current_dir(&inst.root)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        hide_console(&mut cmd);
        let out = cmd.output().context("执行 mysqld 初始化失败")?;
        let stdout = decode_output(&out.stdout);
        let stderr = decode_output(&out.stderr);
        for line in stdout.lines().chain(stderr.lines()) {
            emit(line.to_string());
        }
        if !out.status.success() {
            bail!(
                "MySQL 初始化失败，退出码 {:?}；详见上方输出",
                out.status.code()
            );
        }
        emit("初始化完成".into());
        Ok(())
    }

    fn start_spec(&self, inst: &Instance) -> Result<SpawnSpec> {
        let ini = console_dir(inst).join("my.ini");
        if !ini.is_file() {
            bail!("配置未生成，请先执行「初始化」");
        }
        if port_open(inst.port) {
            bail!("端口 {} 已被占用，请更换端口或停止占用进程", inst.port);
        }
        Ok(SpawnSpec::new(bin(inst, "mysqld"))
            .arg(format!("--defaults-file={}", ini.display()))
            .arg("--console"))
    }

    fn stop_spec(&self, inst: &Instance) -> Result<Option<SpawnSpec>> {
        let mut spec = SpawnSpec::new(bin(inst, "mysqladmin"))
            .arg("-u")
            .arg(&inst.user)
            .arg("-h")
            .arg("127.0.0.1")
            .arg("-P")
            .arg(inst.port.to_string());
        if let Some(pw) = inst.password.as_deref().filter(|p| !p.is_empty()) {
            // 空密码时绝不能传 -p，否则会交互等待。
            spec = spec.arg(format!("--password={pw}"));
        }
        Ok(Some(spec.arg("shutdown")))
    }

    fn probe(&self, inst: &Instance) -> Result<bool> {
        Ok(port_open(inst.port))
    }
}

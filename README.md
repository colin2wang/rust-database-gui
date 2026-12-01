# Multi-Database Graphical Startup Console

![Rust](https://img.shields.io/badge/Rust-1.85+-DEA584?logo=rust&logoColor=black) ![egui/eframe](https://img.shields.io/badge/egui%2Feframe-0.31-E43717?logo=rust&logoColor=white) ![Tokio](https://img.shields.io/badge/Tokio-1-79589A?logo=tokio&logoColor=white) ![MySQL](https://img.shields.io/badge/MySQL-4479A1?logo=mysql&logoColor=white) ![PostgreSQL](https://img.shields.io/badge/PostgreSQL-4169E1?logo=postgresql&logoColor=white)

A local database process console for managing database instances unpacked from official ZIP (no-installer) distributions. **It only handles process start/stop and log viewing — no SQL editor, and no Windows services are registered.**

> **Security notice: this project is for local development only.** MySQL is initialized with `--initialize-insecure` (root with empty password), PostgreSQL uses `trust` authentication, and passwords are stored in plaintext in the config files. Do not use it in production or on a public network; the databases listen only on `127.0.0.1` / `localhost`.

## Download the Official ZIPs

- MySQL: https://dev.mysql.com/downloads/mysql/ → choose `Windows (x86, 64-bit), ZIP Archive`
- PostgreSQL: https://www.postgresql.org/download/windows/ → under "Advanced users can also download a zip archive of the binaries, without the Installer", or EDB's binaries zip: https://www.enterprisedb.com/download-postgresql-binaries

Extract the ZIP into a directory where you have write permission, e.g. `D:\db test\mysql-8.4.11-winx64`, `D:\db test\pgsql`. The extracted directory level should directly contain `bin/`, `lib/`, `share/`. Paths with spaces or non-ASCII characters are both fine.

## Build and Run

```powershell
cargo check
cargo run
```

Release build (no console window pops up):

```powershell
cargo build --release
.\target\release\rust-database-gui.exe
```

## First Use

1. Click **Add Instance** at the top and enter a name; paste the extracted directory into **Root Directory**, or click **Browse** to select it.
2. Click **Detect**: the program checks for `bin/mysqld.exe` or `bin/initdb.exe` + `bin/postgres.exe`, reads the version and fills in the default port (MySQL 3306 / PostgreSQL 5432). If the port is already taken by another instance, it is automatically incremented by 1 when adding.
3. Click **Add Instance**. Configuration is saved in a `configs` folder next to the executable:
   - One file per instance: `configs\instances\<instance ID>.yml`
   - The program's own configuration: `configs\base.yml`
   - Release builds are at `target\release\configs`, dev mode at `target\debug\configs`.
   Legacy `configs\instances.yml` and the even older `%APPDATA%\dbconsole\db-console\config\instances.toml` are migrated automatically to the new layout on first run.
4. Select the instance and click **Initialize**:
   - MySQL generates `<root>\_console\my.ini` and runs `mysqld --initialize-insecure --console`.
   - PostgreSQL runs `initdb -E UTF8 -U postgres --auth-local=trust --auth-host=trust`.
   - The data directory defaults to `<root>\_console\data`; if the `PGDATA` environment variable is set, PostgreSQL uses it instead (relative paths are resolved against the instance root). The original extracted directory stays read-only; logs go to `<root>\_console\logs`.
5. Click **Start**. The log panel shows the database's raw console output in real time, with level filtering, keyword search, auto-scroll, clear and export.
6. Click **Stop** to use the official graceful shutdown command (MySQL `mysqladmin shutdown` / PostgreSQL `pg_ctl stop -m fast -w`); the process is force-killed only after a timeout.

After changing the port, username, password or auto-start, click **Save Configuration**. When the window is closed, the program first tries to gracefully stop all running instances.

## Verification Steps (Run These Locally Yourself)

1. `cargo check` and `cargo test` pass; after setting the environment variable `DB_CONSOLE_TEST_ROOT` to a real extracted root directory, the `auto_detect` integration test should detect the type and version.
2. Add two instances with root directories under paths containing spaces (e.g. `D:\db test\...`), with ports set to 3306 / 5433.
3. For each instance run in order: Initialize → Start → view live logs → Stop → Start again; confirm there is no crash-recovery message on the next start after a stop.
4. Connection check:

```powershell
D:\db test\mysql-8.4.11-winx64\bin\mysql.exe -u root -h 127.0.0.1 -P 3306 -e "select version()"
D:\db test\pgsql\bin\psql.exe -U postgres -h 127.0.0.1 -p 5433 -c "select version()"
```

5. Close the console window and confirm there are no leftover `mysqld.exe` / `postgres.exe` processes in Task Manager.
6. Log stress test: after starting an instance, watch the log panel and confirm the UI stays smooth with the 5000-line ring buffer and virtual scrolling, and that the two instances' logs do not interleave.

## Troubleshooting

- **Detection fails**: make sure you selected the extracted directory that directly contains `bin/`, not `bin/` itself.
- **Port already in use**: change the port on the right side to another value, save the configuration, then start.
- **PostgreSQL `initdb` reports `cannot be run as administrator`**: run this console as a normal user, not with administrator privileges.
- **MySQL 8.4 does not support `utf8mb4_0900_ai_ci`**: for very old versions, manually edit the collation in `<root>\_console\my.ini` and restart the instance.
- **Garbled log text**: the program already decodes subprocess output automatically as UTF-8/GBK (code page 936). If a few characters still look wrong, the database most likely used a different encoding when writing file logs.

## Extension Points

To add a new database, just add a `DbKind` enum variant in `src/model.rs`, implement the `DbDriver` trait under `src/driver/`, and register one line in `registry()`; the UI and engine need no changes.

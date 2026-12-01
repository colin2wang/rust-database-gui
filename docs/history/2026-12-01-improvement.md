# 界面与结构优化 · 最终版总结

> 本文档合并自三份过程文档（improvement-glm / improvement-hy / improvement-hy-v2），
> 记录 2026-12-01 优化的最终落地状态。三份原文档已删除，历史过程见 git 提交记录。

## 1. 优化脉络（三轮演进）

| 轮次 | 来源 | 内容 | 结果 |
|---|---|---|---|
| 第一轮 | glm + hy | 结构拆分 + 深色主题 + SVG 图标 + 缺陷修复 | `app.rs` 737→232 行，建立 state/ui/theme 分层 |
| 第二轮 | hy-v2（布局补丁） | App Shell 骨架、高度分区、浅色主题、文案国际化 | 布局 bug 修复，改浅色界面 |
| 第三轮 | hy-v2（减法补丁） | 删除过度装饰、动作槽 bug 修复、驱动数据目录下沉 | 当前最终状态 |

## 2. 最终架构

```text
src/
├── main.rs          # 入口：加载配置、NativeOptions、窗口图标、启动
├── app.rs           # DbConsoleApp：状态容器 + 事件泵 + 布局编排（~230 行）
├── state.rs         # InstanceView 聚合 + Draft + 识别逻辑（含单测）
├── model.rs         # 纯数据类型（DetectTarget / port_is_custom / RemoveInstance）
├── config.rs        # 持久化（instances/*.yml，原子写 + 旧版迁移链）
├── engine.rs        # tokio 引擎（supervisor / pipe_to_logs / 事件预算 200 条/帧）
├── logbuf.rs        # 日志环形缓冲（5000 行，Debug derive）
├── theme.rs         # 浅色色板 + apply_theme（只改 3 个背景字段）+ 字体加载
├── icons.rs         # 窗口图标 + 顶栏 logo（构建期 resvg 渲染）
├── build.rs         # assets/icon.svg → icon_128.png / icon.ico（PE 资源嵌入）
├── driver/
│   ├── mod.rs       # DbDriver trait + registry + 数据目录包装函数
│   ├── mysql.rs     # my.ini 生成 / initialize / mysqld 启停
│   └── postgres.rs  # initdb / pg_ctl 启停
├── i18n/
│   ├── mod.rs       # Lang(Zh/En/Ja) + Strings + 格式化函数
│   ├── zh.rs / en.rs / ja.rs
└── ui/
    ├── mod.rs       # App Shell：48px 顶栏 / 240px 侧栏 / 中央区
    ├── top.rs       # App Bar + 添加实例 Modal（三步向导）
    ├── sidebar.rs   # 无边框导航列表（两行制条目）
    ├── detail.rs    # 左只读概览 / 右编辑 / 底部操作条
    ├── logs.rs      # 终端风日志卡（单 Label 行，四列对齐）
    ├── toast.rs     # 右上角浮层（进度条 + 自动消失）
    └── widgets.rs   # section / action_row / nav_item / 四级按钮
```

## 3. 已修复的缺陷（均已核实并验证）

| # | 缺陷 | 修复 |
|---|---|---|
| B1 | 删除实例残留 `detected` 脏数据 | 状态聚合后 `views.remove()` 一次清除 |
| B2 | 重新识别覆盖用户自定义端口 | `port_is_custom` 标记，未自定义且类型变化才跟随默认端口 |
| B3 | 每次按键全量落盘 YAML | 脏标记 + 500ms debounce，退出时强制 flush |
| B4 | engine `table` 删除后残留 | `Command::RemoveInstance`：先优雅停止再移除 |
| B5 | 动作槽垂直居中把内容挤到卡片下半部 | `action_row`（horizontal 包裹）锁死行高 |
| B6 | 日志工具条被裁掉不可见 | 同 B5，改 `action_row` |
| B7 | 深色界面 + 纯白输入框（两套皮肤） | 删除全套 WidgetVisuals 覆盖，皮肤交回 egui 原生 |
| B8 | 侧栏条目溢出、chip 掉行 | 两行制 nav_item，去掉胶囊 |
| B9 | 日志时间戳与正文列对齐漂移 | 单个 Label 渲染整行（行号/时间/级别/正文） |
| B10 | 每帧执行阻塞式端口探测导致拖动卡顿 | `probe_port` 2 秒缓存 |

## 4. 关键设计决策

- **数据目录**：逻辑在 `DbDriver::default_data_dir / effective_data_dir`（各驱动实现）。
  MySQL 默认 = mysqld 自带 `basedir\data`（`my.ini` 不写 `datadir`）；PG 默认 = 优先 `PGDATA` 环境变量，否则 `_console\data`；用户指定 `data_dir` 时优先。**修改数据目录后需重新「初始化」以重写 `my.ini`**。
- **主题**：固定浅色（`Visuals::light()` + 3 个背景字段），控件皮肤交回 egui 原生。深色/切换按钮已按文档建议删除；若未来要恢复双主题，需把 `theme.rs` 改为运行时 Palette 结构体整体替换，不能只改 `Visuals`。
- **字体**：中文（msyh/simhei）做 Proportional 兜底、Monospace 垫底；另补载 `seguiemj.ttf` / `seguisym.ttf`（Segoe UI Emoji/Symbol）修复 📁👁🌓 等 Emoji 显示为方块的问题（egui 不做系统字体回退，单色绘制）。
- **i18n**：`i18n/` 包，一种语言一个文件（zh/en/ja），`t()` 取当前文案，带参数消息用 `i18n::` 下格式化函数。窗口原生标题栏固定英文（`Multi-DB Startup Console`），应用内顶栏标题随语言切换。
- **图标**：`../../assets/icon.svg` 为唯一设计源 → `build.rs` resvg 渲染 PNG（egui 窗口图标）+ 多尺寸 BMP 编码 ICO（`winresource` 嵌入 PE 资源，任务栏/文件浏览器显示）。注意任务栏图标必须用 BMP 条目，PNG 条目会解码失败。

## 5. 明确不做（边界）

- 不做 SQL 客户端 / 查询编辑器；不新增第三种数据库驱动
- 不加主题切换按钮（深浅两套常量混用是前几轮翻车根源）
- 不加阴影、渐变、卡片描边等装饰；浅色界面靠留白 + 细线分区
- 不改 mysqld `--initialize-insecure` 与 PG `trust` 的安全模型（仅本机开发）
- `serde_yaml 0.9` 维持现状（归档 crate，能用不折腾）

## 6. 后续可选（V5 打磨，未做）

- 界面缩放设置（100% / 125% / 150%）
- 空状态插画（icon-mono 单色 symbol）
- 侧栏搜索的实例类型下拉过滤
- `LogBuffer::visible()` 缓存（5000 行 + 高频输出时的帧率兜底）

## 7. 验收基线

- `cargo build --release` 零警告；`.\build.ps1` 产出 `dist\database-gui.exe`
- 功能回归：添加实例（对话框选择目录）→ 识别 → 初始化 → 启动/停止/重启 → 日志过滤/导出/复制 → 删除
- 回归细节见各轮原文档，重点：自定义端口不被识别覆盖、删除后无残留、退出无卡顿、任务栏/文件浏览器图标正常

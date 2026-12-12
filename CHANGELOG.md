# Changelog

本项目所有显著变更均记录于此，格式遵循 [Keep a Changelog](https://keepachangelog.com/)，
版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [0.5.2] - 2026-12-12

### Added
- 识别 Python、Go、Vue、React 项目及多模块、组件库和微服务，生成模块运行任务并提示重复端口。
- 右侧 AI 面板接入本机 CLI 和 ACP 文本对话，支持多模型团队串行或并行调度。
- 增加常用语言代码片段和按需语法高亮。

### Changed
- 优化日历看板与团队面板的布局和交互。
- 加强 AI 会话、项目切换和代理任务取消时的隔离。

## [0.5.1] - 2026-12-10

### Fixed
- 项目切换后取消旧项目热编译回调，并按工作区隔离运行配置，避免误停或误重启其他项目的服务。
- 多个项目同时调试时，若配置的 JDWP 端口已占用，自动选择空闲端口并显示实际端口，不修改保存的运行配置。
- 应用内增量更新兼容 DownloadCenter 现行清单协议，优先访问公司节点，连接失败或服务端异常时回退云端，并验证 HTTPS 证书。
- 更新前复核版本和灰度资格，仅替换程序文件；重启前保存所有已打开的未保存文件，保存失败则中止更新。
- 加强更新暂存校验和替换失败后的恢复，避免清理尚未成功恢复的备份。

## [0.5.0] - 2026-12-06

### Added
- **编辑器视觉分层增强（零首屏占用，仅扫可见视口）**：
  - **注释标注胶囊**：在注释中自动识别并高亮 `TODO` / `FIXME` / `BUG` / `HACK` / `WARN` / `NOTE` / `PERF` 语义胶囊，待办与风险一眼可辨。
  - **颜色字面量预览**：在 `#rgb`/`#rrggbb`/`#rrggbbaa`/`rgb()`/`rgba()` 前渲染 10×10 迷你色块，自动避让 `.properties`/YAML/Python 行首 `#` 注释，避免误判。
  - **柔和缩进参考线**：按等宽字符列绘制 1px 淡竖线，不干扰注释灰底与 VCS 行变更叠层；超长压缩行自动跳过保持 60fps。
  - **代码自动软折行开关**：支持在状态栏与编辑器「更多操作」菜单中一键切换（持久化保存），阅读长连接串、长 SQL 与日志无需频繁横向拖拽。
- **Diff 视图与控制台体验精修**：
  - `DiffView.vue` 升级为双栏行号（旧行号/新行号）、整行语义铺底、`+N / -M` 变更统计顶栏、一键复制，并对 Diff 中的注释行做淡灰弱化；VCS 差异弹窗统一复用。
  - 控制台输出错误/警告行增加淡语义背景色，与常规日志拉开层次；「问题」页签扩展支持 TypeScript（`vue-tsc`）、Rust（`cargo`）、Python 报错位置点击跳转，并在状态栏新增问题数快捷徽标。
- **深度 AI 融合**：
  - **编辑器浮动选区 AI 动作条**：选中代码后直接浮现「解读 / 重构 / 注释 / 问 AI」极简工具条（Markdown 选区提供「润色 / 问 AI」），右键菜单同步新增「AI 重构优化 / AI 生成注释 / AI 生成单元测试」，统一导向右侧 AI 面板并自动聚焦输入框。
  - **AI 对话代码块一键「替换选区」**：在 AI 回答代码块顶栏新增「替换选区」动作（支持 `Ctrl+Z` 一键撤销）。
  - **AI 输入框新增 3 个内置斜杠工作流**：`/review`（拉取当前未提交变更深度代码审查）、`/errors`（汇总控制台报错定位修复）、`/explain`（解读当前文件或选区）。
  - **VCS 提交前 AI 升级**：`AI 写说明` 升级为并发抓取真实代码 Diff 片段（自动跳过锁文件）生成精准提交说明；新增「AI 审查」按钮与 Diff 弹窗「AI 审查改动」入口；控制台每条问题支持单条「AI 诊断」与「AI 汇总修复」。
  - **行内代码预测体验微调**：提示标签更清晰（`Tab 采纳 · Ctrl+→ 逐词`），并在刚敲出空注释前缀时自动避让，减少误触发并节省 Token。

### Performance & Fixed
- **Rust 索引与全文搜索加速**：`parallel_text_search` 与笔记 `scan_content` 加入整文件零分配字节预筛与零分配 ASCII 大小写不敏感匹配，消除每行 `to_lowercase()` 的海量堆分配；`refresh_against_disk` 对大批量脏文件自动启用多核并行符号提取。
- **前端构建与版本同步**：清理 `stores/ui` 静态与动态混用导入，消除 Vite 构建告警；修复 `package.json` 的 `build:cli` 脚本在 `src-tauri` 下命中 MSVC 工具链；同步状态栏版本号（`src/build.ts`）至 `0.5.0`。

## [0.4.1] - 2026-12-04

### Added
- **注释灰底**：编辑器内注释与正常代码用淡灰背景区分——整行注释（含多行块注释 / `.properties`、`.ini`、`.yml` 的 `#` 注释）铺满整行，行尾注释只给注释段上底；深色 / 浅色 / 高对比各自适配透明度，叠加在当前行高亮之上，不遮挡选区。
- 全文搜索面板、引用查找面板的结果行：整行注释同样灰底 + 弱化斜体，一眼区分「真代码」与「注释」。

### Fixed
- 修复 `.properties` / `.ini` 等 StreamLanguage 类语言的注释没有走注释配色的问题（高亮样式只覆盖了 line/block/doc 注释子标签，漏了通用 `comment` 标签）。
- 引用查找的「跳过注释」判定改为按文件类型识别：不再把 Markdown 标题、C 预处理指令 `#include`、指针解引用 `*p` 误当注释。

## [0.4.0] - 2026-12-01

### Added
- **新增 `easyide-cli` 原生命令行工具与内置 MCP Stdio 服务端（外部 Agent 自动化接入）**：
  - 独立控制台二进制 `easyide-cli`（`src-tauri/src/bin/easyide-cli.rs` + `src-tauri/src/cli/`），零新增外部依赖，支持 `--json` 统一结构化信封与规范退出码（`0` 成功 / `1` 运行错误 / `2` 参数错误 / `3` 安全拦截 / `4` 无运行实例）。
  - **离线工作区能力**：`info` / `tree` / `index rebuild` / `search (files|symbols|outline|text)` / `file (read|write|patch|diff)` / `vcs (status|diff|log|blame)` / `maven (modules|deps)` / `notes` / `docs scan` / `skills` / `recipes` / `run-configs` / `exec` / `doctor` / `schema` / `path (status|install|uninstall)`，完整复用桌面端缓存与安全护栏（`safe_join`、`.easyide/recipes/` 写保护、`is_dangerous` 危险命令硬拦截）。
  - **本地 IDE 自动化桥接（`src-tauri/src/automation/mod.rs` + 懒加载 `src/lib/cliBridge.ts`）**：桌面实例仅在 `127.0.0.1` 随机端口监听并采用 256 位随机令牌恒时鉴权，登记至 `<配置目录>/instances/<pid>.json`（退出自动清理、客户端自动清扫过期 PID）；支持 `easyide-cli ide instances|status|context|open|reload|save|notify|refresh|focus|view|open-vault|console|problems|run|hot-reload|ai`。
  - **内置标准 MCP Stdio 服务端（`easyide-cli mcp serve`）**：直接向 Claude Code / Codex / Cursor / Antigravity 暴露 19 个结构化工具，并提供 `easyide-cli mcp config` 与「设置 → CLI 自动化」面板一键复制配置与注册用户 PATH。

### Changed & Fixed（稳定性与流畅性深度优化）
- **Rust 后端锁争用消除与原子写加固**：
  - `watcher.rs` 将磁盘读、Markdown 解析与代码符号提取全部移出全局 `AppState::vault` 互斥锁，加入 180ms/600ms 有界防抖、临时/交换文件过滤与 4s 合并异步缓存落盘，彻底消除每次保存或批量改文件时的全局锁阻塞。
  - `fsops.rs` 与 `agent.rs` 会话读写全量切入 `spawn_blocking` 异步后台线程（回收站删除、大文件读写与目录列举不再卡主线程），并统一接入锁中毒平滑恢复 `AppState::lock_vault()`。
  - 修复 `config::atomic_write` 同进程多线程临时文件名碰撞与 Windows 偶发重命名失败静默丢写隐患（唯一 PID+原子序号临时名 + 失败直写兜底），`write_text_file`、`docs_hub`、`temp-origins.json` 全量升级原子落盘。
  - `agent.rs` 命令输出管道升级为 24ms / 32 行批量打包推送（`console-output-batch`），大幅降低 Maven/编译高并发日志下的 IPC 桥接开销。
- **前端运行流畅性与并发保存稳定性提升**：
  - 修复 `editor.ts` 单一全局自动保存计时器在多文件编辑时互相取消以及并发写盘乱序覆盖竞态，改为按文件维度的防抖计时器 + 串行写盘队列 + 引用计数 `saving`。
  - 新增外部文件变更无闪烁原位热同步（`appHelpers.ts` + `SourceEditor.vue` 最小前后缀差异替换）：外部 Agent 或 CLI 改写磁盘文件后，干净态已打开标签自动无闪烁更新并保留光标与滚动位置，脏标签温和提示防覆盖。
  - 优化 `ConsolePanel.vue`（入队预分类日志级别，消除每帧数千次正则重跑 + 拖拽 rAF 节流与卸载清理）、`Workspace.vue`（侧栏拖拽 rAF 节流且松手再落盘 localStorage）、`agent.ts`（AI 流式文本/思考帧合并 + 过期早到缓冲清理）、`vault.ts`（祖先目录去重批量刷新）与 `SourceEditor.vue`（Alt/Ctrl 悬停 rAF 节流）。
  - `RunBar` 改为带 34px 零位移占位的异步懒加载组件，**首屏主包 JS 降至 234.5 KB（−15.3 KB）、首屏 CSS 降至 65.9 KB（−7.5 KB）**。

## [0.3.1] - 2026-11-30

### Added
- **接入发布平台灰度增量更新引擎（DownloadCenter v0.2）**：
  - Rust 侧新增零新增依赖的自更新模块（`src-tauri/src/updater.rs`）：本地持久化匿名随机 UUID 计算确定性灰度分组 `cohort`（0–99，不上传硬件/账号信息），支持 `/v1/check` 灰度放量判定。
  - 实现与服务端逐字节一致的 FastCDC 内容定义分块复用（自动扫描当前运行中的 `EasyIDE.exe` 复用相同数据块，仅下载差异分块），逐块及全文件强校验 SHA-256。
  - 支持 Windows 无窗原子替换重启与 `.update-journal.json` 异常自动回滚（启动自动自愈）。
  - 前端全部走懒加载（首屏 JS/CSS 零增量）：启动 4.5 秒后静默检查一次；「设置 → 关于」新增灰度分组显示、`stable / beta` 通道切换、增量下载/复用统计进度条与一键重启更新。

## [0.3.0] - 2026-11-29

### Added
- **仿 IDEA 核心效率套件**：
  - `Ctrl+E` 最近文件与工具窗口双栏切换弹窗（支持 MRU 持久化、仅看已打开过滤与即时筛选）。
  - `Ctrl+F12` 悬浮文件结构速跳弹窗（实时缓冲解析 + 驼峰首字母模糊匹配 + 类型/方法/字段筛选），右栏大纲同步支持筛选与当前光标符号高亮。
  - `Alt+F7` 全项目真·查找引用（Find Usages）：整词并行全文检索与符号定义交叉比对，按文件折叠分组并标注「定义 / 导入 / 引用」。
  - `F11` / `Shift+F11` 工作区书签系统：行号槽星标标记、行微高亮、可编辑备注与状态栏快捷入口。
  - `Ctrl+Shift+T` 恢复刚关闭的标签页、`Ctrl+Shift+Backspace` 跳回上次编辑位置、`Ctrl+Alt+←/→` 跳转导航后退/前进历史与顶栏后退前进按钮。
  - 代码编辑器 Obsidian 风格右键上下文菜单（替代原生浏览器菜单），集成跳定义、查引用、书签、本行提交追溯、复制引用（`Ctrl+Alt+Shift+C`）、语义递进扩选/缩选（`Alt+Shift+→/←`）、AI 解读与整理缩进；状态栏支持 `行:列` 跳转与 `LF/CRLF` 一键切换。
- **仿 IDEA 级 `Alt+点击` / `Ctrl+点击` 智能跳转**：
  - 后端符号索引新增提取 Java 类字段/注入对象/常量、构造器、`@interface` 注解，扩展支持 `.vue`（`<script>` 保留原行号）、`.kt`、`.rs`、`.go`（缓存自动升版重建）。
  - 前端跳转引擎支持 import 路径直跳、接收者类型推断（`obj.method()` / `this` / `super`）、实时未保存局部声明与声明行二次点击跳类型定义、import 全限定名消歧与文件名兜底。
- **小锤子快速热构建与行级提交追溯**：
  - 运行栏新增小锤子按钮（`Ctrl+F9`）快速构建前后端并同步热资源至展开目录免重启生效；
  - 编辑器补齐代码行号、新增/修改/删除行背景色与左侧色带标记，以及 Git/SVN 行级提交追溯（Blame 槽与「本行提交」查看）。
- **AI Harness、技能生态与多 Agent 团队**：
  - 支持自动探测本机 Claude / Codex / 项目 Skills（`/` 呼出）、`@` / 右键 / 拖拽附加文件与笔记、多模态贴图识图、`/compact` 长轮次压缩、模型快捷切换、CC Switch 本地配置导入与多 Agent 团队协作。
- **多开独立应用、完整 Git/SVN 交互反馈与防误触确认**：
  - 支持分身多开独立窗口打开不同项目目录（单托盘互斥 + 进程隔离原子写）；
  - Git/SVN 面板新增最小变更层级展开与推送能力，全系统接入结构化操作反馈 Toast、明细弹窗与状态栏任务指示；
  - 运行栏、控制台、终端、AI 生成与团队任务全部停止类操作统一接入高危二次确认弹窗。

### Changed & Fixed
- **双 Shift 搜索跨 Tab 保留关键词**：修复切换 `文件 / 类 / 符号 / 全文` 页签清空关键字的问题，新增 `Tab` 循环切页签、方向键自动滚动与全文路径目录提示。
- **安全边界与跨语言编码加固**：`safe_join` 规范化路径并阻断符号链接越界，保护 `.easyide/recipes/` 与 `actions.json`；强化危险命令检测；修复非 ASCII/中文字节切片越界与 Windows 控制台 UTF-8/GBK 混合解码。
- **并发与首屏性能**：项目打开移出全局互斥锁、大项目笔记列表卡顿优化、代码配色主题与热部署执行器按需懒加载，保持首屏 JS ≤ 250 KB（实测 249.8 KB）与 CSS ≤ 76 KB（实测 73.4 KB）。
- **交互细节修复**：修复 `defaultPrevented` 导致的编辑器/全局快捷键双触发、松开 `Alt`/`Ctrl` 悬停下划线残留、文件重命名/删除状态同步与全量弹窗去原生 `prompt`/`confirm`。

## [0.2.7] - 2026-10-22

### Fixed：md 编辑保存回写

- **临时文件打开后编辑无法保存到原文件（核心修复）**：从资源管理器双击 md 选择「临时文件打开」时，此前编辑写入的只是应用配置目录里的临时副本，关闭即丢、原文件永不更新，表现为「编辑完了无法保存」。现在保存（含自动保存、Ctrl+S、关标签前保存）会**自动回写原始文件**：
  - Rust 新增 `save_temp_back` 命令：按 `temp-origins.json` 来源映射写回原文件，返回是否回写；映射存在但原文件丢失时明确报错，绝不静默丢稿
  - `open_as_temp` 返回 `origin_abs` 并持久化来源映射（换名重开同名文件自动覆盖映射）
  - 会话恢复后仍保留回写能力（origins 随会话持久化）
  - 画布（.canvas）临时打开同样机会式回写
  - 选择弹窗文案改为「拷贝到临时目录编辑，保存时自动回写原文件」
- **保存失败可见**：`save()` 此前失败完全静默（无 catch），现在弹 toast 并保留脏标记
- Rust 单测 97 → **99**（新增来源映射读写/损坏容错 2 项）

## [0.2.6] - 2026-10-15

### 复核升级轮：功能 / 界面 / 动画 / 操作感

#### Added
- **包体门禁 `npm run verify`**：`scripts/check-bundle.mjs` 解析 dist/index.html 实际首屏引用，对照 `docs/performance-budget.json` 判定超标即失败；`check_i18n.py` 修复失效的绝对路径并接入。
- **基础交互原语 6 件**（`components/common/`）：BaseButton（变体 + 按压反馈）、BaseModal（焦点陷阱 + Esc 全局监听 + 关闭归还焦点 + `role="dialog"`）、BaseTabs（`role="tablist"` + 左右方向键 + 徽标）、BaseSegmented（radiogroup + 方向键）、BaseSwitch、BaseTooltip（延迟 + 定向）。InputDialog / NewNoteDialog 已迁移 BaseModal。
- **标签页拖拽排序**：编辑器展开态网格卡片支持 HTML5 拖拽重排，左/右半边落点指示（inset box-shadow，不动尺寸），拖拽期间全局禁过渡。
- **控制台输出虚拟滚动**：自研 `lib/useVirtualList.ts`（行高 ResizeObserver 实测，兼容字体缩放），命令头与输出行打平统一虚拟化；新增「回到底部」悬浮钮，离底暂停自动跟随、贴底恢复。
- **搜索模糊匹配**：Rust 侧 `fuzzy_score` 子序列打分（驼峰缩写 `gt`→`getTitle`、连续/词首优先），作为 rank=1000 段排在精确命中之后；全文结果高亮命中词；新增检索 loading（三点脉冲）与失败提示。
- **小计面板入口**：ActivityBar 补「小计」入口（此前 `leftTab==='jots'` 渲染分支存在但不可达）。
- **全局错误兜底 `lib/errorGuard.ts`**：Vue errorHandler + unhandledrejection + window.onerror 统一 toast（10s 窗口限 3 条、同类去重），消灭「点了没反应」式静默失败。
- **懒加载挂起占位**：16 个 defineAsyncComponent 挂 loadingComponent（h() 渲染的三点脉冲）。
- **令牌补齐**：`--space-1..5`、`--z-base..toast`、`--dur-loop` / `--anim-loop` / `--anim-ease-in-out`、`--text-warning`、`--window-close`；全局 `:focus-visible` 焦点环；`select` 元素统一基座样式。

#### Fixed
- **控制台拖拽不跟手**：`startDrag` 漏挂 `body.is-resizing` 且 `.cs-panel` 带 `transition: height`，拖动全程在追赶 180ms 过渡。已挂标记并移除 height 过渡（红线2）。
- **Ctrl+D 双触发**：CodeMirror defaultKeymap 的 `Mod-d`（选中下个相同文本）与全局「日记」同时触发。日记改绑 **Ctrl+Shift+D**，并新增 `CM_RESERVED_SEQS` 机制。
- **全局快捷键不判事件源**：输入框 / textarea / contenteditable 内不再劫持（修「AI 输入框按 Ctrl+P 弹文件面板」）；双击 Shift 手势同样跳过输入框。
- **动效强度「精简」档形同虚设**：仅点名 8 个 Vue 过渡类，管不住 47 处 scoped 过渡与 6 个 infinite 动画。改为 `*` 通配压时长 + 禁循环 + 只留 opacity/颜色过渡。
- **旋转 spinner 违例**：删除 AgentPanel 死代码 `ag-spin`；全部执行中指示统一三点脉冲。
- **16 处硬编码时长 + 2 处裸 ease-in-out** 全部收敛到 `--anim-loop` / `--anim-ease-*` 令牌。
- **分隔条 `transition: width` 违红线**：EditorPane 分屏分隔条改 inset box-shadow 表达加粗。
- **19 处硬编码错误色**（`var(--text-error, #xxx)` fallback 与 `#e81123` 等）全部回收令牌。

#### Changed
- **首屏瘦身达标**：主包 JS 269.7 → **241.5 KB**、首屏 CSS 87.9 → **71.1 KB**（红线 ≤80KB）。设置面板 / 搜索面板 / 增量包 / 配方卡片改懒加载；xterm CSS 随终端 JS 一起按需注入。
- **高频交互按压反馈补齐**：菜单项（键盘 ↑↓ 高亮 + Enter 直选 + 焦点归还）、文件树行、控制台页签与工具钮、标题栏窗口钮、右栏 tab（迁移 BaseTabs）。
- **面板分隔条键盘可调**：左右栏 / 控制台高度 resizer 支持 Tab 聚焦后方向键步进（Shift=40px）、Home 复位、双击复位默认宽。
- **无障碍补底**：文件树 `role="treeitem"` + `aria-expanded/selected`、ActivityBar `aria-label/pressed`、搜索输入 combobox + `aria-activedescendant`、toast `aria-live="polite"`、状态栏 `role="status"`。
- **死代码清理**：anim.css 中对 scoped 组件无效的全局按压选择器（rt-btn/tb-btn/oc-card）、失效的 `.rt-btn` / `.st-tab` / `.st-seg` / `.cs-badge` 等。
- Rust 单测新增 fuzzy_score 3 项（现 97 通过 + 1 项 ignored 基准）。

## [0.2.5] - 2026-10-13

### Added
- **代码配色主题**：设置 → 通用新增「代码配色」选择器，内置 5 套语法配色 + 「跟随界面」，色块卡片即点即换（零重建换肤）：
  - 深邃黑（深色，VS Code Dark+ 风）/ 深蓝夜航（深色，Tokyo Night 风）
  - 亮白清爽（浅色，GitHub Light 风）/ 暖纸护眼（浅色，Solarized 风）
  - 高对比度（纯黑底 + 高亮加粗语法色，弱视友好）
  - 「跟随界面」默认：深色界面用深邃黑、浅色界面用亮白清爽，切换界面主题时代码配色自动联动。
  - 实现：`lib/editorThemes.ts` 主题注册表产出 `--code-*` CSS 变量挂编辑器宿主，高亮样式与编辑器 chrome 统一引用变量，换肤只重设变量；`settings.code_theme` 持久化（Rust 侧字段向前兼容，旧配置文件无该字段自动回落 auto）。md 笔记保持原有默认高亮，不受影响。

## [0.2.4] - 2026-10-13

依据《总体优化方案v1.md》完成的两轮改造：语境模型 + 导航重构 + AI 融合 + 动效体系 + 性能瘦身。

### Added
- **语境模型（双语境抽象）**：左栏面板 + 打开文件类型双因子判定 `dev` / `note`，驱动右栏 tab 集、RunBar 显隐、底部面板页签、AI 快捷动作集的联动。切换语境时校正右栏 tab（不在新集合内回落 AI），**不重置 AI 会话**。
- **Activity Bar（48px 纯图标导航）**：6 个语义单一入口（项目结构 / 文档中心 / 版本控制 / Maven / 笔记 / 标签），hover 出 tooltip，左侧 2px 选中指示条（只动 transform）。点当前入口可收起左栏。
- **引用查找面板**（开发语境）：以当前文件最外层符号（class/interface/enum/record）为锚点，跨文件检索同名符号，点击跳转定位。
- **AI 记忆面板**（开发语境）：项目级记忆存 `.easyide/memories.json`，记录项目约定供 AI 参照。
- **底部「问题」页签**：从运行输出自动抽取诊断（兼容 Maven `[ERROR] x.java:[12,5] msg` 与 Gradle `x.java:12: error: msg`），带错误计数徽标；仅代码语境显示。
- **AI 选区上下文（AI5）**：编辑器选中代码自动挂载到 agent store，AI 面板输入框显示引用条（含文件名与行号），**代码模式下 Ctrl+I 唤起 AI 面板**即可直接提问。提问时上下文以结构化文本注入，AI 无需再 `read_file` 找回来（省一轮往返与 token）。注入一次即清空。
- **AI 快捷动作 chips**：AI 面板顶部语境化快捷动作（代码 7 个 / 笔记 5 个），与 RunBar 共用 `stores/actions.ts` 的同一份定义。
- **动效强度设置**：设置 → 常规 → 动效强度 `[完整 / 精简 / 关闭]`，挂 `data-motion` 到 `<html>`，与系统 `prefers-reduced-motion` 双保险。
- **冷启动分段埋点**：Rust 侧注入 `__easyideTauriStart`，前端记录「导航→脚本」「导航→挂载」「Rust→挂载」「App 挂载完成」四段耗时至 `localStorage.easyide-boot-breakdown`。
- **栏宽偏好持久化**：左右栏宽度记入 localStorage，重启后保持。

### Changed
- **首屏主包从 1,117.66 KB 降到 229.80 KB（−79.4%）**，gzip 395.46 KB → 76.40 KB（−80.7%）。dist 总体积 2.0 → 2.1 MB（换来首屏 −79%）：
  - `markdown-it` 拆出：`lib/markdown/renderer.ts` 拆为纯文本工具（零依赖）+ 新增 `lib/markdown/md-render.ts`（渲染管线）；预览与 AI 消息按需懒加载。
  - `yaml` 改动态 `import()`（`lib/tags.ts`）。
  - `BacklinksPanel` / `PropertiesPanel`（笔记语境专属，代码场景永不打开）、`DocsPanel` / `VcsPanel` / `MavenPanel`（重 IO 面板）全部改 `defineAsyncComponent`。
  - `vite.config.ts` 加函数式 `manualChunks`，编辑器内核 / 框架 / markdown 三块 vendor 独立成 chunk。
  - `theme.css` 拆出 `anim.css`（动效与通用交互），首屏 CSS 90.13 KB → 77.68 KB。
- **导航重构**：`Ribbon.vue`（64px、图标+文字、10 个模块混编「面板切换 + 全幅视图 + 主题」）替换为 `ActivityBar.vue`（48px 纯图标、6 个单一语义入口）；清理 25 个 `rb.*` 死键与 jot 空态旧文案。
- **图谱 / 日历降级为右栏 tab**：原为全幅视图（整块替换工作区，导致左右栏消失、布局跳变）；现为右栏 tab，与左栏面板互不干扰。
- **底部面板升格**：从 `consoleVisible` 二态改为「输出 / 终端 / 问题」三页签常驻结构，可折叠（收起仅留页签条）。
- **AI 入口统一**：删除 `AiDialog.vue`（独立弹窗），编辑器右键菜单、选区悬浮按钮、文档中心「问 AI」全部导向右侧 AI 面板。**4 套入口收敛为 1 个中心**。
- **RunBar 改薄壳**：动作定义与提示词外移到 `stores/actions.ts`，与 AgentPanel 的 chips 同源，不再两处重复维护。
- **动效令牌体系化**：新增 `--anim-ease-out/in/spring`、`--dur-instant/fast/base/slow` 与语义别名 `--anim-hover/press/enter/leave`，替换散落的 130/150/170/90/80ms 硬编码。旧别名保留兼容。
- **AI 默认成为右栏首个可见 tab**（原默认 `outline`），落实「深度融合 AI」的产品定位。
- **全文搜索快捷键改为双击 Shift**（IDEA 式）：两次纯 Shift 按下、间隔 400ms 内且中间无其他按键即唤起搜索面板；标题栏搜索框提示同步改为「双击 Shift」。Ctrl+Shift+F 仍作为可改绑的备用键保留。
- **图谱 / 日历回归左侧大模块**（修正本轮前一条「降级为右栏 tab」的做法）：GraphView/CalendarView 自带完整布局（图谱含 240px 侧栏），320px 右栏装不下。现由活动栏入口进入主区全幅视图，左右栏保持可见；右栏 tab 集恢复为「AI · 大纲 · 链接类 · 元信息类」。
- **Activity Bar 悬浮反馈**：hover 时图标淡出、模块名淡入（纯 opacity 交叉淡入，符合动效红线），8 个大模块入口 + 主题/设置均有短名。
- **RunBar 终端按钮加文字**：图标旁显示「终端」，悬浮提示「弹出终端面板」，点击直落终端页签（与按钮文案一致）。
- **首屏 CSS 瘦身**：「系统打开文件」模式弹窗拆为懒加载组件 `OpenChoiceDialog.vue`（约 2.5KB 样式移出首屏包），首屏 CSS 回到 ≤80KB 预算内（78.41 KB，主包 JS 233.23 KB）。

### Fixed
- **布局跳变（串场）**：`ui.fullView` 概念废除，`showLeft` 内的 `if (!sameModule || ui.fullView) ui.view = "editor"` 特判补丁删除。图谱/日历切换不再顶掉左栏与 RunBar。
- **交互「不跟手」**：全局补 `:active` 按压反馈（`transform: scale(0.96)`，走合成器立即生效），覆盖按钮 / 导航 / 右栏 tab / 文件树与列表项；scoped 组件内单独补齐。此前所有交互只有 hover 反馈，点下去没有按下感。
- **工具调用不可读**：从纯文本工具名改为语义图标 + 中文标签 + 步骤序号 + 完成/拒绝徽标。
- **文件树「展不开」体感**：展开空目录 / 加载失败时此前都显示一片空白。现空目录显示「（空目录）」、失败显示「加载失败，点击重试」（可重试）。注：`code/epointbhcs/src/main/java` 在 SVN 仓库中即为空目录，Java 源码实际位于 `code/epointbhcs-parent/*/src/main/java/com/...`。
- **AI 记忆面板样式失效**：模板类名为 `mm-*` 而样式块写的是 `mem-*`（除根节点外全部错位），面板自 0.2.4 起无样式裸奔。已统一为 `mm-*`。
- 清理 Ribbon 时代死样式 `.rb-btn`（anim.css）。
- **执行中反馈**：旋转 spinner 改为三点脉冲（重绘更少、视觉噪音更低），并尊重 `prefers-reduced-motion`。
- 右栏 tab 切换的上浮位移在窄栏内略显晃动，改为纯淡入。
- AI 面板动效：工具调用结果卡入场、命令确认门滑入（吸引注意）；流式输出容器不加入场动画，避免每帧重放造成闪烁。
- 异步加载面板闪现：新增骨架屏 `.async-skeleton`（`background-position` 动画，不触发重排）。
- 收起态底部面板拖拽时高度计算基准错误：拖拽开始前先展开。

### 规范
- `AGENTS.md` 新增**语境模型**（明确反链/属性为笔记语境专属、AI 动作集共用定义）、**动效七条红线**（含 scoped 样式需单独补按压反馈的坑）、**AI 集成约定**（单一入口、选区上下文、Ctrl+I 不得与斜体冲突）；布局章节按已落地的 ActivityBar 如实更新，并写入首屏包体硬指标。

## [0.2.3] - 2026-10-12

### Added
- **系统托盘**：托盘图标 + 右键菜单（显示主窗口 / 退出），双击托盘唤起主窗口；**关闭窗口（含 Alt+F4）最小化到托盘**而非退出，真正退出走托盘「退出」；托盘不可用时关闭仍正常退出（防窗口被藏起无入口）。

### Fixed
- **输出/终端位置与整体布局**：主区域改为纵向布局（工具条在顶、编辑区居中、输出/终端沉底，IDEA 式）——此前 RunBar/编辑区/控制台三个 flex 子项横排，控制台成了编辑器旁边的竖条，整体凌乱。
- **对话「停止」没反应**：此前只取消了当前一次 AI 流，工具循环继续跑、状态不复位。现在「停止」停整条链：置停止标志逐步退出循环 + 取消 AI 流 + **终止正在跑的命令进程** + 关闭确认门，状态立即复位。
- **僵尸进程清理**：退出时（托盘退出/关闭退出）杀掉所有已登记子进程树（taskkill /T）并终止终端 ConPTY 会话；命令正常结束即解除进程登记，不再残留。

## [0.2.2] - 2026-10-12

### Fixed
- **大模块功能区串场**：此前图谱/日历与左侧面板叠加共存，切回「代码」时中心区仍停留在图谱，出现"图谱+代码树同屏、图谱冲掉代码功能区"。现恢复**每个大模块是独立功能区**：图谱/日历整块全幅替换工作区；点任何大模块都切换到该模块自己的功能区（同模块再点保留画布/小计内容视图），Ribbon 高亮与实际功能区严格一致。
- **Ctrl+P 检索打开文件不回编辑区**：图谱/日历全幅视图下经检索面板打开文件时，此前文件开了标签但视图留在原地，现统一回到编辑功能区。

## [0.2.1] - 2026-10-12

修复 0.2.0 实测问题：高频卡死、Maven 启动报错、笔记模块形态与布局细节。

### Fixed
- **卡死（主线程阻塞）**：28 个会启动子进程或做重 IO 的 Tauri 命令（Maven 依赖树、版本控制状态/差异、增量包、全文搜索、索引重建、打开工作区、文件导入等）全部移出主线程（async + spawn_blocking），UI 不再被 mvn / git / svn 子进程冻结。
- **Maven「%1 不是有效的 Win32 应用程序 (os error 193)」**：Windows 下可执行候选只接受 `.exe/.cmd/.bat`，Unix 版 `mvnw`/`bin/mvn` 脚本跳过并提示改用 `mvnw.cmd`；路径配错时给可读指引；`.cmd/.bat` 统一经 `cmd /C` 启动（工具链版本探测同修）。
- 右侧栏展开手柄在 RunBar 隐藏时的位置错位；文件树多选监听器泄漏。

### Changed
- **笔记模块改为独立清单**：不再显示项目树，与小计一致单独维护（按目录分组的笔记列表 + 筛选 + 新建/删除）。
- **模块顺序调整**：文档升至第二位（代码 / 文档 / 笔记 / 小计 / 标签 / 版本控制 / Maven / 图谱 / 日历）。
- **文件树视觉**：文件夹行加底色与加粗，与文件行区分。

## [0.2.0] - 2026-10-12

V2 配方系统（方案见《改造报告与方案V2.md》）+ V3 模块形态整修与问题修复（方案见《改造报告与方案V3.md》，决策 D1–D6 已确认）。

### Added
- **V2-P0 命令配方系统（Recipe）**：AI 首次执行的命令可沉淀为配方（`.easyide/recipes/`），指纹（构建文件 sha256 + 平台）命中即走本地快速通道直接 spawn（零 AI、零 token）；指纹失效自动检测并回落 AI 增量确认/重推理，配方升版时旧版归档 `history/` 可回滚。RunBar 动作带「直通 / 需确认」状态徽标；未信任配方首次直通前轻确认，可一键「执行并信任」。配方卡支持从本次 AI 命令候选中挑选、编辑命令/工作目录/就绪探针。
- **V2-P0 项目模型探测**：打开工作区自动识别项目类型（Maven 单/多模块、Gradle、npm/pnpm/yarn、pip/poetry/uv、Cargo、Go、CMake、混合仓库），输出模块清单、统一任务槽（run/build/test/deps/clean）与建议命令（配方卡预填）；语言统计与指纹文件清单（配方强指纹来源）。
- **V2-P0 配方安全**：危险命令硬拦截对快速通道同样生效；`.easyide/recipes/` 由配方命令层独占写入（`write_text_file` 拒绝写入，防 Agent 注入）；工具链环境变量按路径指纹缓存（消除重复子进程探测，保障快速通道 <50ms）。
- **版本控制 Git + SVN（V3-P2）**：统一 VCS 抽象（`src-tauri/src/vcs/`），打开项目自动探测 `.git`/`.svn`；SVN 支持状态/差异/日志/基线（增量包支持 svn revision 基线）；「版本控制」面板（原 Git 面板）Git/SVN 一键切换，状态栏显示分支或 `svn trunk@r1234`；文件树着色通用化；新增 SVN 工具链探测（设置 → 工具链）。
- **Maven 多模块（V3-P1）**：依赖树与一键 exclusion 支持模块选择（项目模型模块清单下拉）。

### Changed
- **模块重排（V3-P0，D1）**：Activity Bar 首模块改为「代码」（项目结构与代码开发，默认选中），「笔记」独立为第二模块（笔记树只含 .md/画布/图谱，新建笔记/画布归位其中）；代码树右键新增「新建文件」，「新建笔记」移出代码语境。
- **中心区视图矩阵（V3，D2/D4）**：图谱/日历/画布为全幅视图，左面板可叠加显示（点面板按钮不再被弹回编辑器）；RunBar 仅在代码/版本控制/Maven 开发语境显示；编辑器空状态按语境显示「打开或创建一个文件」（开发语境）或「选择或创建一篇笔记」（笔记语境）。
- **术语统一（V3，D5）**：「知识库」→「项目」，「未打开笔记」→「未打开文件」，「搜索笔记…」→「搜索项目…」，「库根目录」→「项目根目录」。
- **目录设置拆分（V3，D6）**：日记目录与小计目录拆为两个独立设置（daily_dir / jot_dir），小计不再落进日记目录。

### Fixed
- **Maven 启动失败 program not found（V3-P1）**：Maven 可执行解析改四级链（项目 mvnw > 设置路径 > 自动探测 > 检测指引报错），`.cmd/.bat` 经 `cmd /C` 启动，设置页「留空自动探测」承诺兑现；退出码判定不再静默吞错。
- 未跟踪文件 diff 空白（`git diff --no-index` 退出码 1 被当错误吞掉）、detached HEAD 显示 `HEAD@<短提交号>`、重命名路径含 ` -> ` 误切（V3-P2）。
- 图片文件从树中点开改为预览弹窗（原先走文本读取链路，二进制无法打开）；预览空态补文案（V3-P3）。
- 稳健性：Mutex 锁中毒不再 panic；危险命令识别收紧（命令词边界 + `cmd /C`、`bash -c` 内层递归解析，`mvn -Dformat=…` 等不再误伤）；配方保存时过危险校验；pom 备份/打包历史写入失败改为告警（V3-P3）。
- 清理死代码与 i18n 死键（Ribbon 未引用函数、文件树 graph 死分支、无引用文案）。

## [0.1.0] - 2026-10-08

由 EasyMD 0.2.0 分叉为独立产品 EasyIDE（轻量极速的 AI 代码 IDE）的首个版本，改造方案（P0-P5）见《改造报告与方案.md》。

### Added
- **多标签编辑器**（P0）：标签栏（脏标记/中键或 Ctrl+W 关闭/右键批量关闭）、Ctrl+Tab 切换、按工作区恢复会话。
- **多语言代码编辑**（P0）：CodeMirror 6 语言包按需动态加载（Java/XML/JSON/JS/TS/Python/C++/HTML/CSS/SQL/YAML/TOML/Properties/Shell），行号、折叠、括号匹配、等宽字体；文件树按类型显示图标、编译产物目录置灰、项目点文件可见。
- **代码索引与四级检索**（P1）：Rust 符号索引引擎（类/接口/枚举/方法/函数/字段，mtime 增量 + JSON 缓存 + watcher 实时更新）；Ctrl+P 文件 / Ctrl+N 类 / Ctrl+Shift+Alt+N 符号 / Ctrl+Shift+F 并行全文搜索；右侧大纲面板支持代码符号跳转。
- **项目文档中心**（P2，移植 idea-md-assistant）：项目内 MD 一键扫描（28 排除目录 + 31 AI 工具目录识别）、五级分类链（手动映射/知识库目录/AI 目录/AI 缓存 mtime 失效/规则打分）、四分组模式、归档物理移动、ZIP 打包、AGENTS.md 标记块合并生成、AI 批量分类与 5 个快捷操作；知识库项目维度化（.easyide/）。
- **AI Agent 中枢**（P3）：流式对话（OpenAI 兼容/Anthropic 双协议 SSE，可取消）、工具调用循环（read_file/list_dir/search_text/search_symbols/run_command，最多 8 轮）、命令确认门 + 危险命令双层拦截、底部控制台（输出流/状态/进程树终止）、会话持久化、AGENTS.md 自动注入系统提示词、工具链配置中心（JDK/Maven/Node/Git 自动探测与环境注入）、RunBar 七个预设场景（运行/日志/构建/依赖/修复/解读/测试）。
- **Git 集成**（P4）：文件树修改/新增/删除着色、分支与变更面板、unified diff 视图、AI 生成提交信息。
- **Maven 工具箱**（P4）：依赖树解析（多模块）、版本冲突高亮与过滤、一键 exclusion 写入 pom.xml（自动备份）、AI 分析冲突。
- **增量包**（P4）：git tag/commit 基线、classes/war/fat-jar 三模板、内部类收集、多模块映射、打包历史。
- 设置新增「工具链」「快捷键」页签；快捷键重排（Ctrl+N 类搜索、Ctrl+Alt+N 新建笔记）。
- 画布/图谱/日历与各语言包懒加载分包，主包体积较 easymd 下降。

### Fixed
- 修复 SettingsDialog 面板 transition 多子元素模板错误（easymd 带来的潜伏问题，dev 模式阻塞）。

## [EasyMD 0.2.0] - 2026-10-07

### Added
- 设置新增「关于」页签：集中展示产品名、版本号（运行时读取）、作者、联系邮箱（一键复制）、GitHub 源码仓库链接与开源许可证，应用内即可联系作者或跳转仓库。

### Changed
- 统一发布人身份：package.json 作者、Git 提交身份统一为 clb <lamthebest@foxmail.com>。

### Fixed

## [EasyMD 0.1.0] - 2026-10-06

首个发布版本：本地优先的 Markdown 知识库桌面应用（Tauri 2 + Vue 3 + Rust）。

### Added
- Markdown 编辑器（源码/预览双模式）与 .canvas 画布。
- 双向链接、反链面板、关系图谱、文件管理、标签、全文搜索、日记、小计时间线、日历看板。
- AI 辅助与 MCP 云同步（外部服务）。


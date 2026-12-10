# EasyIDE

轻量、极速、AI 原生的代码 IDE。**给足配置（JDK / Maven / 大模型 Key），拉依赖、热构建、运行、Debug 日志、问题诊断与多 Agent 协作都能就地完成。**

由 [EasyMD](https://github.com/FortC/Easy-MD) 0.2.0 分叉演进而来，两条产品线独立维护：EasyMD 专注知识笔记，EasyIDE 专注轻快编码与项目文档协同。

## 核心特性

- **极致轻快**：Tauri 2 + Vue 3 + CodeMirror 6 内核，冷启动 <1.2s，Windows 安装包约 3.8MB，**首屏主包 JS ≤ 250 KB（实测 234.5 KB）**，不引入 LSP/Electron 等重依赖。
- **双语境架构**：自动识别「代码开发」与「笔记/小计」语境，运行栏、右侧面板与底部控制台按语境自适应切换；保留 EasyMD 文档中心、双链、小计、日历与关系图谱能力。
- **仿 IDEA 核心开发体验**：
  - **四级全局检索与跨页签保留**：双击 Shift 全局搜索、`Ctrl+P` 文件、`Ctrl+N` 类、`Ctrl+Shift+Alt+N` 符号，切换页签保留关键词并支持 `Tab` 循环。
  - **智能跳转与导航历史**：`Alt+点击` / `Ctrl+点击` / `Ctrl+B` 跳转类、声明、对象成员调用与 import 路径（支持 Java / JS / TS / Vue / Python / Kotlin / Rust / Go），`Ctrl+Alt+←/→` 后退/前进。
  - **高频效率弹窗**：`Ctrl+E` 最近文件与工具窗口、`Ctrl+F12` 悬浮文件结构（支持驼峰首字母筛选）、`Alt+F7` 全项目真·查找引用（按文件分组区分定义/导入/调用）、`F11` / `Shift+F11` 行书签管理、`Ctrl+Shift+T` 恢复刚关闭标签、`Ctrl+Shift+Backspace` 跳回上次编辑位。
  - **原生风格代码编辑器**：行号与修改行色带标注、行级 Git/SVN 提交追溯（Blame）、右键上下文菜单、语义递进扩选（`Alt+Shift+→/←`）、复制引用（`Ctrl+Alt+Shift+C`）、状态栏 `行:列` 跳转与 `LF/CRLF` 切换。
  - **小锤子快速热构建与多开分身**：`Ctrl+F9` 快速编译后端并同步前端热资源免重启生效；支持多窗口独立运行不同项目，停止类操作统一二次确认防误触。
- **AI Harness 与多 Agent 团队**：
  - 支持 OpenAI 兼容 / Anthropic / 本地模型，一键导入本机 CC Switch 与环境变量配置，顶部快捷切换模型与档案。
  - 自动探测本机 Claude / Codex / 项目目录 Skills，`/` 呼出技能、`@` 或拖拽/右键附加代码与笔记、`Ctrl+V` 贴图多模态识图、`/compact` 长轮次压缩与多 CLI 团队协作。
- **完整 Git / SVN 与 Maven 工具箱**：
  - 支持 Git & SVN 状态树（一键展开最小变更层级）、差异对比、提交/推送/更新完整操作反馈与明细报告；内置 Maven 依赖树分析、冲突排查与增量包打包。
- **本地优先与安全防线**：磁盘文件是唯一真相源，AI Key 与私有状态仅存本地；危险命令硬拦截，AI 写文件与执行命令均经就地确认门。
- **外部 Agent 接入与 CLI 自动化（`easyide-cli`）**：
  - 提供独立控制台原生命令行工具 `easyide-cli`，支持 `--json` 统一结构化输出与规范退出码，覆盖离线工作区索引检索、安全文件读写/补丁、Git/SVN、Maven 离线模块分析、文档中心、Skills 与工具链命令执行。
  - 内置本地回环自动化桥接（`127.0.0.1` 随机端口 + 256 位随机令牌鉴权），支持外部 Agent 在线读取运行中 EasyIDE 活动上下文、跳行打开文件、刷新重载标签、查看编译问题与日志、触发小锤子热构建及运行配置。
  - 内置标准 **MCP Stdio 服务端**（`easyide-cli mcp serve`），一条 JSON 配置即可接入 Claude Code / Codex / Cursor / Antigravity 等外部 Agent。

## 外部 Agent / CLI 自动化接入

在「设置 → CLI 自动化」中可一键将 `easyide-cli` 注册到用户 PATH、启停本地自动化桥接并复制 MCP 配置。

```bash
# 1. 工作区概览与高速检索（复用 EasyIDE 缓存，毫秒级响应）
easyide-cli info --json
easyide-cli search symbols UserService --json
easyide-cli search text "TODO" --limit 50 --json

# 2. 安全文件读写与精确补丁（经 safe_join 与 .easyide/recipes 写保护）
easyide-cli file read src/Main.java --from-line 1 --to-line 80 --json
easyide-cli file patch src/Main.java --old "oldCode()" --new "newCode()" --dry-run --json

# 3. 在线操控运行中的 EasyIDE 窗口（自动匹配工作区或用 --pid 指定）
easyide-cli ide instances --json
easyide-cli ide context --json
easyide-cli ide open src/Main.java --line 42 --focus
easyide-cli ide hot-reload --scope auto --json
easyide-cli ide problems --json

# 4. 启动内置 MCP Stdio 服务端（支持 19 个结构化工具）
easyide-cli mcp config
easyide-cli mcp serve --workspace D:\your-project
```

MCP 客户端配置示例（Claude Code / Codex / Cursor / Antigravity）：

```json
{
  "mcpServers": {
    "easyide": {
      "command": "easyide-cli",
      "args": ["mcp", "serve"]
    }
  }
}
```

## 安装 / Install

- **Windows 安装包（推荐）**：下载 `EasyIDE_0.5.1_x64-setup.exe`（中文向导、当前用户安装免管理员、自动注册右键菜单，内置 `easyide-cli.exe` 与灰度增量自动更新）。
  - 官网直链：[https://www.clblog.online/dl/v1/installer/easy-ide/windows-x64/latest](https://www.clblog.online/dl/v1/installer/easy-ide/windows-x64/latest)
  - GitHub Releases：[https://github.com/FortC/Easy-IDE/releases](https://github.com/FortC/Easy-IDE/releases)
- **便携免安装版**：从 release 产物直接运行 `EasyIDE.exe`。
- **应用内更新**：打开「设置 → 关于」检查并下载更新，确认重启后完成安装。公司节点优先，连接失败或服务端异常时使用云端节点；更新前会保存所有打开的修改，保存失败则停止更新。早于内置更新功能的版本需先使用安装包覆盖安装一次。更新异常中断后如果无法启动，请使用官网安装包覆盖安装。
- **多项目运行与调试**：运行配置按工作区隔离，切换项目时不让旧项目的热编译回调误停其他服务；JDWP 调试端口发生冲突时，后启动的项目会使用空闲端口，启动提示显示实际端口。Tomcat 的 HTTP 端口仍由各项目配置决定。

## 使用 / Usage

1. 首次启动 → 选择本地代码项目目录（支持在项目切换菜单选择「新窗口独立打开」多开使用）。
2. 打开「设置（`Ctrl+,` / `Ctrl+Alt+S`）→ AI」配置模型 Key 或一键导入本机 CC Switch 配置；在「工具链」自动探测 JDK / Maven / Node / Git / SVN。
3. 常用快捷键速查：
   - **双击 Shift**：全局搜索（支持 `Tab` 切页签保留关键词）
   - **`Ctrl+E` / `Ctrl+F12`**：最近文件与工具窗口 / 悬浮文件结构速跳
   - **`Alt+点击` / `Ctrl+B` / `Alt+F7`**：跳转定义 / 全项目查找引用
   - **`Ctrl+Alt+←/→` / `Ctrl+Shift+Backspace`**：导航后退前进 / 上次编辑位置
   - **`F11` / `Shift+F11` / `Ctrl+Shift+T`**：切换行书签 / 书签列表 / 恢复刚关闭标签
   - **`Ctrl+F9` / `Ctrl+I`**：小锤子免重启热构建 / 唤起右侧 AI 面板

## 本地开发

```bash
npm install          # 安装前端依赖
npm run tauri dev    # 开发模式运行
npm run verify       # 前端类型检查 + 构建 + 首屏包体预算门禁
npm run build:cli    # 编译 release 版 easyide-cli 命令行与 MCP 工具
cargo test --manifest-path src-tauri/Cargo.toml   # Rust 单元测试
npx tauri build      # 构建 release 可执行文件与 NSIS 安装包
```

## 数据存放

- 项目级状态：`<项目根>/.easyide/`（文档分类、AI 会话、命令配方、运行配置）
- 用户设置与索引缓存：`%APPDATA%/com.easyide.app/`

## 性能实测（10,000 文件合成基准）

| 指标 | 预算 | 实测 |
|---|---|---|
| 首屏主包 JS | ≤ 250 KB | **234.5 KB**（gzip 79.3 KB） |
| 首屏 CSS | ≤ 76 KB | **65.9 KB**（gzip 10.5 KB） |
| 10k 文件全量索引 | < 3s | **240 ms** |
| 符号搜索 / 10k 全文搜索 | < 30ms / < 300ms | **3.4 ms / 37 ms** |
| Windows 安装包 | < 15 MB | **约 3.8 MB** |

## 关于与联系作者

- 作者：**Caoyuhao**
- 邮箱：`1245507952@qq.com`
- 主页：[https://www.clblog.online](https://www.clblog.online)
- 仓库：[GitHub](https://github.com/FortC/Easy-IDE) · [Gitee](https://gitee.com/caoyuhao97/Easy-IDE)

## License

[MIT](./LICENSE)

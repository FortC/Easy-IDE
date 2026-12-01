//! EasyIDE 命令行与 MCP 自动化工具（控制台子系统，支持管道、JSON 输出与外部 Agent 直连）

fn main() {
    let code = easyide_lib::cli::main_entry();
    std::process::exit(code);
}

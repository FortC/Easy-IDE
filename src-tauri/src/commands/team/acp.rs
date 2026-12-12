//! ACP v1 over stdio. Each worker owns one session and closes it after the turn.
//! The caller supplies conversation history. No client-side file or terminal access.
use super::{
    insert_cancel, insert_pid, kill_process_tree, remove_cancel, remove_pid, toolchain, AppHandle,
    Emitter, TeamTaskDoneEvent, TeamWorkerStarted, WorkerInvocation,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

static RUNS: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(Default::default);
pub(super) fn is_running(id: u32) -> bool {
    RUNS.lock().unwrap_or_else(|e| e.into_inner()).contains(&id)
}

fn send(out: &mut impl Write, message: Value) -> Result<(), String> {
    writeln!(out, "{message}")
        .and_then(|_| out.flush())
        .map_err(|e| format!("ACP 写入失败：{e}"))
}

fn read_frames(input: impl Read, tx: mpsc::SyncSender<Result<Value, String>>) {
    let mut reader = BufReader::new(input);
    loop {
        let mut line = Vec::new();
        // Bound both the frame size and the outstanding frame count.
        match (&mut reader)
            .take(4 * 1024 * 1024)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => break,
            Ok(_) if line.last() == Some(&b'\n') => {
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                let frame =
                    serde_json::from_slice(&line).map_err(|e| format!("ACP 消息解析失败：{e}"));
                if tx.send(frame).is_err() {
                    break;
                }
            }
            _ => {
                let _ = tx.send(Err("ACP 消息过长或传输中断".into()));
                break;
            }
        }
    }
}

fn turn(
    mut submit: impl FnMut(Value) -> Result<(), String>,
    frames: mpsc::Receiver<Result<Value, String>>,
    root: &Path,
    prompt: &str,
    cancel: &AtomicBool,
    mut emit: impl FnMut(&str, bool),
) -> Result<(), String> {
    let mut session = String::new();
    let mut expected = 1;
    let mut deadline = Instant::now() + Duration::from_secs(45);
    submit(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":1, "clientCapabilities":{},
            "clientInfo":{"name":"easyide","version":env!("CARGO_PKG_VERSION")}
        }}),
    )?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            if !session.is_empty() {
                let _ = submit(
                    json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}}),
                );
            }
            return Err("已中止".into());
        }
        if Instant::now() >= deadline {
            return Err("ACP 响应超时，请检查启动命令及登录状态".into());
        }
        let msg = match frames.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) => frame?,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("ACP 连接已关闭，请检查代理命令和登录状态".into()),
        };
        if msg["jsonrpc"] != "2.0" {
            return Err("代理未返回 JSON-RPC 2.0 消息".into());
        }
        if let Some(method) = msg["method"].as_str() {
            if let Some(id) = msg.get("id") {
                // Never silently grant permissions requested by an external agent.
                let reply = if method == "session/request_permission" {
                    emit("ACP 权限请求已拒绝，本次连接仅支持文本对话。", true);
                    json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})
                } else {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported"}})
                };
                submit(reply)?;
            } else if method == "session/update"
                && expected == 3
                && msg["params"]["sessionId"] == session
            {
                let update = &msg["params"]["update"];
                if update["sessionUpdate"] == "agent_message_chunk"
                    && update["content"]["type"] == "text"
                {
                    if let Some(text) = update["content"]["text"].as_str() {
                        emit(text, false);
                    }
                }
                deadline = Instant::now() + Duration::from_secs(300);
            }
            continue;
        }
        if msg["id"] != expected {
            continue;
        }
        if let Some(error) = msg.get("error") {
            return Err(format!(
                "ACP 请求失败：{}",
                error["message"].as_str().unwrap_or("未知错误")
            ));
        }
        let result = &msg["result"];
        match expected {
            1 => {
                if result["protocolVersion"] != 1 {
                    return Err("代理不支持 ACP v1".into());
                }
                submit(json!({"jsonrpc":"2.0","id":2,"method":"session/new",
                    "params":{"cwd":root,"mcpServers":[]}}))?;
            }
            2 => {
                session = result["sessionId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("ACP 代理未返回会话编号")?
                    .to_string();
                submit(json!({"jsonrpc":"2.0","id":3,"method":"session/prompt",
                    "params":{"sessionId":session,"prompt":[{"type":"text","text":prompt}]}}))?;
                deadline = Instant::now() + Duration::from_secs(300);
            }
            _ => {
                return match result["stopReason"].as_str() {
                    Some("end_turn") => Ok(()),
                    Some("cancelled") => Err("已中止".into()),
                    Some(reason) => Err(format!("ACP 提前结束：{reason}")),
                    None => Err("ACP 响应缺少结束原因".into()),
                }
            }
        }
        expected += 1;
    }
}

pub(super) fn start(
    app: AppHandle,
    root: PathBuf,
    inv: WorkerInvocation,
    run_id: u32,
    team_id: String,
    task_id: String,
    prompt: String,
) -> Result<TeamWorkerStarted, String> {
    let mut cmd = toolchain::command_for(&inv.program)
        .map_err(|fmt| toolchain::describe_format(fmt).to_string())?;
    let mut child = cmd
        .args(inv.args)
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ACP 启动失败：{e}"))?;
    let pid = child.id();
    let cancel = Arc::new(AtomicBool::new(false));
    RUNS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(run_id);
    insert_pid(run_id, pid);
    insert_cancel(run_id, cancel.clone());
    std::thread::spawn(move || {
        let start = Instant::now();
        let (tx, rx) = mpsc::sync_channel(16);
        let input = child.stdout.take().expect("piped stdout");
        let mut output = child.stdin.take().expect("piped stdin");
        let mut diagnostics = child.stderr.take().expect("piped stderr");
        // A stalled agent may stop draining stdin even during a large prompt.
        // Keep the event loop responsive to timeouts and cancellation in that case.
        let (outbox, outgoing) = mpsc::sync_channel(8);
        let errors = tx.clone();
        std::thread::spawn(move || {
            for message in outgoing {
                if let Err(error) = send(&mut output, message) {
                    let _ = errors.send(Err(error));
                    break;
                }
            }
        });
        std::thread::spawn(move || read_frames(input, tx));
        // An agent can write verbose diagnostics (including credentials) on stderr.
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut diagnostics, &mut std::io::sink());
        });
        let res = turn(
            move |message| {
                outbox
                    .try_send(message)
                    .map_err(|_| "ACP 代理未读取输入或已断开".to_string())
            },
            rx,
            &root,
            &prompt,
            &cancel,
            |text, stderr| {
                let _ = app.emit(
                    "team-task-log",
                    json!({
                        "run_id":run_id, "team_id":team_id, "task_id":task_id, "line":text,
                        "stderr":stderr,"delta":true
                    }),
                );
            },
        );
        // The input pipe has closed. Allow the agent to finish before terminating its tree.
        for _ in 0..10 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if matches!(child.try_wait(), Ok(None)) {
            kill_process_tree(pid);
        }
        let _ = child.wait();
        remove_pid(run_id);
        remove_cancel(run_id);
        RUNS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&run_id);
        let _ = app.emit(
            "team-task-done",
            TeamTaskDoneEvent {
                run_id,
                team_id,
                task_id,
                ok: res.is_ok(),
                exit_code: None,
                duration_ms: start.elapsed().as_millis() as u64,
                error: res.err().unwrap_or_default(),
            },
        );
    });
    Ok(TeamWorkerStarted {
        run_id,
        command: inv.display,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdio_round_trip_with_child_process() {
        let script = r#"
            const rl = require("readline").createInterface({input:process.stdin});
            function send(message) {
                console.log(JSON.stringify({jsonrpc:"2.0", ...message}));
            }
            rl.on("line", line => {
                const {id,method,params} = JSON.parse(line);
                if (method === "initialize") send({id,result:{protocolVersion:1}});
                if (method === "session/new") send({id,result:{sessionId:"demo"}});
                if (method === "session/prompt") {
                    for (const text of ["echo:",params.prompt[0].text]) {
                        send({method:"session/update",params:{sessionId:params.sessionId,
                            update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text}}}});
                    }
                    send({id,result:{stopReason:"end_turn"}});
                }
            });"#;
        let mut child = toolchain::hidden_new("node")
            .args(["-e", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, rx) = mpsc::sync_channel(16);
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || read_frames(stdout, tx));
        let mut reply = String::new();
        let mut stdin = child.stdin.take().unwrap();
        let result = turn(
            |message| send(&mut stdin, message),
            rx,
            &std::env::temp_dir(),
            "你好\nACP",
            &AtomicBool::new(false),
            |chunk, _| reply.push_str(chunk),
        );
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
        assert_eq!(reply, "echo:你好\nACP");
    }

    #[test]
    fn cancel_active_turn_sends_notification() {
        let (tx, rx) = mpsc::sync_channel(2);
        tx.send(Ok(
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
        ))
        .unwrap();
        tx.send(Ok(
            json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"demo"}}),
        ))
        .unwrap();
        let cancel = AtomicBool::new(false);
        let mut last = Value::Null;
        let result = turn(
            |message| {
                if message["method"] == "session/prompt" {
                    cancel.store(true, Ordering::Relaxed);
                }
                last = message;
                Ok(())
            },
            rx,
            Path::new("/test"),
            "Hi",
            &cancel,
            |_, _| {},
        );
        assert_eq!(result.unwrap_err(), "已中止");
        assert_eq!(last["method"], "session/cancel");
        assert_eq!(last["params"]["sessionId"], "demo");
    }

    #[test]
    fn protocol_round_trip_and_permission_denial() {
        let frames = [
            json!({"id":1,"result":{"protocolVersion":1}}),
            json!({"id":2,"result":{"sessionId":"abc"}}),
            json!({"id":3,"method":"session/request_permission","params":{}}),
            json!({"method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"wrong"}}}}),
            json!({"method":"session/update","params":{"sessionId":"abc","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"你好"}}}}),
            json!({"id":3,"result":{"stopReason":"end_turn"}}),
        ];
        let (tx, rx) = mpsc::sync_channel(8);
        for mut frame in frames {
            frame["jsonrpc"] = json!("2.0");
            tx.send(Ok(frame)).unwrap();
        }
        let mut sent = Vec::new();
        let mut text = String::new();
        turn(
            |message| send(&mut sent, message),
            rx,
            Path::new("/test"),
            "line\n2",
            &AtomicBool::new(false),
            |chunk, err| {
                if !err {
                    text.push_str(chunk)
                }
            },
        )
        .unwrap();
        assert_eq!(text, "你好");
        let requests: Vec<Value> = String::from_utf8(sent)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(requests[2]["params"]["prompt"][0]["text"], "line\n2");
        assert_eq!(requests[3]["result"]["outcome"]["outcome"], "cancelled");
    }
}

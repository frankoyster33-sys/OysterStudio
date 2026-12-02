use super::*;
use serde_json::json;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, Lines};
use tokio::process::{ChildStdin, ChildStdout};

pub(super) async fn supports_acp(binary: &Path) -> bool {
    tokio::time::timeout(
        Duration::from_secs(3),
        engines::command(binary).args(["acp", "--help"]).output(),
    )
    .await
    .is_ok_and(|result| {
        result.is_ok_and(|out| {
            out.status.success()
                && [&out.stdout, &out.stderr]
                    .iter()
                    .any(|text| String::from_utf8_lossy(text).contains("--stdio"))
        })
    })
}

struct Rpc {
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Rpc {
    async fn send(&mut self, message: Value) -> Result<(), String> {
        let mut line = serde_json::to_vec(&message).map_err(|error| error.to_string())?;
        line.push(b'\n');
        self.input
            .write_all(&line)
            .await
            .map_err(|error| format!("无法向 Antigravity 发送请求。{error}"))
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        Ok(id)
    }

    async fn next(&mut self) -> Result<Value, String> {
        while let Some(line) = self
            .output
            .next_line()
            .await
            .map_err(|error| error.to_string())?
        {
            if let Ok(message) = serde_json::from_str(&line) {
                return Ok(message);
            }
        }
        Err("Antigravity 连接已关闭。".into())
    }

    async fn answer(&mut self, id: &Value, result: Value) -> Result<(), String> {
        self.send(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .await
    }

    async fn reject_unsupported(&mut self, message: &Value) -> Result<(), String> {
        if let Some(id) = message.get("id") {
            if message["method"] == "session/request_permission" {
                return self.answer(id, permission_outcome(None)).await;
            }
            self.send(json!({
                "jsonrpc":"2.0","id":id,
                "error":{"code":-32601,"message":"Client method unavailable"}
            }))
            .await?;
        }
        Ok(())
    }

    fn result(packet: Value, method: &str) -> Result<Value, String> {
        if let Some(error) = packet.pointer("/error/message").and_then(Value::as_str) {
            return Err(format!("Antigravity {method} 失败。{error}"));
        }
        packet
            .get("result")
            .cloned()
            .ok_or_else(|| format!("Antigravity {method} 未返回结果。"))
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.request(method, params).await?;
        loop {
            let packet = self.next().await?;
            if packet.get("method").is_some() {
                self.reject_unsupported(&packet).await?;
            } else if packet["id"].as_u64() == Some(id) {
                return Self::result(packet, method);
            }
        }
    }
}

fn permission_outcome(option: Option<&str>) -> Value {
    match option {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    }
}

#[derive(Default)]
struct ToolInfo {
    title: String,
    details: String,
}

impl ToolInfo {
    fn update(&mut self, tool: &Value) {
        if let Some(title) = tool["title"]
            .as_str()
            .filter(|title| !title.trim().is_empty())
        {
            self.title = title.into();
        }
        if let Some(input) = tool.get("rawInput").filter(|value| !value.is_null()) {
            self.details = input
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| serde_json::to_string_pretty(input).unwrap_or_default());
        }
    }
}

fn stream_progress(events: &impl Events, event: &mut StreamEventPayload, text: &str) {
    event.status = "progress".into();
    event.text = text.into();
    events.stream(event);
}

impl Step<'_> {
    async fn connect_acp(&self, rpc: &mut Rpc) -> Result<String, String> {
        let init = rpc
            .call(
                "initialize",
                json!({
                    "protocolVersion":1,
                    "clientCapabilities":{},
                    "clientInfo":{"name":"OysterStudio","version":env!("CARGO_PKG_VERSION")}
                }),
            )
            .await?;
        if init["protocolVersion"] != 1 {
            return Err("本机 Antigravity 使用了当前 Studio 无法识别的 ACP 版本。".into());
        }
        let requested = self.session.unwrap_or_default();
        let session = if requested.is_empty() {
            let created = rpc
                .call("session/new", json!({"cwd":self.cwd,"mcpServers":[]}))
                .await?;
            created["sessionId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or("Antigravity 未返回会话编号。")?
                .to_owned()
        } else {
            rpc.call(
                "session/load",
                json!({"sessionId":requested,"cwd":self.cwd,"mcpServers":[]}),
            )
            .await?;
            requested.into()
        };
        let (model, effort) = model_flags(self.role);
        if !model.is_empty() {
            rpc.call(
                "session/set_model",
                json!({"sessionId":session,"modelId":model}),
            )
            .await?;
        }
        if !effort.is_empty() {
            rpc.call(
                "session/set_config_option",
                json!({
                    "sessionId":session,"configId":"thought_level","value":effort
                }),
            )
            .await?;
        }
        rpc.call(
            "session/set_mode",
            json!({
                "sessionId":session,"modeId":agy_manual_mode(self.role)
            }),
        )
        .await?;
        Ok(session)
    }

    async fn approve_acp(
        &self,
        events: &impl Events,
        event: &mut StreamEventPayload,
        params: &Value,
        tool: ToolInfo,
    ) -> Result<(bool, Value), String> {
        let option = |kind: &str| {
            params["options"].as_array()?.iter().find_map(|item| {
                (item["kind"] == kind)
                    .then(|| item["optionId"].as_str())
                    .flatten()
            })
        };
        let reject = option("reject_once");
        // Read-only roles retain the restrictions of the prior plan-mode runner.
        if self.role.read_only {
            return Ok((false, permission_outcome(reject)));
        }
        let allow_once = option("allow_once");
        let request = ToolApproval {
            id: gen_id("approval"),
            task_id: self.task_id.into(),
            run_id: self.run_id.into(),
            role_name: self.role.name.clone(),
            cwd: self.cwd.into(),
            can_allow_once: allow_once.is_some()
                && (!tool.title.is_empty() || !tool.details.is_empty()),
            title: if tool.title.is_empty() {
                "Antigravity 工具操作".into()
            } else {
                tool.title
            },
            details: tool.details,
        };
        let decision = self.store.wait_for_approval(request.clone())?;
        stream_progress(events, event, "等待制片人确认工具操作");
        events.tool_approval(Some(&request));
        let allowed = decision.await.map_err(|_| "该项工具审批已结束")?;
        events.tool_approval(None);
        stream_progress(
            events,
            event,
            if allowed {
                "已允许本次工具操作"
            } else {
                "已拒绝本次工具操作"
            },
        );
        Ok((
            allowed,
            permission_outcome(if allowed { allow_once } else { reject }),
        ))
    }

    async fn acp_turn(
        &self,
        rpc: &mut Rpc,
        events: &impl Events,
        event: &mut StreamEventPayload,
        prompt: &str,
        m: &mut ChatMessage,
    ) -> Result<(), String> {
        let session = tokio::time::timeout(Duration::from_secs(45), self.connect_acp(rpc))
            .await
            .map_err(|_| "Antigravity 会话初始化超时。请在「引擎与本机工具」检查连接。")??;
        event.cli_session_id.clone_from(&session);
        m.cli_session_id.clone_from(&session);
        stream_progress(events, event, "Antigravity 会话已连接");
        let id = rpc
            .request(
                "session/prompt",
                json!({
                    "sessionId": session, "prompt":[{"type":"text","text":prompt}]
                }),
            )
            .await?;
        let mut tools = HashMap::<String, ToolInfo>::new();
        let mut rejected = false;
        loop {
            let packet = rpc.next().await?;
            let params = &packet["params"];
            let same_session = params["sessionId"].as_str() == Some(session.as_str());
            match packet["method"].as_str() {
                Some("session/update") if same_session => {
                    let update = &params["update"];
                    match update["sessionUpdate"].as_str() {
                        Some("agent_message_chunk") if update["content"]["type"] == "text" => {
                            if let Some(text) = update["content"]["text"].as_str() {
                                m.content.push_str(text);
                                event.status = "delta".into();
                                event.text = text.into();
                                events.stream(event);
                            }
                        }
                        Some("tool_call" | "tool_call_update") => {
                            let status = update["status"].as_str();
                            if let Some(tool_id) = update["toolCallId"].as_str() {
                                if matches!(status, Some("completed" | "failed")) {
                                    tools.remove(tool_id);
                                } else {
                                    tools.entry(tool_id.into()).or_default().update(update);
                                }
                            }
                            let label = match status {
                                Some("in_progress") => "工具运行中",
                                Some("completed") => "工具已结束",
                                Some("failed") => "工具报错",
                                _ => continue,
                            };
                            stream_progress(events, event, label);
                        }
                        _ => (),
                    }
                }
                Some("session/request_permission") if same_session => {
                    let tool = &params["toolCall"];
                    let mut detail = tool["toolCallId"]
                        .as_str()
                        .and_then(|id| tools.remove(id))
                        .unwrap_or_default();
                    detail.update(tool);
                    if let Some(request_id) = packet.get("id") {
                        let (allowed, outcome) =
                            self.approve_acp(events, event, params, detail).await?;
                        rejected |= !allowed;
                        rpc.answer(request_id, outcome).await?;
                    }
                }
                Some(_) => rpc.reject_unsupported(&packet).await?,
                None if packet["id"].as_u64() == Some(id) => {
                    let result = Rpc::result(packet, "session/prompt")?;
                    let usage = &result["usage"];
                    m.tokens_used = usage["totalTokens"].as_u64().unwrap_or_else(|| {
                        usage["inputTokens"]
                            .as_u64()
                            .unwrap_or(0)
                            .saturating_add(usage["outputTokens"].as_u64().unwrap_or(0))
                    });
                    let reason = result["stopReason"].as_str().unwrap_or_default();
                    if rejected && (reason != "end_turn" || m.content.trim().is_empty()) {
                        m.execution.as_mut().unwrap().status = "cancelled".into();
                        return Err("工具操作已拒绝，Antigravity 结束了本轮。".into());
                    }
                    if reason != "end_turn" {
                        return Err(format!("Antigravity 结束了本轮回复（{reason}）。"));
                    }
                    if m.content.trim().is_empty() {
                        return Err("Antigravity 已结束本轮，但没有返回可显示的回复。".into());
                    }
                    return Ok(());
                }
                None => (),
            }
        }
    }

    pub(super) async fn run_acp(
        &self,
        binary: &Path,
        events: &impl Events,
        stop: &mut watch::Receiver<bool>,
        prompt: &str,
        m: &mut ChatMessage,
    ) -> Result<(), String> {
        m.command_line = "agy acp --stdio".into();
        let mut cmd = engines::command(binary);
        cmd.args(["acp", "--stdio"])
            .current_dir(self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.as_std_mut().process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|error| format!("无法启动 Antigravity 审批会话。{error}"))?;
        let pid = child.id().ok_or("未获取 Antigravity 进程号")? as i32;
        let mut rpc = Rpc {
            input: child.stdin.take().ok_or("缺少 Antigravity 请求流")?,
            output: BufReader::new(child.stdout.take().ok_or("缺少 Antigravity 回复流")?).lines(),
            next_id: 1,
        };
        let stderr = child.stderr.take().ok_or("缺少 Antigravity 诊断流")?;
        let mut diagnostics = tokio::spawn(read_diagnostics(stderr));
        let mut event = self.start_stream(events, m);
        let outcome = tokio::select! {
            biased;
            _ = stop.wait_for(|flag| *flag) => Err("本轮已取消，后续角色已停止".into()),
            result = self.acp_turn(&mut rpc, events, &mut event, prompt, m) => result,
        };
        self.store.clear_tool_approval(self.run_id);
        events.tool_approval(None);
        drop(rpc);
        let status = match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
            Ok(result) => result.ok(),
            Err(_) => {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
                let _ = child.start_kill();
                child.wait().await.ok()
            }
        };
        m.execution.as_mut().unwrap().exit_code = status.and_then(|status| status.code());
        let diagnostic = match tokio::time::timeout(Duration::from_secs(1), &mut diagnostics).await
        {
            Ok(Ok(Ok(text))) => text,
            _ => {
                diagnostics.abort();
                String::new()
            }
        };
        if *stop.borrow() || m.execution.as_ref().unwrap().status == "cancelled" {
            return outcome;
        }
        outcome.map_err(|error| {
            engines::failure("agy", &format!("{error}\n{diagnostic}"))
                .map_or(error, |problem| problem.detail)
        })
    }
}

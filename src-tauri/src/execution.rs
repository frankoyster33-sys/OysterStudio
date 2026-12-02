use super::*;
use std::os::unix::process::CommandExt;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{oneshot, watch};

#[path = "antigravity.rs"]
mod antigravity;

pub(super) trait Events {
    fn stream(&self, event: &StreamEventPayload);
    fn task(&self, task: &StudioTask);
    fn interactive_approvals(&self) -> bool { false }
    fn tool_approval(&self, _request: Option<&ToolApproval>) {}
}
impl Events for AppHandle {
    fn stream(&self, event: &StreamEventPayload) {
        let _ = self.emit("agent-stream", event);
    }
    fn task(&self, task: &StudioTask) {
        let _ = self.emit("task-updated", task);
    }
    fn interactive_approvals(&self) -> bool { true }
    fn tool_approval(&self, request: Option<&ToolApproval>) {
        let _ = self.emit("tool-approval", request);
    }
}

#[derive(Clone, Serialize)]
pub(super) struct ToolApproval {
    pub(super) id: String,
    pub(super) task_id: String,
    pub(super) run_id: String,
    role_name: String,
    cwd: PathBuf,
    title: String,
    details: String,
    can_allow_once: bool,
}

struct PendingApproval {
    request: ToolApproval,
    answer: oneshot::Sender<bool>,
}

pub(super) struct ActiveTurn {
    pub(super) id: String,
    pub(super) task_id: String,
    stop: watch::Sender<bool>,
    pending_approval: Option<PendingApproval>,
}
impl ActiveTurn {
    pub(super) fn approval(&self) -> Option<ToolApproval> {
        self.pending_approval.as_ref().map(|pending| pending.request.clone())
    }
}
struct TurnGuard<'a> {
    store: &'a SharedStore,
    id: String,
}
impl Drop for TurnGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.store.active.lock() {
            if active.as_ref().is_some_and(|a| a.id == self.id) {
                *active = None;
            }
        }
    }
}
impl SharedStore {
    fn begin(
        &self,
        task_id: &str,
        id: &str,
    ) -> Result<(TurnGuard<'_>, watch::Receiver<bool>), String> {
        let mut active = self.active.lock().map_err(|e| e.to_string())?;
        if active.is_some() || self.exit_when_idle.load(Ordering::SeqCst) {
            return Err("已有一轮派单执行中，请等待本轮结束".into());
        }
        let (stop, receiver) = watch::channel(false);
        *active = Some(ActiveTurn {
            id: id.into(),
            task_id: task_id.into(),
            stop,
            pending_approval: None,
        });
        Ok((
            TurnGuard {
                store: self,
                id: id.into(),
            },
            receiver,
        ))
    }

    pub(super) fn cancel(&self, task: &str, id: &str) -> Result<(), String> {
        let active = self.active.lock().map_err(|e| e.to_string())?;
        let turn = active
            .as_ref()
            .filter(|a| a.task_id == task && a.id == id)
            .ok_or("这轮任务已经结束，或已切换到其他场次")?;
        turn.stop.send_replace(true);
        Ok(())
    }

    fn wait_for_approval(&self, request: ToolApproval) -> Result<oneshot::Receiver<bool>, String> {
        let (answer, decision) = oneshot::channel();
        let mut active = self.active.lock().map_err(|error| error.to_string())?;
        let turn = active.as_mut()
            .filter(|turn| turn.id == request.run_id && turn.task_id == request.task_id)
            .ok_or("派单已结束")?;
        if *turn.stop.borrow() || turn.pending_approval.is_some() {
            return Err("当前无法接收工具审批".into());
        }
        turn.pending_approval = Some(PendingApproval { request, answer });
        Ok(decision)
    }

    pub(super) fn answer_tool_approval(
        &self, task: &str, run: &str, approval: &str, allow: bool,
    ) -> Result<(), String> {
        let mut active = self.active.lock().map_err(|error| error.to_string())?;
        let turn = active.as_mut()
            .filter(|turn| turn.id == run && turn.task_id == task && !*turn.stop.borrow())
            .ok_or("派单已结束")?;
        let pending = turn.pending_approval.as_ref()
            .filter(|pending| pending.request.id == approval)
            .ok_or("该项工具审批已结束")?;
        if allow && !pending.request.can_allow_once {
            return Err("引擎未提供单次允许选项".into());
        }
        turn.pending_approval.take().unwrap().answer.send(allow)
            .map_err(|_| "该项工具审批已结束".into())
    }

    fn clear_tool_approval(&self, run: &str) {
        if let Ok(mut active) = self.active.lock() {
            if let Some(turn) = active.as_mut().filter(|turn| turn.id == run) {
                turn.pending_approval = None;
            }
        }
    }
    pub(super) fn stop_for_exit(&self) -> bool {
        let Ok(active) = self.active.lock() else {
            return false;
        };
        if let Some(turn) = active.as_ref() {
            self.exit_when_idle.store(true, Ordering::SeqCst);
            turn.stop.send_replace(true);
            return true;
        }
        false
    }

    pub(super) fn take_exit_if_idle(&self) -> bool {
        self.active.lock().is_ok_and(|active| {
            active.is_none() && self.exit_when_idle.swap(false, Ordering::SeqCst)
        })
    }

    pub(super) fn ensure_idle(&self, task: &str) -> Result<(), String> {
        let active = self.active.lock().map_err(|e| e.to_string())?;
        if active.as_ref().is_some_and(|a| a.task_id == task) {
            Err("请先停止当前场次，等待执行结束后重试".into())
        } else {
            Ok(())
        }
    }
}

/// Return the model and the independent effort flag actually sent to the CLI.
fn model_flags(role: &RoleConfig) -> (&str, &str) {
    let model = role.model.trim();
    let effort = role.effort.trim();
    if role.engine != "agy" || effort.is_empty() {
        return (model, effort);
    }
    if matches!(
        model,
        "gemini-pro-orchestrator"
            | "gemini-pro-orchestrator-neon"
            | "gemini-pro-orchestrator-argon"
    ) {
        return (model, "");
    }
    if let Some((family, tier)) = model.rsplit_once('-') {
        // These AGY families publish exact variant IDs as well as a family alias.
        if matches!(
            family,
            "gemini-4-neon"
                | "gemini-4-carbon"
                | "gemini-4-hydrogen"
                | "claude-opus-5-5"
                | "claude-sonnet-5-5"
        ) && matches!(tier, "low" | "medium" | "high" | "xhigh" | "max")
        {
            return if tier == effort {
                (model, "")
            } else {
                (family, effort)
            };
        }
    }
    (model, effort)
}

fn agy_manual_mode(role: &RoleConfig) -> &'static str {
    if role.read_only { "plan" } else { "accept-edits" }
}

pub(super) fn options(role: &RoleConfig, session: Option<&str>, auto: bool) -> Vec<String> {
    let (model, effort) = model_flags(role);
    let mut a = Vec::new();
    if role.engine == "codex" {
        a.push("exec".into());
        if role.read_only {
            a.extend(["-s".into(), "read-only".into()]);
        } else if auto {
            a.push("--dangerously-bypass-approvals-and-sandbox".into());
        } else {
            a.extend(["-s".into(), "workspace-write".into()]);
        }
        if let Some(id) = session {
            a.extend(["resume".into(), id.into()]);
        }
        a.extend([
            "--json".into(),
            "--skip-git-repo-check".into(),
            "-c".into(),
            r#"plugins."chrome@openai-bundled".enabled=false"#.into(),
            "-c".into(),
            r#"plugins."browser@openai-bundled".enabled=false"#.into(),
            "-c".into(),
            r#"plugins."browser-use@openai-bundled".enabled=false"#.into(),
        ]);
        if !model.is_empty() {
            a.extend(["-m".into(), model.into()]);
        }
        if !effort.is_empty() {
            a.extend([
                "-c".into(),
                format!("model_reasoning_effort={}", serde_json::json!(effort)),
            ]);
        }
    } else {
        a.extend(["--output-format".into(), "stream-json".into()]);
        if let Some(id) = session {
            a.extend(["--conversation".into(), id.into()]);
        }
        if !model.is_empty() {
            a.extend(["--model".into(), model.into()]);
        }
        if !effort.is_empty() {
            a.extend(["--effort".into(), effort.into()]);
        }
        if auto {
            a.push("--dangerously-skip-permissions".into());
        } else {
            a.extend(["--mode".into(), agy_manual_mode(role).into()]);
        }
        a.push("-p".into());
    }
    a
}

pub(super) fn session_for<'a>(
    task: &'a StudioTask,
    role: &RoleConfig,
    cwd: &Path,
) -> Option<&'a str> {
    let sid = task.role_sessions.get(&role.id)?;
    task.messages
        .iter()
        .rev()
        .find(|m| {
            m.role_id == role.id
                && m.engine == role.engine
                && m.cli_session_id == *sid
                && !m.is_rehearsal
                && m.execution
                    .as_ref()
                    .is_some_and(|e| e.cwd == cwd && e.status == "completed")
        })
        .map(|_| sid.as_str())
}

async fn read_diagnostics(mut reader: impl AsyncRead + Unpin) -> std::io::Result<String> {
    let mut tail = std::collections::VecDeque::new();
    let mut buf = [0u8; 2048];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        tail.extend(&buf[..n]);
        if tail.len() > 16384 {
            tail.drain(..tail.len() - 16384);
        }
    }
    Ok(String::from_utf8_lossy(tail.make_contiguous())
        .trim()
        .to_owned())
}

struct Step<'a> {
    store: &'a SharedStore,
    run_id: &'a str,
    task_id: &'a str,
    role: &'a RoleConfig,
    tools: &'a local_tools::TurnTools,
    settings: &'a CliSettings,
    cwd: &'a Path,
    session: Option<&'a str>,
    auto: bool,
    rehearsal: bool,
}

impl Step<'_> {
    fn start_stream(&self, events: &impl Events, m: &ChatMessage) -> StreamEventPayload {
        let execution = m.execution.as_ref().unwrap();
        let event = StreamEventPayload {
            task_id: self.task_id.into(),
            started_at: m.created_at,
            message_id: m.id.clone(),
            role_id: m.role_id.clone(),
            role_name: m.role_name.clone(),
            engine: m.engine.clone(),
            avatar: m.avatar.clone(),
            status: "start".into(),
            text: String::new(),
            command_line: m.command_line.clone(),
            cli_session_id: self.session.unwrap_or_default().into(),
            is_rehearsal: false,
            model: execution.model.clone(),
            effort: execution.effort.clone(),
        };
        events.stream(&event);
        event
    }

    async fn execute(
        &self,
        events: &impl Events,
        stop: &mut watch::Receiver<bool>,
        prompt: String,
    ) -> ChatMessage {
        let started = Instant::now();
        let role = self.role;
        let mut args = options(role, self.session, self.auto);
        args.splice(0..0, local_tools::qa_mcp_options(role));
        args.splice(0..0, self.tools.mcp_options(role, self.run_id));
        let preview = format!("{} {} <prompt>", role.engine, args.join(" "));
        let (model, effort) = model_flags(role);
        let mut message = ChatMessage {
            id: gen_id("msg"),
            sender_type: "agent".into(),
            role_id: role.id.clone(),
            role_name: role.name.clone(),
            engine: role.engine.clone(),
            avatar: role.avatar.clone(),
            command_line: preview,
            created_at: now_secs(),
            execution: Some(ExecutionInfo {
                run_id: self.run_id.into(),
                status: "completed".into(),
                model: model.into(),
                effort: effort.into(),
                cwd: self.cwd.into(),
                exit_code: None,
                detail: String::new(),
            }),
            ..Default::default()
        };
        let outcome = self.run(events, stop, &args, &prompt, &mut message).await;
        let meta = message.execution.as_mut().unwrap();
        if let Err(reason) = outcome {
            meta.status = if *stop.borrow() || meta.status == "cancelled" {
                "cancelled"
            } else {
                "failed"
            }
            .into();
            meta.detail = reason;
        } else if message.is_rehearsal {
            meta.status = "rehearsal".into();
        }
        message.duration_ms = started.elapsed().as_millis() as u64;
        message
    }

    async fn run(
        &self,
        events: &impl Events,
        stop: &mut watch::Receiver<bool>,
        args: &[String],
        prompt: &str,
        m: &mut ChatMessage,
    ) -> Result<(), String> {
        if *stop.borrow() {
            return Err("本轮已取消，后续角色已停止".into());
        }
        let role = self.role;
        let custom = if role.engine == "codex" {
            &self.settings.codex_path
        } else {
            &self.settings.agy_path
        };
        let Some(bin) = resolve_binary(&role.engine, custom) else {
            if self.rehearsal {
                m.is_rehearsal = true;
                m.content = format!("排练预览\n{}", m.command_line);
                return Ok(());
            }
            return Err(format!(
                "找不到可执行的 {}。请在「引擎与本机工具」检查路径；清空路径后保存可恢复自动识别。",
                role.engine,
            ));
        };
        if role.engine == "agy" {
            let problem = tokio::select! {
                biased;
                _ = stop.wait_for(|flag| *flag) => return Err("本轮已取消".into()),
                result = engines::agy_proxy_problem() => result,
            };
            if let Some(problem) = problem {
                return Err(problem.detail);
            }
        }
        let prompt = if role.skill_path.trim().is_empty() {
            prompt.to_owned()
        } else {
            format!("【角色技能】请读取并遵循 {}\n\n{prompt}", role.skill_path)
        };
        if role.engine == "agy" && !self.auto && events.interactive_approvals() {
            let supported = tokio::select! {
                biased;
                _ = stop.wait_for(|flag| *flag) => return Err("本轮已取消".into()),
                result = antigravity::supports_acp(&bin) => result,
            };
            if supported {
                return self.run_acp(&bin, events, stop, &prompt, m).await;
            }
        }
        let mut cmd = engines::command(&bin);
        cmd.args(args)
            .arg(prompt)
            .current_dir(self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.as_std_mut().process_group(0);
        let mut child = cmd.spawn().map_err(|error| {
            format!(
                "{} 无法启动（{}）。请在「引擎与本机工具」重新检测。{error}",
                role.engine,
                bin.display()
            )
        })?;
        let pid = child.id().ok_or("未获取本轮 CLI 进程号")? as i32;
        let mut lines = BufReader::new(child.stdout.take().ok_or("缺少 CLI 输出流")?).lines();
        let stderr = child.stderr.take().ok_or("缺少 CLI 诊断流")?;
        let mut ev = self.start_stream(events, m);
        ev.status = "delta".into();
        let mut protocol_error = None;
        let read_stdout = async {
            let mut plain = String::new();
            let mut last_progress = String::new();
            while let Some(line) = lines.next_line().await? {
                let parsed_value = serde_json::from_str::<Value>(&line).ok().filter(|v| {
                    v.is_object()
                        && [
                            "event",
                            "type",
                            "result",
                            "response",
                            "delta",
                            "message",
                            "is_error",
                            "conversation_id",
                            "thread_id",
                        ]
                        .iter()
                        .any(|k| v.get(*k).is_some())
                });
                let Some(value) = parsed_value else {
                    if !line.trim().is_empty() {
                        if !plain.is_empty() {
                            plain.push('\n');
                        }
                        plain.push_str(&line);
                    }
                    continue;
                };
                let parsed = protocol::parse(&role.engine, &value);
                if let Some(sid) = parsed.session.filter(|s| !s.is_empty()) {
                    ev.cli_session_id = sid;
                }
                if parsed.tokens > 0 {
                    m.tokens_used = parsed.tokens;
                }
                if let Some(err) = parsed.error {
                    protocol_error = Some(err);
                }
                if let Some(progress) = parsed.progress.filter(|p| p != &last_progress) {
                    last_progress = progress;
                    ev.status = "progress".into();
                    ev.text.clone_from(&last_progress);
                    events.stream(&ev);
                }
                let Some(update) = parsed.text else {
                    continue;
                };
                if let protocol::Text::AssistantBlock(text) = &update {
                    if !text.trim().is_empty() {
                        m.final_reply = Some(text.clone());
                    }
                }
                ev.status = "delta".into();
                match update {
                    protocol::Text::Delta(delta) => {
                        ev.text = delta;
                        m.content.push_str(&ev.text);
                    }
                    protocol::Text::CommandLog(text) => {
                        if text.is_empty() || m.content.ends_with(&text) {
                            continue;
                        }
                        let start = m.content.len();
                        if !m.content.is_empty() {
                            m.content.push('\n');
                        }
                        m.content.push_str(&text);
                        ev.status = "cmd_log".into();
                        ev.text = m.content[start..].into();
                    }
                    protocol::Text::Block(text) | protocol::Text::AssistantBlock(text) => {
                        if text.is_empty() || m.content.ends_with(&text) {
                            continue;
                        }
                        let start = m.content.len();
                        if !m.content.is_empty() {
                            m.content.push('\n');
                        }
                        m.content.push_str(&text);
                        ev.text = m.content[start..].into();
                    }
                    protocol::Text::Final(text) => {
                        if text.is_empty() || m.content == text {
                            continue;
                        }
                        m.content = text;
                        ev.text = m.content.clone();
                        ev.status = "snapshot".into();
                    }
                }
                events.stream(&ev);
            }
            if m.content.is_empty() {
                m.content = plain;
            }
            if m.final_reply.as_deref() == Some(m.content.as_str()) {
                m.final_reply = None;
            }
            Ok::<(), std::io::Error>(())
        };
        let finished = tokio::select! {
            biased;
            _ = stop.wait_for(|flag| *flag) => None,
            result = async {
                let (_, stderr) = tokio::try_join!(read_stdout, read_diagnostics(stderr))?;
                Ok::<_, std::io::Error>((child.wait().await?, stderr))
            } => Some(result),
        };
        let (status, diagnostic) = match finished {
            Some(Ok(result)) => result,
            abnormal => {
                // Only the foreground process group created for this invocation is cancelled.
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Err(match abnormal {
                    Some(Err(e)) => format!("读取 CLI 失败：{e}"),
                    _ => "本轮已取消，后续角色已停止".into(),
                });
            }
        };
        m.execution.as_mut().unwrap().exit_code = status.code();
        m.cli_session_id = ev.cli_session_id;
        if !status.success() || protocol_error.is_some() {
            let reason = protocol_error
                .filter(|v| !v.is_empty())
                .unwrap_or(diagnostic);
            if let Some(problem) = engines::failure(&role.engine, &reason) {
                return Err(problem.detail);
            }
            return Err(if status.success() {
                reason
            } else {
                format!("{} 执行失败（{}）\n{}", role.engine, status, reason)
            });
        }
        if m.content.trim().is_empty() {
            return Err("进程已结束，但没有收到可识别的角色回复，请检查引擎输出格式".into());
        }
        Ok(())
    }
}

fn review_role(id: &str) -> bool {
    matches!(id, "bulldog_rev" | "opus_arbiter")
}

fn handoff_answer(message: &ChatMessage) -> String {
    let answer = message.final_reply.as_deref().unwrap_or(&message.content);
    if review_role(&message.role_id) || answer.chars().count() <= 1200 {
        return answer.to_owned();
    }
    let head: String = answer.chars().take(900).collect();
    let tail: String = answer.chars().rev().take(300).collect();
    format!("{head}\n…\n{}", tail.chars().rev().collect::<String>())
}

fn selected_roles(
    data: &PersistedData,
    task: &StudioTask,
    text: &str,
    mentions: Vec<String>,
) -> Result<Vec<RoleConfig>, String> {
    let mut roles: Vec<RoleConfig> = Vec::new();
    for id in mentions {
        if let Some(r) = data.roles.iter().find(|r| r.id == id) {
            if r.user_only && !text.contains(&format!("@{}", r.name)) {
                continue;
            }
            if !roles.iter().any(|a| a.id == id) {
                roles.push(r.clone());
            }
        }
    }
    if roles.is_empty() {
        roles.push(data.lead(&task.lead_role_id)?.clone());
    } else if roles.len() >= 2
        && (text.contains('你') || text.contains("合并") || text.contains("汇总"))
    {
        if let Ok(lead) = data.lead(&task.lead_role_id) {
            if !roles.iter().any(|r| r.id == lead.id) {
                roles.push(lead.clone());
            }
        }
    }
    Ok(roles)
}

pub(super) async fn dispatch(
    events: &impl Events,
    store: &SharedStore,
    task_id: String,
    user_text: String,
    mentions: Vec<String>,
    run_id: Option<String>,
    tools: local_tools::ToolSelection,
) -> Result<StudioTask, String> {
    let text = user_text.trim();
    if text.is_empty() {
        return Err("请输入派单内容".into());
    }
    let run_id = match run_id {
        Some(id) => uuid::Uuid::parse_str(&id)
            .map_err(|_| "无效的派单编号")?
            .to_string(),
        None => uuid::Uuid::new_v4().to_string(),
    };
    let (_guard, mut stop) = store.begin(&task_id, &run_id)?;
    let snapshot = store.task(&task_id)?;
    let request_id = format!("request-{run_id}");
    if snapshot.messages.iter().any(|m| m.id == request_id) {
        return Ok(snapshot);
    }
    let cwd = workspace::effective_directory(&snapshot).await?;
    let (roles, all_roles, lead_role, settings, mut turn_tools, mut task) = store.update(|d| {
        let roles = selected_roles(d, &snapshot, text, mentions)?;
        let turn_tools = tools.resolve(&roles)?;
        let all_roles = d.roles.clone();
        let lead_role = d.lead(&snapshot.lead_role_id)?.clone();
        let settings = d.cli_settings.clone();
        let t = d.task_mut(&task_id)?;
        t.finish_interrupted();
        if t.messages.len() <= 1 && t.title.starts_with("未命名") {
            t.title = text.chars().take(20).collect();
        }
        t.messages.push(ChatMessage {
            id: request_id,
            sender_type: "user".into(),
            role_id: "user".into(),
            role_name: "制片人（你）".into(),
            content: text.into(),
            tools: (!tools.is_empty()).then_some(tools),
            created_at: now_secs(),
            ..Default::default()
        });
        t.pending_run = Some(run_id.clone());
        t.updated_at = now_secs();
        Ok((roles, all_roles, lead_role, settings, turn_tools, t.clone()))
    })?;
    events.task(&task);
    turn_tools.check_desktop_permission().await;

    let shared_skills = skills::scan_catalog(&settings.shared_skills_dir);

    let mut current_wave: Vec<swarm::WaveStep> = roles
        .into_iter()
        .map(|role| swarm::WaveStep {
            role,
            order_task: None,
            assigned_skills: Vec::new(),
            tools,
        })
        .collect();

    let mut handoff: Vec<String> = Vec::new();
    let mut executed_role_ids: Vec<String> = Vec::new();
    let mut prior_writable_ids: Vec<String> = Vec::new();
    let mut total_steps: usize = 0;
    let mut repair_rounds_in_phase: usize = 0;
    let mut review_count_in_phase: usize = 0;

    'waves: for wave_idx in 0..swarm::MAX_SWARM_WAVES {
        let mut wave_messages: Vec<ChatMessage> = Vec::new();

        for (index, item) in current_wave.iter().enumerate() {
            let role = &item.role;
            let mut dynamic_tools;
            let active_tools = if wave_idx == 0 {
                &turn_tools
            } else {
                dynamic_tools = item.tools.resolve_soft(role);
                dynamic_tools.check_desktop_permission().await;
                &dynamic_tools
            };

            let session = session_for(&task, role, &cwd);
            let mut prompt = String::new();
            if session.is_none() {
                prompt.push_str(&format!("【角色设定】{}\n\n", role.system_prompt));
                if let Some(previous) = task.messages.iter().rev().find(|m| {
                    m.role_id == role.id
                        && m.engine != role.engine
                        && m.execution
                            .as_ref()
                            .is_some_and(|e| e.cwd == cwd && e.status == "completed")
                }) {
                    let summary = handoff_answer(previous);
                    prompt.push_str(&format!("【同一项目上一引擎的交接记录】\n{summary}\n\n"));
                }
            }
            if !item.assigned_skills.is_empty() {
                let resolved = skills::resolve_assigned_skills(
                    &shared_skills,
                    &item.assigned_skills,
                    &role.skill_path,
                );
                prompt.push_str(&skills::specialist_skills_prompt(&resolved));
            }
            if role.read_only {
                prompt.push_str("【只读岗位边界】严禁创建、修改或删除工作区文件；请将完整分析、方案或审查报告直接输出在最终回复正文（以简明结论与表格为主，勿大段贴整份源码）。\n\n");
            } else if snapshot.swarm_mode && role.id != lead_role.id {
                prompt.push_str(swarm::specialist_dod_prompt());
            }
            if role.engine == "agy" && !snapshot.auto_approve {
                prompt.push_str("【Antigravity 工具使用】查找、搜索和读取工作区资料时，优先使用内置文件工具。资料足够时，请直接用正文回答可行性与规划问题。需要确认的工具操作以本轮授权结果为准。\n\n");
            }
            prompt.push_str(&local_tools::browser_qa_instructions(role));
            prompt.push_str(&active_tools.instructions(role, &run_id));
            prompt.push_str(&format!("【用户原始指令】\n{text}\n"));
            if let Some(order_task) = &item.order_task {
                prompt.push_str(&format!("\n【本轮导演派发给你的专属工单】\n{order_task}\n"));
            }
            if !handoff.is_empty() {
                let recent = if handoff.len() > 8 {
                    &handoff[handoff.len() - 8..]
                } else {
                    &handoff[..]
                };
                prompt.push_str(&format!("\n【本轮前序卡司产出】\n{}", recent.join("\n\n")));
                if executed_role_ids.iter().any(|rid| review_role(rid)) {
                    prompt.push_str("\n【审查交接】汇总时请如实引用前序审查结论和待处理问题。若复核意见不同，请列出针对同一问题的修复或复测证据，并明确说明分歧。\n");
                }
            }
            if snapshot.swarm_mode {
                if role.id == lead_role.id {
                    let unfixed_in_wave = wave_messages.iter().rev().find_map(|m| {
                        review_role(&m.role_id).then(|| {
                            let body = m.final_reply.as_deref().unwrap_or(&m.content);
                            matches!(
                                swarm::review_verdict(body, &all_roles),
                                swarm::ReviewVerdict::NeedsFix(_)
                            )
                        })
                    }) == Some(true);
                    prompt.push_str(&swarm::director_protocol_prompt(
                        &all_roles,
                        &shared_skills,
                        wave_idx,
                        unfixed_in_wave,
                    ));
                } else if role.id == "bulldog_rev" {
                    review_count_in_phase += 1;
                    prompt.push_str(&swarm::reviewer_protocol_prompt(review_count_in_phase));
                }
            }

            let step = Step {
                store,
                run_id: &run_id,
                task_id: &task_id,
                role,
                tools: active_tools,
                settings: &settings,
                cwd: &cwd,
                session,
                auto: snapshot.auto_approve,
                rehearsal: snapshot.rehearsal_fallback,
            };
            let msg = step.execute(events, &mut stop, prompt).await;
            total_steps += 1;
            let status = msg.execution.as_ref().unwrap().status.clone();
            let complete = status == "completed" && !msg.is_rehearsal;
            let wave_tail = index + 1 == current_wave.len();

            if complete {
                handoff.push(format!(
                    "@{} ({})\n{}",
                    role.name,
                    role.engine,
                    handoff_answer(&msg)
                ));
                executed_role_ids.push(role.id.clone());
                if !role.read_only && role.id != lead_role.id && !prior_writable_ids.contains(&role.id) {
                    prior_writable_ids.push(role.id.clone());
                }
            }
            wave_messages.push(msg.clone());

            let mut planned_next: Option<(String, Vec<swarm::WaveStep>)> = None;
            let mut limit_notice: Option<String> = None;
            if complete && wave_tail && snapshot.swarm_mode {
                if let Some((title, is_repair, next_steps)) = swarm::plan_next_wave(
                    &all_roles,
                    &lead_role,
                    &wave_messages,
                    &prior_writable_ids,
                ) {
                    if is_repair && repair_rounds_in_phase >= swarm::MAX_REPAIR_ROUNDS_PER_PHASE {
                        limit_notice = Some(format!(
                            "⏸️ 本阶段已完成 {} 轮自动返修闭环，为避免因细微建议死循环消耗 Token 已暂停自动返工。请制片人查看最新审查结论决定是否直接推进下一阶段或微调。",
                            swarm::MAX_REPAIR_ROUNDS_PER_PHASE
                        ));
                    } else if wave_idx + 1 < swarm::MAX_SWARM_WAVES
                        && total_steps < swarm::MAX_TOTAL_STEPS
                    {
                        if is_repair {
                            repair_rounds_in_phase += 1;
                        } else {
                            repair_rounds_in_phase = 0;
                            review_count_in_phase = 0;
                        }
                        planned_next = Some((title, next_steps));
                    } else {
                        limit_notice = Some(format!(
                            "已达到单轮 Swarm 自动调度安全上限（{} 轮 / {} 步），暂停自动继续，请检视当前进展后确认下一步。",
                            swarm::MAX_SWARM_WAVES,
                            swarm::MAX_TOTAL_STEPS
                        ));
                    }
                }
            }

            let finish_turn = !complete || (wave_tail && planned_next.is_none());
            let notice_msg = if let Some((ref title, ref next_steps)) = planned_next {
                let chain = next_steps
                    .iter()
                    .map(|s| format!("@{}", s.role.name))
                    .collect::<Vec<_>>()
                    .join(" → ");
                Some(ChatMessage::notice(format!(
                    "🎬 Swarm 自动派单 · {title}：{chain}"
                )))
            } else {
                limit_notice.map(ChatMessage::notice)
            };

            task = store.update(|d| {
                let same_engine = d
                    .roles
                    .iter()
                    .any(|r| r.id == role.id && r.engine == role.engine);
                let t = d.task_mut(&task_id)?;
                if complete && same_engine && !msg.cli_session_id.is_empty() {
                    t.role_sessions
                        .insert(role.id.clone(), msg.cli_session_id.clone());
                }
                if !msg.is_rehearsal {
                    t.total_tokens = t.total_tokens.saturating_add(msg.tokens_used);
                }
                t.messages.push(msg);
                if let Some(notice) = notice_msg {
                    t.messages.push(notice);
                }
                t.updated_at = now_secs();
                if finish_turn {
                    t.pending_run = None;
                }
                Ok(t.clone())
            })?;
            events.task(&task);

            if !complete {
                break 'waves;
            }
            if wave_tail {
                if let Some((_, next_steps)) = planned_next {
                    current_wave = next_steps;
                    continue 'waves;
                }
                break 'waves;
            }
        }
    }
    Ok(task)
}

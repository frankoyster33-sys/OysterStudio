use serde_json::Value;

pub(super) enum Text {
    Delta(String),
    Block(String),
    CommandLog(String),
    AssistantBlock(String),
    Final(String),
}

#[derive(Default)]
pub(super) struct Event {
    pub text: Option<Text>,
    pub progress: Option<String>,
    pub session: Option<String>,
    pub tokens: u64,
    pub error: Option<String>,
}

fn agy_step_progress(step: &Value) -> Option<String> {
    let kind = step["step_type"].as_str()?;
    let state = step["state"].as_str()?;
    let label = match (kind, state) {
        ("user_input", "DONE") => "已接收任务".into(),
        ("agent_response", "ACTIVE") => "正在生成回复".into(),
        ("agent_response", "DONE") => "模型已完成本步骤".into(),
        ("tool", _) => {
            let name = step["tool_name"].as_str().unwrap_or("");
            let tool = match name {
                "view_file" | "read_file" => "读取文件",
                "list_dir" | "list_directory" => "列出目录",
                "grep_search" | "find_by_name" => "搜索工作区",
                "run_command" => "执行命令",
                "command_status" => "检查命令状态",
                "write_to_file" | "replace_file_content" | "multi_replace_file_content" => {
                    "编辑文件"
                }
                "browser_subagent" => "浏览器操作",
                s if !s.is_empty()
                    && s.len() <= 80
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c)) =>
                {
                    s
                }
                _ => "工具",
            };
            let action = match state {
                "ACTIVE" => "工具运行中",
                "DONE" => "工具已结束",
                "ERROR" | "FAILED" => "工具报错",
                "PENDING" => "等待调用工具",
                _ => return None,
            };
            format!("{action} · {tool}")
        }
        _ => return None,
    };
    Some(match step["step_index"].as_u64() {
        Some(index) => format!("步骤 {} · {label}", index.saturating_add(1)),
        None => label,
    })
}

fn read_usage(usage: &Value) -> u64 {
    usage["total_tokens"].as_u64().unwrap_or_else(|| {
        usage["input_tokens"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(usage["output_tokens"].as_u64().unwrap_or(0))
    })
}

pub(super) fn parse(engine: &str, v: &Value) -> Event {
    let kind = v["type"].as_str().unwrap_or("");
    let agy_event = v["event"].as_str().unwrap_or("");
    let mut event = Event::default();
    if matches!(kind, "turn.failed" | "error")
        || agy_event == "error"
        || v["is_error"] == true
    {
        event.error = Some(
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| v.get("error").and_then(Value::as_str))
                .or_else(|| v.get("message").and_then(Value::as_str))
                .or_else(|| v.get("result").and_then(Value::as_str))
                .unwrap_or("引擎报告执行失败")
                .into(),
        );
        return event;
    }
    if engine == "codex" {
        event.session = v["thread_id"]
            .as_str()
            .or_else(|| v.pointer("/thread/id").and_then(Value::as_str))
            .map(str::to_string);
        if kind == "item.started" {
            let item = &v["item"];
            if item["type"].as_str() == Some("command_execution") {
                if let Some(cmd) = item["command"].as_str() {
                    let preview: String = cmd
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(56)
                        .collect();
                    event.progress = Some(format!("正在执行命令 · {preview}…"));
                }
            }
        } else if kind == "item.completed" {
            let item = &v["item"];
            event.text = match item["type"].as_str() {
                Some("agent_message" | "message") => {
                    event.progress = Some("已输出阶段进展说明".into());
                    item["text"].as_str().map(|s| Text::AssistantBlock(s.into()))
                }
                Some("command_execution") => {
                    event.progress = Some("命令执行完毕，继续分析结果".into());
                    item["command"]
                        .as_str()
                        .map(|s| Text::CommandLog(format!("执行命令：{s}")))
                }
                _ => None,
            };
        }
    } else if !agy_event.is_empty() {
        match agy_event {
            "init" => {
                event.progress = Some("Antigravity 会话已连接".into());
                event.session = v["conversation_id"]
                    .as_str()
                    .or_else(|| v.pointer("/init/conversation_id").and_then(Value::as_str))
                    .map(str::to_string);
            }
            "step_update" => {
                let step = &v["step_update"];
                event.progress = agy_step_progress(step);
                event.session = step["conversation_id"]
                    .as_str()
                    .or_else(|| v["conversation_id"].as_str())
                    .map(str::to_string);
                if matches!(step["step_type"].as_str(), Some("agent_response") | None) {
                    if let Some(delta) = step["text_delta"].as_str().filter(|s| !s.is_empty()) {
                        event.text = Some(Text::Delta(delta.into()));
                    }
                }
            }
            "result" => {
                let res = &v["result"];
                event.session = res["conversation_id"]
                    .as_str()
                    .or_else(|| v["conversation_id"].as_str())
                    .map(str::to_string);
                if let Some(status) = res["status"].as_str() {
                    if !status.eq_ignore_ascii_case("SUCCESS") {
                        event.progress = Some("引擎已报告错误，等待进程退出".into());
                        event.error = Some(
                            res["error"]
                                .as_str()
                                .or_else(|| res.pointer("/error/message").and_then(Value::as_str))
                                .or_else(|| res["response"].as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("Antigravity 执行未成功")
                                .into(),
                        );
                        return event;
                    }
                    event.progress = Some("引擎已返回结果，等待进程退出".into());
                }
                let response = res["response"].as_str();
                if response.unwrap_or_default().trim().is_empty()
                    && res["denied_actions"]
                        .as_array()
                        .is_some_and(|actions| !actions.is_empty())
                {
                    event.progress = Some("工具操作需要人工审批".into());
                    event.error = Some("Antigravity 的工具操作需要人工审批。后台调用无法确认，本轮未生成完整回复。查找资料时可让角色使用内置文件工具后重试。".into());
                } else if let Some(s) = response {
                    event.text = Some(Text::Final(s.into()));
                }
                event.tokens = read_usage(&res["usage"]);
            }
            _ => {}
        }
        return event;
    } else {
        event.session = ["conversation_id", "conversationId", "session_id"]
            .iter()
            .find_map(|k| v[*k].as_str())
            .map(str::to_string);
        if v["role"] == "user" || matches!(kind, "user" | "tool_use" | "tool_result") {
            return event;
        }
        let inner = v.get("event").unwrap_or(v);
        if let Some(delta) = inner["delta"]
            .as_str()
            .or_else(|| inner.pointer("/delta/text").and_then(Value::as_str))
        {
            event.text = Some(Text::Delta(delta.into()));
        } else if let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) {
            let text = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.is_empty() {
                event.text = Some(Text::Block(text));
            }
        } else if let Some(s) = v["result"].as_str().or_else(|| v["response"].as_str()) {
            event.text = Some(Text::Final(s.into()));
        } else if let Some(s) = v["text"].as_str().or_else(|| v["content"].as_str()) {
            event.text = Some(if v["delta"] == true || kind.contains("delta") {
                Text::Delta(s.into())
            } else {
                Text::Block(s.into())
            });
        }
    }
    event.tokens = read_usage(&v["usage"]);
    event
}

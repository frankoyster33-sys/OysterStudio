use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = env::temp_dir().join(gen_id("oyster-test"));
        fs::create_dir(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }
    fn cli(&self, name: &str, body: &str) -> String {
        let p = self.0.join(name);
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        p.display().to_string()
    }
    fn store(&self) -> SharedStore {
        let store = SharedStore::open(&self.0.join("data")).unwrap();
        let cli = self.cli("echo-cli", "printf 'fixture completed\\n'");
        store
            .update(|d| {
                d.tasks[0].workspace_dir = self.0.display().to_string();
                d.cli_settings.agy_path = cli.clone();
                d.cli_settings.codex_path = cli;
                Ok(())
            })
            .unwrap();
        store
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Sink;
impl execution::Events for Sink {
    fn stream(&self, _: &StreamEventPayload) {}
    fn task(&self, _: &StudioTask) {}
}
#[derive(Default)]
struct RecordedEvents(Mutex<Vec<StreamEventPayload>>);
impl execution::Events for RecordedEvents {
    fn stream(&self, event: &StreamEventPayload) {
        self.0.lock().unwrap().push(event.clone());
    }
    fn task(&self, _: &StudioTask) {}
}

struct ApprovalEvents(tokio::sync::mpsc::UnboundedSender<execution::ToolApproval>);
impl execution::Events for ApprovalEvents {
    fn stream(&self, _: &StreamEventPayload) {}
    fn task(&self, _: &StudioTask) {}
    fn interactive_approvals(&self) -> bool { true }
    fn tool_approval(&self, request: Option<&execution::ToolApproval>) {
        if let Some(request) = request {
            let _ = self.0.send(request.clone());
        }
    }
}

#[tokio::test]
async fn agy_approval_decision_is_scoped_and_resumes_the_same_turn() {
    let temp = Temp::new();
    let store = temp.store();
    fs::write(temp.0.join("acp-fixture.py"), r#"
import json, pathlib, sys
sid = 'test-acp-session'
def emit(**message):
    print(json.dumps({'jsonrpc': '2.0', **message}), flush=True)
def result(id, **fields):
    emit(id=id, result=fields)
for line in sys.stdin:
    request = json.loads(line)
    id, method = request['id'], request['method']
    params = request['params']
    if method == 'initialize':
        result(id, protocolVersion=1)
    elif method == 'session/new':
        result(id, sessionId=sid)
    elif method == 'session/load':
        assert params['sessionId'] == sid
        result(id)
    elif method == 'session/set_model':
        assert params['modelId'] == 'gemini-4-neon-xhigh'
        result(id)
    elif method == 'session/set_mode':
        assert params['modeId'] == 'accept-edits'
        result(id)
    elif method == 'session/prompt':
        emit(method='session/update', params={'sessionId': sid, 'update': {
            'sessionUpdate': 'tool_call', 'toolCallId': 't', 'title': 'Write a test marker',
            'rawInput': {'CommandLine': 'printf approved > marker'}, 'status': 'pending',
        }})
        emit(id=99, method='session/request_permission', params={
            'sessionId': sid, 'toolCall': {'toolCallId': 't'},
            'options': [{'kind': 'allow_always', 'optionId': 'must-not-use'},
                        {'kind': 'allow_once', 'optionId': 'one'},
                        {'kind': 'reject_once', 'optionId': 'deny'}],
        })
        answer = json.loads(sys.stdin.readline())
        assert answer['id'] == 99
        choice = answer['result']['outcome']['optionId']
        assert choice in ('one', 'deny')
        if choice == 'one':
            pathlib.Path('marker').write_text('approved')
            emit(method='session/update', params={'sessionId': sid, 'update': {
                'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': choice},
            }})
        result(id, stopReason='end_turn', usage={'totalTokens': 12})
"#).unwrap();
    store.update(|d| {
        d.cli_settings.agy_path = temp.cli("acp-cli", r#"if [ "$2" = '--help' ]; then
  printf '%s\n' '--stdio'
else
  exec /usr/bin/python3 -u ./acp-fixture.py
fi"#);
        d.tasks[0].auto_approve = false;
        d.tasks[0].swarm_mode = false;
        let director = d.roles.iter_mut().find(|role| role.id == "oyster_pm").unwrap();
        director.model = "gemini-4-neon-xhigh".into();
        director.effort = "xhigh".into();
        Ok(())
    }).unwrap();
    for allow in [true, false] {
        if !allow {
            fs::remove_file(temp.0.join("marker")).unwrap();
        }
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let events = ApprovalEvents(sender);
        let scene = id(&store);
        let dispatch = execution::dispatch(
            &events, &store, scene.clone(), "test".into(), vec!["oyster_pm".into()], None,
            local_tools::ToolSelection::default(),
        );
        let decide = async {
            let request = receiver.recv().await.unwrap();
            let payload = serde_json::to_value(&request).unwrap();
            assert!(payload["details"].as_str().unwrap().contains("printf approved"));
            assert!(!temp.0.join("marker").exists());
            assert!(store.answer_tool_approval(&scene, "different-run", &request.id, true).is_err());
            store.answer_tool_approval(&scene, &request.run_id, &request.id, allow).unwrap();
            assert!(store.answer_tool_approval(&scene, &request.run_id, &request.id, true).is_err());
        };
        let (task, ()) = tokio::time::timeout(Duration::from_secs(12), async { tokio::join!(dispatch, decide) }).await.unwrap();
        let task = task.unwrap();
        let message = task.messages.last().unwrap();
        assert_eq!(message.command_line, "agy acp --stdio");
        assert_eq!(message.content, if allow { "one" } else { "" });
        let run = message.execution.as_ref().unwrap();
        assert_eq!(run.status, if allow { "completed" } else { "cancelled" });
        if !allow {
            assert!(run.detail.contains("工具操作已拒绝"));
        }
        assert_eq!(message.cli_session_id, "test-acp-session");
        assert_eq!(message.tokens_used, 12);
        assert_eq!(temp.0.join("marker").exists(), allow);
        assert!(task.pending_run.is_none());
    }
}

fn id(s: &SharedStore) -> String {
    s.data.lock().unwrap().tasks[0].id.clone()
}

#[test]
fn unusable_data_directory_opens_a_read_only_window() {
    let tmp = Temp::new();
    let blocked = tmp.0.join("not-a-directory");
    fs::write(&blocked, "original contents").unwrap();
    let store = SharedStore::open_for_app(&blocked);
    assert!(store.blocked);
    assert!(store.notice.contains("无法打开工作台记录目录"));
    assert!(store.data.lock().unwrap().tasks.is_empty());
    assert!(store.update(|_| Ok(())).is_err());
    assert_eq!(fs::read_to_string(&blocked).unwrap(), "original contents");
}

async fn dispatch(s: &SharedStore, roles: &[&str]) -> StudioTask {
    execution::dispatch(
        &Sink,
        s,
        id(s),
        "测试派单".into(),
        roles.iter().map(|s| s.to_string()).collect(),
        None,
        local_tools::ToolSelection::default(),
    )
    .await
    .unwrap()
}

fn git(p: &Path, args: &[&str]) {
    assert!(std::process::Command::new("git")
        .current_dir(p)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap()
        .status
        .success());
}
fn repo(p: &Path) {
    fs::create_dir_all(p).unwrap();
    git(p, &["init", "--template="]);
    git(
        p,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    );
}

#[test]
fn codex_permissions_precede_resume_and_effort_switch_reuses_session() {
    let mut role = default_roles()
        .into_iter()
        .find(|r| r.id == "hound_be")
        .unwrap();
    for (ro, auto, flag) in [
        (false, true, "--dangerously-bypass-approvals-and-sandbox"),
        (true, true, "read-only"),
        (false, false, "workspace-write"),
    ] {
        role.read_only = ro;
        let args = execution::options(&role, Some("session"), auto);
        assert!(
            args.iter().position(|a| a == flag).unwrap()
                < args.iter().position(|a| a == "resume").unwrap()
        );
    }
    let dir = Temp::new();
    let s = dir.store();
    let mut d = s.data.lock().unwrap().clone();
    let t = &mut d.tasks[0];
    t.role_sessions.insert(role.id.clone(), "confirmed".into());
    t.messages.push(ChatMessage {
        role_id: role.id.clone(),
        engine: "codex".into(),
        cli_session_id: "confirmed".into(),
        execution: Some(ExecutionInfo {
            run_id: "r".into(),
            status: "completed".into(),
            cwd: dir.0.clone(),
            model: role.model.clone(),
            effort: "xhigh".into(),
            exit_code: Some(0),
            detail: String::new(),
        }),
        ..Default::default()
    });
    role.effort = "medium".into();
    d.save_role(role.clone()).unwrap();
    assert_eq!(
        execution::session_for(&d.tasks[0], &role, &dir.0),
        Some("confirmed")
    );
    role.engine = "agy".into();
    d.save_role(role.clone()).unwrap();
    assert!(execution::session_for(&d.tasks[0], &role, &dir.0).is_none());
}

#[test]
fn agy_exact_variants_and_independent_effort_generate_compatible_flags() {
    let mut role = default_roles()
        .into_iter()
        .find(|r| r.id == "cat_idea")
        .unwrap();
    for (configured, effort, model_arg, effort_arg) in [
        ("gemini-4-neon-xhigh", "xhigh", "gemini-4-neon-xhigh", ""),
        (
            " gemini-4-carbon-medium ",
            " medium ",
            "gemini-4-carbon-medium",
            "",
        ),
        ("gemini-4-hydrogen-xhigh", "", "gemini-4-hydrogen-xhigh", ""),
        ("claude-opus-5-5-high", "high", "claude-opus-5-5-high", ""),
        ("claude-sonnet-5-5-low", "low", "claude-sonnet-5-5-low", ""),
        (
            "gemini-pro-orchestrator-neon",
            "high",
            "gemini-pro-orchestrator-neon",
            "",
        ),
        ("gemini-4-neon-xhigh", "medium", "gemini-4-neon", "medium"),
        ("gemini-4-carbon-high", "xhigh", "gemini-4-carbon", "xhigh"),
        ("gemini-4-neon", "high", "gemini-4-neon", "high"),
        ("custom-high", "medium", "custom-high", "medium"),
        ("", "low", "", "low"),
    ] {
        role.model = configured.into();
        role.effort = effort.into();
        let args = execution::options(&role, Some("previous"), false);
        let value_of = |flag: &str| {
            args.windows(2)
                .find(|pair| pair[0] == flag)
                .map(|pair| pair[1].as_str())
        };
        assert_eq!(
            value_of("--model"),
            (!model_arg.is_empty()).then_some(model_arg),
            "{configured} {effort}"
        );
        assert_eq!(
            value_of("--effort"),
            (!effort_arg.is_empty()).then_some(effort_arg),
            "{configured} {effort}"
        );
        assert_eq!(value_of("--conversation"), Some("previous"));
        assert_eq!(value_of("--mode"), Some("plan"));
    }
    role.engine = "codex".into();
    role.model = "gpt-6.2-sol".into();
    role.effort = "xhigh".into();
    let args = execution::options(&role, None, false);
    assert!(args
        .windows(2)
        .any(|w| w == ["-c", r#"model_reasoning_effort="xhigh""#]));
}

#[tokio::test]
#[ignore = "requires a signed-in Antigravity CLI and sends one short model request"]
async fn installed_agy_neon_xhigh_dispatch() {
    let tmp = Temp::new();
    let s = tmp.store();
    let workspace = tmp.0.join("probe-workspace");
    fs::create_dir(&workspace).unwrap();
    let answer = gen_id("OYSTER_AGY_OK");
    fs::write(workspace.join("status-check.txt"), &answer).unwrap();
    let events = RecordedEvents::default();
    s.update(|d| {
        d.cli_settings.agy_path.clear();
        d.tasks[0].workspace_dir = workspace.display().to_string();
        Ok(())
    })
    .unwrap();
    let task = tokio::time::timeout(
        Duration::from_secs(90),
        execution::dispatch(
            &events,
            &s,
            id(&s),
            "用只读工具读取当前目录的 status-check.txt，只回复里面的字符串。".into(),
            vec!["cat_idea".into()],
            None,
            local_tools::ToolSelection::default(),
        ),
    )
    .await
    .expect("Antigravity did not finish in 90s")
    .unwrap();
    let reply = task.messages.last().unwrap();
    let meta = reply.execution.as_ref().unwrap();
    assert_eq!(meta.status, "completed", "{}", meta.detail);
    assert_eq!(meta.exit_code, Some(0));
    assert_eq!(meta.model, "gemini-4-neon-xhigh");
    assert!(!reply.is_rehearsal && !reply.command_line.contains("--effort"));
    assert!(reply.content.contains(&answer));
    let stream = events.0.lock().unwrap();
    assert!(stream
        .iter()
        .any(|e| e.status == "progress" && e.text.contains("工具运行中")));
    assert!(stream
        .iter()
        .any(|e| e.status == "progress" && e.text.contains("工具已结束")));
}

#[test]
fn opening_legacy_state_removes_retired_roles_and_preserves_history() {
    let tmp = Temp::new();
    let mut v2 = default_persisted_data();
    v2.tasks[0].title = "旧场次".into();
    let old_id = v2.tasks[0].id.clone();
    let mut custom = v2.roles[0].clone();
    custom.id = "personal".into();
    custom.name = "我的角色".into();
    v2.roles.push(custom);
    for id in ["owl_res", "trade_quote", "seo_v6"] {
        let mut retired = v2.roles[0].clone();
        retired.id = id.into();
        v2.roles.push(retired);
    }
    fs::write(
        tmp.0.join("oysterstudio_state_v2.json"),
        serde_json::to_vec(&v2).unwrap(),
    )
    .unwrap();

    let mut v3 = default_persisted_data();
    let active = v3.tasks[0].id.clone();
    v3.tasks[0].lead_role_id = "owl_res".into();
    v3.roles[0].effort = "medium".into();
    v3.roles.extend(v2.roles.iter().rev().take(3).cloned());
    v3.legacy_skill_defaults_migrated = false;
    v3.cli_settings.shared_skills_dir = "~/.agents/skills".into();
    fs::write(
        tmp.0.join("oysterstudio_state_v3.json"),
        serde_json::to_vec(&v3).unwrap(),
    )
    .unwrap();

    let store = SharedStore::open(&tmp.0).unwrap();
    let data = store.data.lock().unwrap().clone();
    assert_eq!(data.roles.len(), 7);
    assert!(data.roles.iter().any(|r| r.id == "personal"));
    assert_eq!(data.roles[0].effort, "medium");
    assert!(data.tasks.iter().any(|t| t.id == old_id));
    assert_eq!(
        data.tasks.iter().find(|t| t.id == active).unwrap().lead_role_id,
        "oyster_pm"
    );
    assert!(data.cli_settings.shared_skills_dir.is_empty());
    assert!(skills::scan_catalog("").is_empty());

    store
        .update(|d| {
            d.cli_settings.shared_skills_dir = "~/.agents/skills".into();
            Ok(())
        })
        .unwrap();
    drop(store);
    let reopened = SharedStore::open(&tmp.0).unwrap();
    let persisted = reopened.data.lock().unwrap();
    assert_eq!(persisted.roles.len(), 7);
    assert_eq!(persisted.cli_settings.shared_skills_dir, "~/.agents/skills");
}

#[test]
fn v1_film_grain_settings_and_custom_role_prompts_survive_migration() {
    let tmp = Temp::new();
    let mut v1 = serde_json::to_value(default_persisted_data()).unwrap();
    v1["cli_settings"] = serde_json::json!({"codex_path":"/example/codex","agy_path":"","claude_path":"","film_grain":false});
    v1["tasks"][0]["title"] = "旧业务场次".into();
    let v1_path = tmp.0.join("oysterstudio_state_v1.json");
    let bytes = serde_json::to_vec(&v1).unwrap();
    fs::write(&v1_path, &bytes).unwrap();
    let s = SharedStore::open(&tmp.0).unwrap();
    assert!(s.notice.is_empty());
    let data = s.data.lock().unwrap();
    assert!(data.legacy_imports.contains(&1) && !data.cli_settings.paper_vignette);
    assert!(data.tasks.iter().any(|t| t.title == "旧业务场次"));
    assert_eq!(fs::read(&v1_path).unwrap(), bytes);
    drop(data);
    let tmp = Temp::new();
    let mut v2 = default_persisted_data();
    v2.roles
        .iter_mut()
        .find(|r| r.id == "oyster_pm")
        .unwrap()
        .system_prompt = "团队自行定义的主控职责".into();
    fs::write(
        tmp.0.join("oysterstudio_state_v2.json"),
        serde_json::to_vec(&v2).unwrap(),
    )
    .unwrap();
    let s = SharedStore::open(&tmp.0).unwrap();
    assert!(s
        .data
        .lock()
        .unwrap()
        .roles
        .iter()
        .any(|r| r.system_prompt == "团队自行定义的主控职责"));
}

#[test]
fn corrupt_primary_recovers_backup_and_preserves_original() {
    let tmp = Temp::new();
    let s = tmp.store();
    let path = s.storage_path.clone();
    let parent = path.parent().unwrap().to_owned();
    s.update(|d| {
        d.tasks[0].title = "recover".into();
        Ok(())
    })
    .unwrap();
    s.update(|_| Ok(())).unwrap();
    drop(s);
    fs::write(&path, b"{damaged").unwrap();
    let s = SharedStore::open(&parent).unwrap();
    assert_eq!(s.data.lock().unwrap().tasks[0].title, "recover");
    assert!(fs::read_dir(parent).unwrap().flatten().any(|e| e
        .file_name()
        .to_string_lossy()
        .starts_with("oysterstudio-damaged")
        && fs::read(e.path()).unwrap() == b"{damaged"));
}
#[test]
fn unreadable_state_and_second_instance_refuse_writes() {
    let tmp = Temp::new();
    let s = tmp.store();
    let dir = s.storage_path.parent().unwrap().to_owned();
    let another = SharedStore::open(&dir).unwrap();
    assert!(another.update(|_| Ok(())).is_err());
    drop(another);
    drop(s);
    fs::write(dir.join("oysterstudio_state_v3.json"), b"!").unwrap();
    fs::remove_file(dir.join("oysterstudio_state_v3.json.bak")).unwrap();
    let blocked = SharedStore::open(&dir).unwrap();
    assert!(blocked.blocked);
    assert!(blocked.update(|_| Ok(())).is_err());
    assert_eq!(
        fs::read(dir.join("oysterstudio_state_v3.json")).unwrap(),
        b"!"
    );
}
#[test]
fn failed_write_does_not_update_memory() {
    let tmp = Temp::new();
    let mut s = tmp.store();
    let before = s.data.lock().unwrap().tasks[0].title.clone();
    let file = tmp.0.join("ordinary");
    fs::write(&file, b"!").unwrap();
    s.storage_path = file.join("state.json");
    assert!(s
        .update(|d| {
            d.tasks[0].title = "wrong".into();
            Ok(())
        })
        .is_err());
    assert_eq!(s.data.lock().unwrap().tasks[0].title, before);
}
#[tokio::test]
async fn worktree_failure_creates_no_task_and_rebinding_keeps_isolation() {
    let tmp = Temp::new();
    let s = tmp.store();
    let first = tmp.0.join("A");
    let second = tmp.0.join("B");
    assert!(workspace::create(
        &s,
        "test".into(),
        tmp.0.display().to_string(),
        "oyster_pm".into(),
        true
    )
    .await
    .is_err());
    assert_eq!(s.data.lock().unwrap().tasks.len(), 1);
    repo(&first);
    repo(&second);
    let t = workspace::create(
        &s,
        "test".into(),
        first.display().to_string(),
        "oyster_pm".into(),
        true,
    )
    .await
    .unwrap();
    let old = workspace::effective_directory(&t).await.unwrap();
    let t = workspace::preferences(
        &s,
        t.id,
        false,
        false,
        "oyster_pm".into(),
        Some(second.display().to_string()),
        None,
    )
    .await
    .unwrap();
    let new = workspace::effective_directory(&t).await.unwrap();
    assert_ne!(new, old);
    assert!(old.is_dir());
    assert_eq!(t.workspace_dir, second.display().to_string());
    s.update(|d| {
        d.cli_settings.agy_path = tmp.cli("pwd", "/bin/pwd -P");
        Ok(())
    })
    .unwrap();
    let result = execution::dispatch(
        &Sink, &s, t.id, "目录".into(), vec![], None, local_tools::ToolSelection::default(),
    ).await.unwrap();
    assert_eq!(
        result.messages.last().unwrap().content,
        new.display().to_string()
    );
}
#[tokio::test]
async fn failed_step_keeps_partial_text_and_stops_chain() {
    let tmp = Temp::new();
    let s = tmp.store();
    s.update(|d| {
        d.cli_settings.agy_path = tmp.cli(
            "fail",
            "printf 'partial\\n'; printf 'reason\\n' >&2; exit 7",
        );
        Ok(())
    })
    .unwrap();
    let t = dispatch(&s, &["oyster_pm", "hound_be"]).await;
    let m = t.messages.last().unwrap();
    let e = m.execution.as_ref().unwrap();
    assert_eq!(e.status, "failed");
    assert_eq!(e.exit_code, Some(7));
    assert_eq!(m.content, "partial");
    assert!(e.detail.contains("reason"));
    assert!(!t.messages.iter().any(|m| m.role_id == "hound_be"));
    assert!(t.pending_run.is_none());
}
#[tokio::test]
async fn stop_is_owned_by_specific_turn_and_ends_descendants_and_chain() {
    let tmp = Temp::new();
    let s = tmp.store();
    s.update(|d| {
        d.cli_settings.agy_path = tmp.cli(
            "wait",
            "printf '%s\\n' ready > ready; sleep 2; touch should-not-run",
        );
        Ok(())
    })
    .unwrap();
    let rid = uuid::Uuid::new_v4().to_string();
    let task = id(&s);
    let run = execution::dispatch(
        &Sink,
        &s,
        task.clone(),
        "停止测试".into(),
        vec!["oyster_pm".into(), "hound_be".into()],
        Some(rid.clone()),
        local_tools::ToolSelection::default(),
    );
    let stop = async {
        while !tmp.0.join("ready").is_file() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(s.cancel(&task, "stale").is_err());
        assert!(s.ensure_idle(&task).is_err());
        assert!(
            execution::dispatch(&Sink, &s, task.clone(), "duplicate".into(), vec![], None, local_tools::ToolSelection::default())
                .await
                .is_err()
        );
        s.cancel(&task, &rid).unwrap();
    };
    let (done, ()) =
        tokio::time::timeout(Duration::from_secs(4), async { tokio::join!(run, stop) })
            .await
            .unwrap();
    let t = done.unwrap();
    assert_eq!(
        t.messages
            .last()
            .unwrap()
            .execution
            .as_ref()
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(!t.messages.iter().any(|m| m.role_id == "hound_be"));
    assert!(s.ensure_idle(&task).is_ok());
    tokio::time::sleep(Duration::from_millis(2050)).await;
    assert!(!tmp.0.join("should-not-run").exists());
}
#[tokio::test]
async fn rehearsal_and_failed_probe_do_not_create_real_sessions_or_usage() {
    let tmp = Temp::new();
    let s = tmp.store();
    let path = tmp.0.join("invalid");
    fs::write(&path, b"data").unwrap();
    let custom = path.display().to_string();
    let status = probe_one_cli("agy", "AGY", "agy", &custom, "").await;
    assert!(!status.installed);
    let bad = tmp.cli("bad-version", "exit 2");
    assert!(!probe_one_cli("agy", "AGY", "agy", &bad, "").await.installed);
    s.update(|d| {
        d.cli_settings.agy_path = custom;
        d.tasks[0].rehearsal_fallback = true;
        Ok(())
    })
    .unwrap();
    let t = dispatch(&s, &[]).await;
    assert!(t.messages.last().unwrap().is_rehearsal);
    assert!(t.role_sessions.is_empty());
    assert_eq!(t.total_tokens, 0);
}
#[tokio::test]
async fn git_total_is_independent_of_preview() {
    let tmp = Temp::new();
    repo(&tmp.0);
    for i in 0..15 {
        fs::write(tmp.0.join(format!("file-{i}")), b"1").unwrap();
    }
    let g = workspace::inspect_git_status(tmp.0.display().to_string())
        .await
        .unwrap();
    assert_eq!(g.changed_count, 15);
    assert_eq!(g.files.len(), 12);
}
#[tokio::test]
async fn closing_an_active_window_persists_cancellation_before_exit() {
    let tmp = Temp::new();
    let store = tmp.store();
    assert!(!store.stop_for_exit());
    store
        .update(|d| {
            d.cli_settings.agy_path = tmp.cli("slow", "touch ready; sleep 10");
            Ok(())
        })
        .unwrap();
    let running = dispatch(&store, &["oyster_pm", "hound_be"]);
    let close = async {
        while !tmp.0.join("ready").is_file() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(store.stop_for_exit());
        assert!(!store.take_exit_if_idle());
    };
    let (task, ()) = tokio::time::timeout(Duration::from_secs(4), async {
        tokio::join!(running, close)
    })
    .await
    .unwrap();
    assert_eq!(
        task.messages
            .last()
            .unwrap()
            .execution
            .as_ref()
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(task.pending_run.is_none());
    assert!(store.take_exit_if_idle());
    assert!(!store.take_exit_if_idle());
}

#[test]
fn interrupted_runs_become_history_and_are_not_replayed() {
    let tmp = Temp::new();
    let s = tmp.store();
    let dir = s.storage_path.parent().unwrap().to_owned();
    s.update(|d| {
        d.tasks[0].pending_run = Some("fixture-run".into());
        Ok(())
    })
    .unwrap();
    drop(s);
    let s = SharedStore::open(&dir).unwrap();
    let task = s.task(&id(&s)).unwrap();
    assert!(task.pending_run.is_none());
    assert!(task
        .messages
        .last()
        .unwrap()
        .content
        .contains("fixture-run"));
}
#[tokio::test]
async fn repeated_request_id_does_not_dispatch_twice_and_events_support_deltas() {
    let tmp = Temp::new();
    let s = tmp.store();
    let run = uuid::Uuid::new_v4().to_string();
    s.update(|d|{d.cli_settings.agy_path=tmp.cli("deltas",r#"printf '%s\n' '{"type":"message","delta":"ha"}' '{"type":"message","delta":"ha"}' '{"type":"result","result":"haha","usage":{"total_tokens":7}}'"#);Ok(())}).unwrap();
    for _ in 0..2 {
        let t = execution::dispatch(&Sink, &s, id(&s), "echo".into(), vec![], Some(run.clone()), local_tools::ToolSelection::default())
            .await
            .unwrap();
        assert_eq!(t.messages.last().unwrap().content, "haha");
        assert_eq!(t.total_tokens, 7);
        assert_eq!(t.messages.len(), 3);
    }
}

#[tokio::test]
async fn director_receives_the_complete_review_without_command_logs() {
    let tmp = Temp::new();
    let store = tmp.store();
    let answer = format!(
        "暂缓上线\n{}\nP2: review finding\n{}\n审查结束",
        "甲".repeat(1500),
        "乙".repeat(1500)
    );
    let logs = format!("COMMAND_ONLY {}", "x".repeat(3000));
    let items = [
        serde_json::json!({"type":"command_execution","command":logs}),
        serde_json::json!({"type":"agent_message","text":"正在检查"}),
        serde_json::json!({"type":"agent_message","text":answer}),
    ];
    let lines = items
        .iter()
        .map(|item| serde_json::json!({"type":"item.completed","item":item}).to_string())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(tmp.0.join("review-events"), lines).unwrap();
    store
        .update(|data| {
            data.cli_settings.codex_path = tmp.cli("review-cli", "cat review-events");
            data.cli_settings.agy_path = tmp.cli(
                "director-cli",
                r#"for arg do prompt=$arg; done
printf '%s' "$prompt" > director-prompt
printf 'summary done\n'"#,
            );
            Ok(())
        })
        .unwrap();
    let result = dispatch(&store, &["bulldog_rev", "oyster_pm"]).await;
    let review = result
        .messages
        .iter()
        .find(|m| m.role_id == "bulldog_rev")
        .unwrap();
    assert_eq!(review.final_reply.as_deref(), Some(answer.as_str()));
    assert!(review.content.contains("COMMAND_ONLY"));
    let prompt = fs::read_to_string(tmp.0.join("director-prompt")).unwrap();
    assert!(prompt.contains(&answer) && prompt.contains("审查交接"));
    assert!(!prompt.contains("COMMAND_ONLY") && !prompt.contains("正在检查"));
    assert_eq!(result.messages.last().unwrap().content, "summary done");
}

#[tokio::test]
async fn agy_tool_events_show_activity_without_becoming_a_reply() {
    let tmp = Temp::new();
    let store = tmp.store();
    let events = RecordedEvents::default();
    store.update(|d| {
        d.cli_settings.agy_path = tmp.cli("tool-progress", r#"printf '%s\n' \
'{"event":"init","conversation_id":"fixture"}' \
'{"event":"step_update","step_update":{"step_index":2,"step_type":"tool","state":"ACTIVE","tool_name":"view_file","tool_info":{"args":"PRIVATE_ARGS"}}}' \
'{"event":"step_update","step_update":{"step_index":2,"step_type":"tool","state":"ACTIVE","tool_name":"view_file"}}' \
'{"event":"step_update","step_update":{"step_index":2,"step_type":"tool","state":"DONE","tool_name":"view_file","text_delta":"PRIVATE_OUTPUT"}}'"#);
        Ok(())
    }).unwrap();
    let task = execution::dispatch(&events, &store, id(&store), "test".into(), vec![], None, local_tools::ToolSelection::default())
        .await
        .unwrap();
    let reply = task.messages.last().unwrap();
    assert_eq!(reply.execution.as_ref().unwrap().status, "failed");
    assert!(reply.content.is_empty());
    assert!(task.role_sessions.is_empty());
    let captured = events.0.lock().unwrap();
    let phases: Vec<_> = captured
        .iter()
        .filter(|event| event.status == "progress")
        .map(|event| event.text.as_str())
        .collect();
    assert_eq!(
        phases,
        [
            "Antigravity 会话已连接",
            "步骤 3 · 工具运行中 · 读取文件",
            "步骤 3 · 工具已结束 · 读取文件"
        ]
    );
    assert!(captured
        .iter()
        .all(|event| event.started_at == reply.created_at && !event.text.contains("PRIVATE")));
}

#[tokio::test]
#[ignore = "requires installed Ego Lite, signed-in Codex and one reviewed local browser task"]
async fn installed_ego_lite_runs_through_codex_dispatch() {
    let temp = Temp::new();
    let store = temp.store();
    let workspace = temp.0.join("empty-workspace");
    fs::create_dir(&workspace).unwrap();
    store
        .update(|data| {
            data.cli_settings.codex_path.clear();
            data.tasks[0].workspace_dir = workspace.display().to_string();
            data.tasks[0].auto_approve = true;
            let backend = data
                .roles
                .iter_mut()
                .find(|role| role.id == "hound_be")
                .unwrap();
            backend.effort = "medium".into();
            Ok(())
        })
        .unwrap();
    let answer = tokio::time::timeout(
        Duration::from_secs(120),
        execution::dispatch(
            &Sink,
            &store,
            id(&store),
            "用已挂载的 oyster_ego_browser MCP 打开下列本地测试页面，快照确认标题和正文，再关闭测试 Space。只执行这三步并返回真正读到的标题。data:text/html,%3Ctitle%3EOysterStudio%20Ego%20Check%3C%2Ftitle%3E%3Cp%3ELocal%20QA%3C%2Fp%3E".into(),
            vec!["hound_be".into()],
            None,
            local_tools::ToolSelection { ego_browser: true, cua_driver: false },
        ),
    )
    .await
    .expect("Codex did not finish the browser check in 120s")
    .unwrap();
    let reply = answer.messages.last().unwrap();
    let execution = reply.execution.as_ref().unwrap();
    assert_eq!(execution.status, "completed", "{}", execution.detail);
    assert!(reply
        .command_line
        .contains("mcp_servers.oyster_ego_browser.command"));
    assert!(reply
        .final_reply
        .as_deref()
        .unwrap_or(&reply.content)
        .contains("OysterStudio Ego Check"));
    assert_eq!(execution.exit_code, Some(0));
    assert!(answer.pending_run.is_none());
}

#[tokio::test]
async fn tool_requests_require_a_writable_role_before_creating_history() {
    let tmp = Temp::new();
    let store = tmp.store();
    let scene = id(&store);
    let before = fs::read(&store.storage_path).unwrap();
    let result = execution::dispatch(
        &Sink,
        &store,
        scene.clone(),
        "@审查官 审查".into(),
        vec!["bulldog_rev".into()],
        None,
        local_tools::ToolSelection {
            cua_driver: true,
            ego_browser: true,
        },
    )
    .await;
    assert!(matches!(result, Err(error) if error.contains("可写职位")));
    assert_eq!(fs::read(&store.storage_path).unwrap(), before);
    assert!(store.task(&scene).unwrap().pending_run.is_none());
    let next = dispatch(&store, &["bulldog_rev"]).await;
    assert_eq!(next.messages.last().unwrap().content, "fixture completed");
    assert!(next.messages.iter().all(|message| message.tools.is_none()));
}

#[tokio::test]
async fn agy_real_stream_json_envelope_and_accept_edits_mode() {
    let director = default_roles()
        .into_iter()
        .find(|r| r.id == "oyster_pm")
        .unwrap();
    let opts = execution::options(&director, None, false);
    assert!(opts.windows(2).any(|w| w == ["--mode", "accept-edits"]));

    let tmp = Temp::new();
    let s = tmp.store();
    s.update(|d| {
        d.cli_settings.agy_path = tmp.cli(
            "real-agy",
            r#"printf '%s\n' \
'{"event":"init","conversation_id":"c3b66b04-real","init":{"cwd":"/tmp","permission_mode":"accept-edits"}}' \
'{"event":"step_update","step_update":{"conversation_id":"c3b66b04-real","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"Oyster "}}' \
'{"event":"step_update","step_update":{"conversation_id":"c3b66b04-real","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"ready!\n","usage":{"total_tokens":10884}}}' \
'{"event":"step_update","step_update":{"conversation_id":"c3b66b04-real","step_index":2,"state":"DONE","step_type":"checkpoint","usage":{"total_tokens":123}}}' \
'{"event":"result","result":{"conversation_id":"c3b66b04-real","status":"SUCCESS","response":"Oyster ready!\n","usage":{"input_tokens":10418,"output_tokens":589,"total_tokens":11007}}}'"#,
        );
        Ok(())
    })
    .unwrap();
    let t = dispatch(&s, &["oyster_pm"]).await;
    let last = t.messages.last().unwrap();
    assert_eq!(last.content, "Oyster ready!\n");
    assert_eq!(last.cli_session_id, "c3b66b04-real");
    assert_eq!(last.tokens_used, 11007);
    assert_eq!(t.total_tokens, 11007);
    assert_eq!(t.role_sessions.get("oyster_pm").map(String::as_str), Some("c3b66b04-real"));

    let err_ev = protocol::parse(
        "agy",
        &serde_json::json!({
            "event": "result",
            "result": { "conversation_id": "c3b66b04-real", "status": "ERROR", "error": "quota exceeded" }
        }),
    );
    assert_eq!(err_ev.error.as_deref(), Some("quota exceeded"));
}

#[tokio::test]
async fn agy_reports_headless_tool_denial_even_when_the_process_exits_zero() {
    let tmp = Temp::new();
    let store = tmp.store();
    store.update(|d| {
        d.tasks[0].auto_approve = false;
        d.cli_settings.agy_path = tmp.cli("approval-cli", r#"for arg do prompt=$arg; done
printf '%s' "$prompt" > sent-prompt
printf '%s\n' \
'{"event":"init","conversation_id":"fixture","init":{"permission_mode":"request-review"}}' \
'{"event":"step_update","step_update":{"step_index":2,"step_type":"tool","state":"ERROR","tool_name":"run_command"}}' \
'{"event":"result","result":{"conversation_id":"fixture","status":"SUCCESS","response":"","denied_actions":[{"action":"command","display_name":"Bash"}]}}'"#);
        Ok(())
    }).unwrap();

    let task = dispatch(&store, &["oyster_pm", "hound_be"]).await;
    let reply = task.messages.last().unwrap();
    let run = reply.execution.as_ref().unwrap();
    assert_eq!(reply.role_id, "oyster_pm");
    assert_eq!(run.status, "failed");
    assert_eq!(run.exit_code, Some(0));
    assert!(run.detail.contains("需要人工审批"), "{}", run.detail);
    assert!(reply.content.is_empty());
    assert!(task.pending_run.is_none() && task.role_sessions.is_empty());
    assert!(fs::read_to_string(tmp.0.join("sent-prompt"))
        .unwrap()
        .contains("优先使用内置文件工具"));
}

#[tokio::test]
async fn swarm_director_chains_multi_phase_workorders_and_loops_review_until_pass() {
    let tmp = Temp::new();
    let s = tmp.store();

    // Fake AGY CLI driving both oyster_pm (director) and duck_fe (frontend)
    let agy_cli = tmp.cli(
        "swarm-agy",
        r#"for arg do prompt=$arg; done
case "$prompt" in
  *"【Swarm 跨引擎总控工单协议"*)
    count=$(cat dir_count 2>/dev/null || echo 0)
    count=$((count + 1))
    printf '%s' "$count" > dir_count
    if [ "$count" = "1" ]; then
      cat <<'EOF'
已拆解总计划，现派发第一阶段工单。
<oyster-dispatch>
{"status":"dispatch","phase_title":"工单 #1 · 前端重构与初审","orders":[{"role":"前端画师","task":"完成 Factory 页面版式"},{"role":"特殊审查","task":"越权尝试应被系统过滤"},{"role":"审查官","task":"严审前端实现"}]}
</oyster-dispatch>
EOF
    elif [ "$count" = "2" ]; then
      # Simulate a director mistakenly trying to close out early while review said NEEDS_FIX:
      # the deterministic Review Gate must intercept and force a repair + re-review wave!
      cat <<'EOF'
尝试提前结单（应被审查门禁拦截返修）。
<oyster-dispatch>
{"status":"done","phase_title":"提前结单","orders":[]}
</oyster-dispatch>
EOF
    elif [ "$count" = "3" ]; then
      cat <<'EOF'
第一阶段复审已 PASS！自动推进第二阶段截图与投递工单。
<oyster-dispatch>
{"status":"dispatch","phase_title":"工单 #2 · 实机截图并投递审核群","orders":[{"role":"后端大师","task":"截取桌面与移动端长图并发审核群"}]}
</oyster-dispatch>
EOF
    else
      cat <<'EOF'
两阶段总计划已全部验收闭环。
<oyster-dispatch>
{"status":"done","phase_title":"全部工单交付完毕","orders":[]}
</oyster-dispatch>
EOF
    fi
    ;;
  *)
    if [ ! -f fe_v1 ]; then
      touch fe_v1
      printf '前端已完成首版重构\n'
    else
      touch fe_v2
      printf '前端已修复审查指出的按钮无 JS 兜底与翻页坐标问题\n'
    fi
    ;;
esac"#,
    );

    // Fake Codex CLI driving bulldog_rev (reviewer) and hound_be (backend)
    let codex_cli = tmp.cli(
        "swarm-codex",
        r#"is_ro=0
prev=""
for arg do
  if [ "$prev" = "-s" ] && [ "$arg" = "read-only" ]; then
    is_ro=1
  fi
  prev="$arg"
done
if [ "$is_ro" = "1" ]; then
  rcount=$(cat rev_count 2>/dev/null || echo 0)
  rcount=$((rcount + 1))
  printf '%s' "$rcount" > rev_count
  if [ "$rcount" = "1" ]; then
    printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"暂缓上线签字：主询盘按钮无 JS 兜底。\n【审查裁决】NEEDS_FIX: @前端画师"}}'
  else
    printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"复审通过：所有交互与样式问题均已清零。\n【审查裁决】PASS"}}'
  fi
else
  touch be_done
  printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"已完成双端无头长截图并投递审核群。"}}'
fi"#,
    );

    s.update(|d| {
        d.cli_settings.agy_path = agy_cli;
        d.cli_settings.codex_path = codex_cli;
        Ok(())
    })
    .unwrap();

    let result = execution::dispatch(
        &Sink,
        &s,
        id(&s),
        "总计划：第一阶段完成前端并过审，第二阶段截图发群".into(),
        vec![],
        None,
        local_tools::ToolSelection::default(),
    )
    .await
    .unwrap();

    assert!(result.pending_run.is_none());
    let debug_roles: Vec<_> = result
        .messages
        .iter()
        .map(|m| format!("{}:{}:{}", m.role_id, m.execution.as_ref().map(|e| e.status.as_str()).unwrap_or("-"), m.content.lines().next().unwrap_or("")))
        .collect();
    assert!(
        tmp.0.join("fe_v1").is_file() && tmp.0.join("fe_v2").is_file(),
        "messages={debug_roles:#?}"
    );
    assert!(tmp.0.join("be_done").is_file());

    let agent_roles: Vec<&str> = result
        .messages
        .iter()
        .skip(2) // welcome + user request
        .filter(|m| m.sender_type == "agent")
        .map(|m| m.role_id.as_str())
        .collect();
    assert_eq!(
        agent_roles,
        vec![
            "oyster_pm",   // Wave 0: issues Workorder #1
            "duck_fe",     // Wave 1: frontend v1
            "bulldog_rev", // Wave 1: review NEEDS_FIX
            "oyster_pm",   // Wave 1 tail: tries premature done -> Review Gate triggers repair!
            "duck_fe",     // Wave 2: frontend v2 fix
            "bulldog_rev", // Wave 2: review PASS
            "oyster_pm",   // Wave 2 tail: issues Workorder #2
            "hound_be",    // Wave 3: backend executes Workorder #2
            "oyster_pm",   // Wave 3 tail: signs off done
        ]
    );
    assert!(!agent_roles.contains(&"opus_arbiter"));
    assert!(result
        .messages
        .iter()
        .any(|m| m.sender_type == "system" && m.content.contains("Swarm 自动派单")));
}

#[test]
fn zero_popup_browser_qa_and_auto_approve_flags_configured() {
    let roles = default_roles();
    let backend = roles.iter().find(|r| r.id == "hound_be").unwrap();
    let reviewer = roles.iter().find(|r| r.id == "bulldog_rev").unwrap();
    let idea = roles.iter().find(|r| r.id == "cat_idea").unwrap();

    let be_auto = execution::options(backend, None, true);
    assert!(be_auto.iter().any(|a| a == "--dangerously-bypass-approvals-and-sandbox"));
    assert!(be_auto
        .iter()
        .any(|a| a == r#"plugins."chrome@openai-bundled".enabled=false"#));
    assert!(be_auto
        .iter()
        .any(|a| a == r#"plugins."browser@openai-bundled".enabled=false"#));

    let qa_ro = local_tools::qa_mcp_options(reviewer).join(" ");
    assert!(qa_ro.contains("oyster_browser_qa"));
    assert!(qa_ro.contains(r#"default_tools_approval_mode="approve""#));
    assert!(qa_ro.contains(r#""read""#));

    let idea_auto = execution::options(idea, None, true);
    assert!(idea_auto.iter().any(|a| a == "--dangerously-skip-permissions"));
    assert!(!idea_auto.iter().any(|a| a == "plan"));
    let idea_manual = execution::options(idea, None, false);
    assert!(idea_manual.windows(2).any(|w| w == ["--mode", "plan"]));

    let guide_agy = local_tools::browser_qa_instructions(idea);
    assert!(guide_agy.contains("oyster-browser-qa.mjs") && guide_agy.contains("browser_subagent"));
}

#[tokio::test]
async fn codex_command_logs_stream_as_cmd_log_without_flooding_prose_deltas() {
    let tmp = Temp::new();
    let store = tmp.store();
    let events = RecordedEvents::default();
    let items = [
        serde_json::json!({"type":"item.started","item":{"type":"command_execution","command":"/bin/zsh -lc 'python3 -c \"print(123)\"'"}}),
        serde_json::json!({"type":"item.completed","item":{"type":"command_execution","command":"/bin/zsh -lc 'python3 -c \"print(123)\"'"}}),
        serde_json::json!({"type":"item.completed","item":{"type":"agent_message","text":"## 验收结论\n全部检查已通过。"}}),
    ];
    let payload = items
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(tmp.0.join("codex-stream"), payload).unwrap();
    store
        .update(|d| {
            d.cli_settings.codex_path = tmp.cli("codex-clean", "cat codex-stream");
            Ok(())
        })
        .unwrap();

    let task = execution::dispatch(
        &events,
        &store,
        id(&store),
        "@后端大师 检查状态".into(),
        vec!["hound_be".into()],
        None,
        local_tools::ToolSelection::default(),
    )
    .await
    .unwrap();
    let reply = task.messages.last().unwrap();
    assert_eq!(
        reply.final_reply.as_deref(),
        Some("## 验收结论\n全部检查已通过。")
    );
    assert!(reply.content.contains("执行命令："));

    let captured = events.0.lock().unwrap();
    let deltas: Vec<_> = captured
        .iter()
        .filter(|ev| ev.status == "delta")
        .map(|ev| ev.text.as_str())
        .collect();
    let cmd_logs: Vec<_> = captured
        .iter()
        .filter(|ev| ev.status == "cmd_log")
        .map(|ev| ev.text.as_str())
        .collect();
    assert_eq!(deltas.len(), 1);
    assert!(deltas[0].contains("全部检查已通过") && !deltas[0].contains("执行命令："));
    assert_eq!(cmd_logs.len(), 1);
    assert!(cmd_logs[0].contains("执行命令："));
}

#[tokio::test]
async fn director_lazy_skill_catalog_and_per_order_skill_mounting() {
    let tmp = Temp::new();
    let skills_root = tmp.0.join("shared-skills");
    fs::create_dir_all(&skills_root).unwrap();
    let heavy_body = "HEAVY_SKILL_BODY_DO_NOT_INJECT_INTO_DIRECTOR ".repeat(800);
    for (slug, desc) in [
        ("modern-web-guidance", "Polished responsive web UI and craft guidance"),
        ("karpathy-guidelines", "Surgical code changes and explicit verification"),
        ("example-review-checklist", "Example code review checklist"),
        ("extra-fourth-skill", "Fourth skill that must be capped at 3 per order"),
    ] {
        let d = skills_root.join(slug);
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("SKILL.md"),
            format!("---\nname: {slug}\ndescription: {desc}\n---\n\n{heavy_body}\n"),
        )
        .unwrap();
    }

    let catalog = skills::scan_catalog(&skills_root.display().to_string());
    assert_eq!(catalog.len(), 4);
    let dir_prompt = skills::director_skill_catalog_prompt(&catalog);
    assert!(dir_prompt.contains("modern-web-guidance"));
    assert!(!dir_prompt.contains("HEAVY_SKILL_BODY_DO_NOT_INJECT_INTO_DIRECTOR"));
    assert!(dir_prompt.len() < 1400, "catalog prompt too heavy: {}", dir_prompt.len());

    let store = tmp.store();
    let agy_cli = tmp.cli(
        "skill-agy",
        r#"for arg do prompt=$arg; done
case "$prompt" in
  *"【Swarm 跨引擎总控工单协议"*)
    printf '%s' "$prompt" > director_seen_prompt
    cnt=$(cat d_cnt 2>/dev/null || echo 0)
    cnt=$((cnt + 1))
    printf '%s' "$cnt" > d_cnt
    if [ "$cnt" = "1" ]; then
      cat <<'EOF'
派发带技能挂载的前端工单。
<oyster-dispatch>
{"status":"dispatch","phase_title":"前端精修","orders":[{"role":"前端画师","skills":["modern-web-guidance","karpathy-guidelines","example-review-checklist","extra-fourth-skill"],"task":"打磨首屏排版"}]}
</oyster-dispatch>
EOF
    else
      cat <<'EOF'
已完成闭环。
<oyster-dispatch>
{"status":"done","phase_title":"结单","orders":[]}
</oyster-dispatch>
EOF
    fi
    ;;
  *)
    printf '%s' "$prompt" > specialist_seen_prompt
    printf '前端已完成排版自检并交付。\n'
    ;;
esac"#,
    );

    store
        .update(|d| {
            d.cli_settings.shared_skills_dir = skills_root.display().to_string();
            d.cli_settings.agy_path = agy_cli;
            Ok(())
        })
        .unwrap();

    execution::dispatch(
        &Sink,
        &store,
        id(&store),
        "请用合适的公用 skill 打磨页面".into(),
        vec![],
        None,
        local_tools::ToolSelection::default(),
    )
    .await
    .unwrap();

    let d_seen = fs::read_to_string(tmp.0.join("director_seen_prompt")).unwrap();
    assert!(d_seen.contains("modern-web-guidance"));
    assert!(!d_seen.contains("HEAVY_SKILL_BODY_DO_NOT_INJECT_INTO_DIRECTOR"));

    let s_seen = fs::read_to_string(tmp.0.join("specialist_seen_prompt")).unwrap();
    assert!(s_seen.contains("本轮导演特批挂载技能"));
    assert!(s_seen.contains("modern-web-guidance/SKILL.md"));
    assert!(s_seen.contains("karpathy-guidelines/SKILL.md"));
    assert!(s_seen.contains("example-review-checklist/SKILL.md"));
    assert!(!s_seen.contains("extra-fourth-skill/SKILL.md"));
    assert!(s_seen.contains("交接前强制自检标准"));
}

#[tokio::test]
async fn swarm_repair_loop_caps_at_max_two_rounds_to_prevent_infinite_nitpicks() {
    let tmp = Temp::new();
    let store = tmp.store();
    let agy_cli = tmp.cli(
        "cap-agy",
        r#"for arg do prompt=$arg; done
case "$prompt" in
  *"【Swarm 跨引擎总控工单协议"*)
    cnt=$(cat cap_d 2>/dev/null || echo 0)
    cnt=$((cnt + 1))
    printf '%s' "$cnt" > cap_d
    if [ "$cnt" = "1" ]; then
      cat <<'EOF'
派发初版工单。
<oyster-dispatch>
{"status":"dispatch","phase_title":"阶段 1","orders":[{"role":"前端画师","task":"实现组件"},{"role":"审查官","task":"审查组件"}]}
</oyster-dispatch>
EOF
    else
      cat <<'EOF'
交由门禁判断是否需要继续返修。
<oyster-dispatch>
{"status":"done","phase_title":"请求结单","orders":[]}
</oyster-dispatch>
EOF
    fi
    ;;
  *)
    fc=$(cat fe_runs 2>/dev/null || echo 0)
    fc=$((fc + 1))
    printf '%s' "$fc" > fe_runs
    printf '前端已完成第 %s 版交付\n' "$fc"
    ;;
esac"#,
    );
    let codex_cli = tmp.cli(
        "cap-codex",
        r#"printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"一直挑刺不放行。\n【审查裁决】NEEDS_FIX: @前端画师"}}'"#,
    );

    store
        .update(|d| {
            d.cli_settings.shared_skills_dir = "off".into();
            d.cli_settings.agy_path = agy_cli;
            d.cli_settings.codex_path = codex_cli;
            Ok(())
        })
        .unwrap();

    let result = execution::dispatch(
        &Sink,
        &store,
        id(&store),
        "测试自动返修熔断上限".into(),
        vec![],
        None,
        local_tools::ToolSelection::default(),
    )
    .await
    .unwrap();

    // 1 initial build + at most 2 automatic repair rounds = 3 frontend runs total (never infinite / 6 waves!)
    let fe_runs: usize = fs::read_to_string(tmp.0.join("fe_runs"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(fe_runs, 3);
    assert!(result.pending_run.is_none());
}

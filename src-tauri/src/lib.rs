mod engines;
mod execution;
mod local_tools;
mod protocol;
mod skills;
mod storage;
mod swarm;
#[cfg(test)]
mod tests;
mod workspace;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleConfig {
    pub id: String,
    pub name: String,
    pub engine: String, // "agy" | "codex"
    pub model: String,
    #[serde(default)]
    pub effort: String, // "low" | "medium" | "high" | "xhigh" | ""
    pub avatar: String,
    pub title_badge: String,
    #[serde(default)]
    pub skill_path: String,
    pub system_prompt: String,
    pub read_only: bool,
    #[serde(default)]
    pub user_only: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub sender_type: String, // "user" | "agent" | "system"
    pub role_id: String,
    pub role_name: String,
    pub engine: String,
    pub avatar: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_reply: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<local_tools::ToolSelection>,
    pub cli_session_id: String,
    pub command_line: String,
    pub is_rehearsal: bool,
    pub duration_ms: u64,
    pub tokens_used: u64,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<ExecutionInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionInfo {
    pub run_id: String,
    pub status: String,
    pub cwd: PathBuf,
    pub model: String,
    pub effort: String,
    pub exit_code: Option<i32>,
    pub detail: String,
}

impl ChatMessage {
    fn notice(content: String) -> Self {
        Self {
            id: gen_id("msg"),
            sender_type: "system".into(),
            role_id: "system".into(),
            role_name: "场记板".into(),
            content,
            created_at: now_secs(),
            ..Self::default()
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioTask {
    pub id: String,
    pub title: String,
    pub workspace_dir: String,
    pub worktree_dir: Option<String>,
    pub worktree_branch: Option<String>,
    pub lead_role_id: String,
    pub auto_approve: bool,
    #[serde(default = "default_true")]
    pub swarm_mode: bool,
    pub rehearsal_fallback: bool,
    pub role_sessions: HashMap<String, String>,
    pub messages: Vec<ChatMessage>,
    pub total_tokens: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_run: Option<String>,
}
impl StudioTask {
    fn finish_interrupted(&mut self) -> bool {
        if let Some(id) = self.pending_run.take() {
            self.messages.push(ChatMessage::notice(format!(
                "上次派单 {id} 中断。请检查已生成的文件后再决定是否重试。"
            )));
            self.updated_at = now_secs();
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CliSettings {
    pub agy_path: String,
    pub codex_path: String,
    pub shared_skills_dir: String,
    #[serde(alias = "film_grain")]
    pub paper_vignette: bool,
}

impl Default for CliSettings {
    fn default() -> Self {
        Self {
            agy_path: String::new(),
            codex_path: String::new(),
            shared_skills_dir: String::new(),
            paper_vignette: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedData {
    pub roles: Vec<RoleConfig>,
    pub tasks: Vec<StudioTask>,
    pub cli_settings: CliSettings,
    #[serde(default)]
    legacy_imports: Vec<u8>,
    #[serde(default)]
    legacy_skill_defaults_migrated: bool,
}

impl PersistedData {
    fn task_mut(&mut self, id: &str) -> Result<&mut StudioTask, String> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| "场次不存在".into())
    }
    fn lead(&self, id: &str) -> Result<&RoleConfig, String> {
        self.roles
            .iter()
            .find(|r| r.id == id && !r.user_only)
            .or_else(|| {
                self.roles
                    .iter()
                    .find(|r| r.id == "oyster_pm" && !r.user_only)
            })
            .or_else(|| self.roles.iter().find(|r| !r.user_only))
            .ok_or_else(|| "请先设置可担任主控的职位".into())
    }
    fn save_role(&mut self, mut role: RoleConfig) -> Result<Vec<RoleConfig>, String> {
        if role.name.trim().is_empty() || !matches!(role.engine.as_str(), "agy" | "codex") {
            return Err("请填写职位名称并选择可用引擎".into());
        }
        if role.id.is_empty() {
            role.id = gen_id("role");
        }
        if role.id == "opus_arbiter" {
            role.user_only = true;
            role.read_only = true;
        }
        if let Some(old) = self.roles.iter_mut().find(|r| r.id == role.id) {
            if old.engine != role.engine
                || old.read_only != role.read_only
                || old.system_prompt != role.system_prompt
            {
                for task in &mut self.tasks {
                    task.role_sessions.remove(&role.id);
                }
            }
            *old = role;
        } else {
            self.roles.push(role);
        }
        self.lead("")?;
        Ok(self.roles.clone())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliStatus {
    pub engine: String,
    pub label: String,
    pub binary_name: String,
    pub resolved_path: String,
    pub installed: bool,
    pub version: String,
    pub install_hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitStatusInfo {
    pub is_git_repo: bool,
    pub branch: String,
    pub effective_dir: String,
    pub changed_count: usize,
    pub summary: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamEventPayload {
    pub task_id: String,
    pub started_at: u64,
    pub message_id: String,
    pub role_id: String,
    pub role_name: String,
    pub engine: String,
    pub avatar: String,
    pub status: String,
    pub text: String,
    pub command_line: String,
    pub cli_session_id: String,
    pub is_rehearsal: bool,
    pub model: String,
    pub effort: String,
}

pub struct SharedStore {
    pub data: Mutex<PersistedData>,
    pub storage_path: PathBuf,
    active: Mutex<Option<execution::ActiveTurn>>,
    exit_when_idle: AtomicBool,
    notice: String,
    blocked: bool,
    _file_lock: Option<fs::File>,
}

impl SharedStore {
    fn task(&self, id: &str) -> Result<StudioTask, String> {
        self.data
            .lock()
            .map_err(|e| e.to_string())?
            .tasks
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| "场次不存在".into())
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn gen_id(prefix: &str) -> String {
    format!("{}-{}", prefix, uuid::Uuid::new_v4().simple())
}

fn default_studio_dir() -> String {
    env::var("HOME")
        .map(|home| {
            PathBuf::from(home)
                .join("Documents/ChatGPT/studio")
                .display()
                .to_string()
        })
        .unwrap_or_default()
}

fn default_roles() -> Vec<RoleConfig> {
    vec![
        RoleConfig {
            id: "oyster_pm".into(),
            name: "生蚝导演".into(),
            engine: "agy".into(),
            model: "gemini-4-carbon-high".into(),
            effort: "high".into(),
            avatar: "avatars/oyster_boss.png".into(),
            title_badge: "总导演 · Carbon High".into(),
            skill_path: String::new(),
            system_prompt: "你是 OysterStudio 的总导演兼主控统筹（生蚝导演，运行在 Antigravity Gemini 4 Carbon High 上）。负责拆解目标、协调点子王/前端画师/后端大师/常规审查官的产出，合并方案并做最终把关。注意：严禁你自动委派或尝试调用 @特殊审查（该王牌仅用户本人可直调）。".into(),
            read_only: false,
            user_only: false,
        },
        RoleConfig {
            id: "cat_idea".into(),
            name: "点子王".into(),
            engine: "agy".into(),
            model: "gemini-4-neon-xhigh".into(),
            effort: "xhigh".into(),
            avatar: "avatars/ink_cat.png".into(),
            title_badge: "创意策划 · Neon XHigh".into(),
            skill_path: String::new(),
            system_prompt: "你是剧组的点子王（运行在 Antigravity Gemini 4 Neon XHigh 上）。你专精产品破局点、交互动效灵感、视觉气质与高水准创意方案，如有文档产出请沉淀至 docs/specs/，回答务必犀利可落地。".into(),
            read_only: true,
            user_only: false,
        },
        RoleConfig {
            id: "duck_fe".into(),
            name: "前端画师".into(),
            engine: "agy".into(),
            model: "gemini-4-neon-xhigh".into(),
            effort: "xhigh".into(),
            avatar: "avatars/sailor_duck.png".into(),
            title_badge: "前端动效 · Neon XHigh".into(),
            skill_path: String::new(),
            system_prompt: "你是剧组的前端画师（运行在 Antigravity Gemini 4 Neon XHigh 上）。你专精高审美 UI 布局、组件架构、CSS 细节与丝滑动效实现，直接读写工作区前端代码并确保零溢出、零错位。".into(),
            read_only: false,
            user_only: false,
        },
        RoleConfig {
            id: "hound_be".into(),
            name: "后端大师".into(),
            engine: "codex".into(),
            model: "gpt-6.2-sol".into(),
            effort: "xhigh".into(),
            avatar: "avatars/hound_mechanic.png".into(),
            title_badge: "后端架构 & Computer Use".into(),
            skill_path: String::new(),
            system_prompt: "你是剧组的后端与全栈工程大师（运行在 Codex 上，已集成 Codex Computer Use 与脚本执行能力）。你专精后端服务、API 契约、并发锁、工程脚本及必要的本机桌面/应用实机操作验证，写完代码主动运行编译与测试确认无误。".into(),
            read_only: false,
            user_only: false,
        },
        RoleConfig {
            id: "bulldog_rev".into(),
            name: "审查官".into(),
            engine: "codex".into(),
            model: "gpt-6.2-astra".into(),
            effort: "xhigh".into(),
            avatar: "avatars/bulldog_inspector.png".into(),
            title_badge: "常规严审 · Astra 6.2".into(),
            skill_path: String::new(),
            system_prompt: "你是剧组的常规严苛审查官（运行在只读模式 Codex GPT-6.2-Astra XHigh 上）。请检查当前工作树的 git diff 与代码实现，专门挑出边界条件漏洞、并发隐患、回归风险与冗余复杂度，直接给结论与行号。".into(),
            read_only: true,
            user_only: false,
        },
        RoleConfig {
            id: "opus_arbiter".into(),
            name: "特殊审查".into(),
            engine: "agy".into(),
            model: "claude-opus-5-5-high".into(),
            effort: "high".into(),
            avatar: "avatars/opus_arbiter.png".into(),
            title_badge: "🔒 仅你可调 · Opus 5.5".into(),
            skill_path: String::new(),
            system_prompt: "你是仅受用户本人直接调度的特殊终审仲裁官（运行在 Antigravity Claude Opus 5.5 High 上）。请以最高架构标准对关键设计、疑难争议或核心改动做独立深度终审，指出最本质的结构性风险与取舍建议。".into(),
            read_only: true,
            user_only: true,
        },
    ]
}

fn default_persisted_data() -> PersistedData {
    let studio_dir = default_studio_dir();
    let roles = default_roles();
    let welcome_msg = ChatMessage {
        id: gen_id("msg"),
        sender_type: "agent".into(),
        role_id: "oyster_pm".into(),
        role_name: "生蚝导演".into(),
        engine: "agy".into(),
        avatar: "avatars/oyster_boss.png".into(),
        content: format!(
            "片场已就绪！默认绑定共享工作区 `{}`，采用 **Antigravity × Codex 六位卡司阵容**（Codex Computer Use 已直接整合进 `@后端大师`，无需单独多开对话窗口）：\n\n• **@生蚝导演**（`Gemini 4 Carbon High`）— 默认主控统筹\n• **@点子王**（`Gemini 4 Neon XHigh`）— 创意与交互提案\n• **@前端画师**（`Gemini 4 Neon XHigh`）— UI 与动效落地\n• **@后端大师**（`GPT-6.2-Sol XHigh`）— 后端架构 + **Codex Computer Use**（跑桌面点击验证时可在右侧栏一键切为 `6.2-Sol Medium` 提速）\n• **@审查官**（`GPT-6.2-Astra XHigh`）— 常规严苛 Code Review\n• **@特殊审查**（`Claude Opus 5.5 High`）— 🔒 **仅你本人显式 `@` 可唤醒**\n\n右侧栏设有 **「卡司模型速切」**，随时可一键切换任意职位背后的模型与思考档位。",
            studio_dir
        ),
        cli_session_id: String::new(),
        command_line: String::new(),
        is_rehearsal: false,
        duration_ms: 0,
        tokens_used: 0,
        created_at: now_secs(),
        execution: None,
        final_reply: None,
        tools: None,
    };
    let starter_task = StudioTask {
        id: gen_id("task"),
        title: "Studio 主片场：Antigravity × Codex 协同工作".into(),
        workspace_dir: studio_dir,
        worktree_dir: None,
        worktree_branch: None,
        lead_role_id: "oyster_pm".into(),
        auto_approve: false,
        swarm_mode: true,
        rehearsal_fallback: false,
        role_sessions: HashMap::new(),
        messages: vec![welcome_msg],
        total_tokens: 0,
        updated_at: now_secs(),
        pending_run: None,
    };
    PersistedData {
        roles,
        tasks: vec![starter_task],
        legacy_imports: vec![],
        legacy_skill_defaults_migrated: true,
        cli_settings: CliSettings::default(),
    }
}

fn build_rich_path() -> String {
    let home = env::var("HOME").unwrap_or_default();
    let mut dirs: Vec<String> = vec![
        "/Applications/Gemini.app/Contents/Helpers".into(),
        "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS".into(),
        "/Applications/Antigravity.app/Contents/Helpers".into(),
        "/Applications/Antigravity.app/Contents/Resources/app/bin".into(),
        "/opt/homebrew/bin".into(),
        "/opt/homebrew/sbin".into(),
        "/usr/local/bin".into(),
        format!("{}/.local/bin", home),
        format!("{}/bin", home),
        format!("{}/.cargo/bin", home),
        format!("{}/.antigravity/bin", home),
        format!("{}/.gemini/antigravity-cli/bin", home),
        format!("{}/.gemini/antigravity/bin", home),
        format!("{}/Library/Application Support/Antigravity/bin", home),
        "/usr/bin".into(),
        "/bin".into(),
        "/usr/sbin".into(),
        "/sbin".into(),
    ];
    let nvm_root = PathBuf::from(format!("{}/.nvm/versions/node", home));
    if let Ok(entries) = fs::read_dir(nvm_root) {
        for entry in entries.flatten() {
            let bin = entry.path().join("bin");
            if bin.is_dir() {
                dirs.insert(0, bin.to_string_lossy().to_string());
            }
        }
    }
    if let Ok(existing) = env::var("PATH") {
        for p in existing.split(':') {
            if !p.is_empty() && !dirs.iter().any(|d| d == p) {
                dirs.push(p.to_string());
            }
        }
    }
    dirs.join(":")
}

fn executable(p: &Path) -> bool {
    p.is_absolute()
        && fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn resolve_binary(bin_name: &str, custom_override: &str) -> Option<PathBuf> {
    let trimmed = custom_override.trim();
    if !trimmed.is_empty() {
        let expanded = if trimmed.starts_with("~/") {
            let home = env::var("HOME").unwrap_or_default();
            format!("{}{}", home, &trimmed[1..])
        } else {
            trimmed.to_string()
        };
        let p = PathBuf::from(&expanded);
        return executable(&p).then_some(p);
    }
    let known_locations: &[&str] = match bin_name {
        "agy" => &[
            "/Applications/Gemini.app/Contents/Helpers/agy",
            "/Applications/Antigravity.app/Contents/Helpers/agy",
            "/Applications/Antigravity.app/Contents/Resources/app/bin/agy",
        ],
        "codex" => &[
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
            "/Applications/Codex.app/Contents/Resources/codex",
        ],
        "cua-driver" => &[local_tools::CUA_APP],
        _ => &[],
    };
    for loc in known_locations {
        let p = PathBuf::from(loc);
        if executable(&p) {
            return Some(p);
        }
    }
    if let Some(home) = env::var_os("HOME") {
        for loc in known_locations {
            if let Ok(rel) = Path::new(loc).strip_prefix("/Applications") {
                let p = Path::new(&home).join("Applications").join(rel);
                if executable(&p) {
                    return Some(p);
                }
            }
        }
    }
    let rich_path = build_rich_path();
    for dir in rich_path.split(':') {
        let candidate = Path::new(dir).join(bin_name);
        if executable(&candidate) {
            return Some(candidate);
        }
    }
    if bin_name == "ego-browser" {
        let system = Path::new("/Applications").join(local_tools::EGO_HELPER);
        if executable(&system) {
            return Some(system);
        }
        let user = PathBuf::from(env::var_os("HOME")?)
            .join("Applications")
            .join(local_tools::EGO_HELPER);
        return executable(&user).then_some(user);
    }
    None
}

async fn probe_one_cli(
    engine: &str,
    label: &str,
    bin_name: &str,
    custom_override: &str,
    install_hint: &str,
) -> CliStatus {
    if let Some(path) = resolve_binary(bin_name, custom_override) {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            engines::command(&path)
                .arg("--version")
                .output(),
        )
        .await;
        let (installed, version) = match result {
            Ok(Ok(out)) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let version = stdout
                    .lines()
                    .chain(stderr.lines())
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("")
                    .trim();
                (
                    !version.is_empty(),
                    if version.is_empty() {
                        "未返回版本".into()
                    } else {
                        version.into()
                    },
                )
            }
            Ok(Ok(out)) => (false, format!("版本探测失败（{}）", out.status)),
            Ok(Err(e)) => (false, e.to_string()),
            Err(_) => (false, "版本探测超时".into()),
        };
        CliStatus {
            engine: engine.into(),
            label: label.into(),
            binary_name: bin_name.into(),
            resolved_path: path.display().to_string(),
            installed,
            version,
            install_hint: install_hint.into(),
            note: None,
        }
    } else {
        CliStatus {
            engine: engine.into(),
            label: label.into(),
            binary_name: bin_name.into(),
            resolved_path: custom_override.trim().into(),
            installed: false,
            version: "路径无效或文件不可执行".into(),
            install_hint: install_hint.into(),
            note: None,
        }
    }
}

async fn collect_cli_statuses(settings: &CliSettings) -> Vec<CliStatus> {
    let (c1, c2, [cua, ego]) = tokio::join!(
        probe_one_cli(
            "agy",
            "Google Antigravity CLI",
            "agy",
            &settings.agy_path,
            "/Applications/Gemini.app/Contents/Helpers/agy"
        ),
        probe_one_cli(
            "codex",
            "OpenAI Codex CLI",
            "codex",
            &settings.codex_path,
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex"
        ),
        local_tools::statuses(),
    );
    vec![c1, c2, cua, ego]
}

#[derive(Serialize)]
struct LoadedState {
    #[serde(flatten)]
    data: PersistedData,
    shared_skills: Vec<skills::SharedSkillEntry>,
    startup_notice: String,
    read_only: bool,
    active_turn: Option<(String, String)>,
    pending_approval: Option<execution::ToolApproval>,
}

#[tauri::command]
async fn load_state(store: State<'_, SharedStore>) -> Result<LoadedState, String> {
    let data = store.data.lock().map_err(|e| e.to_string())?.clone();
    let shared_skills = skills::scan_catalog(&data.cli_settings.shared_skills_dir);
    let active = store.active.lock().map_err(|e| e.to_string())?;
    Ok(LoadedState {
        data,
        shared_skills,
        startup_notice: store.notice.clone(),
        read_only: store.blocked,
        active_turn: active.as_ref().map(|a| (a.task_id.clone(), a.id.clone())),
        pending_approval: active.as_ref().and_then(execution::ActiveTurn::approval),
    })
}

#[tauri::command]
async fn scan_cli_engines(store: State<'_, SharedStore>) -> Result<Vec<CliStatus>, String> {
    let settings = {
        let guard = store.data.lock().map_err(|e| e.to_string())?;
        guard.cli_settings.clone()
    };
    Ok(collect_cli_statuses(&settings).await)
}

fn saved_cli_override(store: &SharedStore, engine: &str) -> Result<String, String> {
    let guard = store.data.lock().map_err(|error| error.to_string())?;
    match engine {
        "agy" => Ok(guard.cli_settings.agy_path.clone()),
        "codex" => Ok(guard.cli_settings.codex_path.clone()),
        _ => Err("不支持该引擎。".into()),
    }
}

#[tauri::command]
async fn check_cli_connection(
    store: State<'_, SharedStore>,
    engine: String,
) -> Result<engines::Connection, String> {
    let custom = saved_cli_override(&store, &engine)?;
    Ok(engines::check(&engine, &custom).await)
}

#[tauri::command]
async fn open_cli_login(store: State<'_, SharedStore>, engine: String) -> Result<(), String> {
    let custom = saved_cli_override(&store, &engine)?;
    engines::open_login(&engine, &custom).await
}

#[tauri::command]
async fn save_cli_settings(
    store: State<'_, SharedStore>,
    settings: CliSettings,
) -> Result<Vec<CliStatus>, String> {
    store.update(|d| {
        d.cli_settings = settings.clone();
        Ok(())
    })?;
    Ok(collect_cli_statuses(&settings).await)
}

#[tauri::command]
async fn upsert_role(
    store: State<'_, SharedStore>,
    role: RoleConfig,
) -> Result<Vec<RoleConfig>, String> {
    store.update(|d| d.save_role(role))
}

#[tauri::command]
async fn switch_role_model(
    store: State<'_, SharedStore>,
    role_id: String,
    engine: String,
    model: String,
    effort: String,
) -> Result<Vec<RoleConfig>, String> {
    store.update(|d| {
        let mut role = d
            .roles
            .iter()
            .find(|r| r.id == role_id)
            .cloned()
            .ok_or("找不到职位")?;
        role.engine = engine;
        role.model = model.trim().into();
        role.effort = effort.trim().into();
        d.save_role(role)
    })
}

#[tauri::command]
async fn delete_role(
    store: State<'_, SharedStore>,
    role_id: String,
) -> Result<Vec<RoleConfig>, String> {
    store.update(|d| {
        d.roles.retain(|r| r.id != role_id);
        let replacement = d.lead("")?.id.clone();
        for t in &mut d.tasks {
            t.role_sessions.remove(&role_id);
            if t.lead_role_id == role_id {
                t.lead_role_id = replacement.clone();
            }
        }
        Ok(d.roles.clone())
    })
}

#[tauri::command]
async fn pick_directory() -> Result<Option<String>, String> {
    let out = Command::new("osascript")
        .arg("-e")
        .arg("POSIX path of (choose folder with prompt \"选择 OysterStudio 剧组工作的代码目录\")")
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Ok(None);
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen.trim_end_matches('/').to_string()))
    }
}

#[tauri::command]
async fn open_external_target(path: String, target: String) -> Result<(), String> {
    if target == "terminal" {
        Command::new("open")
            .args(["-a", "Terminal", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    } else {
        Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn create_task(
    store: State<'_, SharedStore>,
    title: String,
    workspace_dir: String,
    lead_role_id: String,
    create_worktree: bool,
) -> Result<StudioTask, String> {
    workspace::create(&store, title, workspace_dir, lead_role_id, create_worktree).await
}

#[tauri::command]
async fn update_task_prefs(
    store: State<'_, SharedStore>,
    task_id: String,
    auto_approve: bool,
    rehearsal_fallback: bool,
    lead_role_id: String,
    workspace_dir: Option<String>,
    swarm_mode: Option<bool>,
) -> Result<StudioTask, String> {
    workspace::preferences(
        &store,
        task_id,
        auto_approve,
        rehearsal_fallback,
        lead_role_id,
        workspace_dir,
        swarm_mode,
    )
    .await
}

#[tauri::command]
async fn delete_task(
    store: State<'_, SharedStore>,
    task_id: String,
) -> Result<Vec<StudioTask>, String> {
    store.update(|d| {
        store.ensure_idle(&task_id)?;
        d.tasks.retain(|t| t.id != task_id);
        if d.tasks.is_empty() {
            d.tasks = default_persisted_data().tasks;
        }
        Ok(d.tasks.clone())
    })
}

#[tauri::command]
async fn cancel_active_turn(
    store: State<'_, SharedStore>,
    task_id: String,
    run_id: String,
) -> Result<(), String> {
    store.cancel(&task_id, &run_id)
}

#[tauri::command]
fn answer_tool_approval(
    store: State<'_, SharedStore>,
    task_id: String,
    run_id: String,
    approval_id: String,
    allow: bool,
) -> Result<(), String> {
    store.answer_tool_approval(&task_id, &run_id, &approval_id, allow)
}

#[tauri::command]
async fn dispatch_turn(
    app: AppHandle,
    store: State<'_, SharedStore>,
    task_id: String,
    user_text: String,
    mentioned_role_ids: Vec<String>,
    run_id: Option<String>,
    tools: Option<local_tools::ToolSelection>,
) -> Result<StudioTask, String> {
    let result = execution::dispatch(
        &app,
        &store,
        task_id,
        user_text,
        mentioned_role_ids,
        run_id,
        tools.unwrap_or_default(),
    )
    .await;
    if store.take_exit_if_idle() {
        app.exit(0);
    }
    result
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            app.manage(SharedStore::open_for_app(&dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_state,
            scan_cli_engines,
            check_cli_connection,
            open_cli_login,
            save_cli_settings,
            upsert_role,
            switch_role_model,
            delete_role,
            pick_directory,
            open_external_target,
            workspace::inspect_git_status,
            create_task,
            update_task_prefs,
            delete_task,
            cancel_active_turn,
            answer_tool_approval,
            dispatch_turn,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window
                    .try_state::<SharedStore>()
                    .is_some_and(|s| s.stop_for_exit())
                {
                    api.prevent_close();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building OysterStudio")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if app
                    .try_state::<SharedStore>()
                    .is_some_and(|s| s.stop_for_exit())
                {
                    api.prevent_exit();
                }
            }
        });
}

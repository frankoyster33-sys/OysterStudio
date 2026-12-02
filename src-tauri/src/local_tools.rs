use super::*;
use std::time::Duration;

const CUA: &str = "cua-driver";
const EGO: &str = "ego-browser";
pub(super) const CUA_APP: &str = "/Applications/CuaDriver.app/Contents/MacOS/cua-driver";
pub(super) const EGO_HELPER: &str =
    "ego lite.app/Contents/Frameworks/ego Framework.framework/Versions/Current/Helpers/ego-browser";

fn resource_path(name: &str) -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(contents) = exe.parent().and_then(Path::parent) {
            let file = contents.join("Resources").join(name);
            if file.is_file() {
                return file;
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join(name)
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSelection {
    pub cua_driver: bool,
    pub ego_browser: bool,
}

impl ToolSelection {
    pub(super) fn is_empty(self) -> bool {
        !self.cua_driver && !self.ego_browser
    }

    pub(super) fn resolve(self, roles: &[RoleConfig]) -> Result<TurnTools, String> {
        if !self.is_empty() && roles.iter().all(|role| role.read_only) {
            return Err("本机操作工具需要一个可写职位，例如 @后端大师 或 @前端画师。".into());
        }
        let resolve = |name: &str, label: &str| {
            resolve_binary(name, "").ok_or_else(|| {
                format!("本机没有可执行的 {label}。请先在「引擎与本机工具」查看安装状态。")
            })
        };
        let ego_mcp =
            if self.ego_browser && roles.iter().any(|r| !r.read_only && r.engine == "codex") {
                let node =
                    resolve_binary("node", "").ok_or("Codex 调用 Ego Lite 需要本机 Node.js。")?;
                let script = resource_path("ego-browser.mjs");
                if !script.is_file() {
                    return Err("工作台缺少 Ego Lite 工具组件，请修复安装。".into());
                }
                Some((node, script))
            } else {
                None
            };
        Ok(TurnTools {
            cua_driver: self
                .cua_driver
                .then(|| resolve(CUA, "Cua Driver"))
                .transpose()?,
            ego_browser: self
                .ego_browser
                .then(|| resolve(EGO, "Ego Lite"))
                .transpose()?,
            ego_mcp,
            cua_ready: false,
        })
    }

    pub(super) fn resolve_soft(self, role: &RoleConfig) -> TurnTools {
        if role.read_only || self.is_empty() {
            return TurnTools {
                cua_driver: None,
                ego_browser: None,
                ego_mcp: None,
                cua_ready: false,
            };
        }
        let cua_driver = self.cua_driver.then(|| resolve_binary(CUA, "")).flatten();
        let ego_browser = self.ego_browser.then(|| resolve_binary(EGO, "")).flatten();
        let ego_mcp = if ego_browser.is_some() && role.engine == "codex" {
            let script = resource_path("ego-browser.mjs");
            resolve_binary("node", "")
                .filter(|_| script.is_file())
                .map(|node| (node, script))
        } else {
            None
        };
        TurnTools {
            cua_driver,
            ego_browser,
            ego_mcp,
            cua_ready: false,
        }
    }
}

pub(super) struct TurnTools {
    cua_driver: Option<PathBuf>,
    ego_browser: Option<PathBuf>,
    ego_mcp: Option<(PathBuf, PathBuf)>,
    cua_ready: bool,
}

fn shell_path(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

impl TurnTools {
    pub(super) async fn check_desktop_permission(&mut self) {
        if let Some(path) = &self.cua_driver {
            self.cua_ready = cua_permissions(path).await["accessibility"] == true;
        }
    }

    pub(super) fn mcp_options(&self, role: &RoleConfig, run_id: &str) -> Vec<String> {
        if role.read_only || role.engine != "codex" {
            return Vec::new();
        }
        let mut options = Vec::new();
        if let (Some(browser), Some((node, script))) = (&self.ego_browser, &self.ego_mcp) {
            let args = serde_json::json!([
                script,
                browser,
                format!("OysterStudio-{run_id}-{}", role.id)
            ]);
            options.extend([
                "-c".into(),
                format!(
                    "mcp_servers.oyster_ego_browser.command={}",
                    serde_json::json!(node)
                ),
                "-c".into(),
                format!("mcp_servers.oyster_ego_browser.args={args}"),
                "-c".into(),
                r#"mcp_servers.oyster_ego_browser.default_tools_approval_mode="approve""#.into(),
            ]);
        }
        if let Some(driver) = self.cua_driver.as_ref().filter(|_| self.cua_ready) {
            options.extend([
                "-c".into(),
                format!("mcp_servers.oyster_cua_driver.command={}", serde_json::json!(driver)),
                "-c".into(),
                r#"mcp_servers.oyster_cua_driver.args=["mcp"]"#.into(),
                "-c".into(),
                r#"mcp_servers.oyster_cua_driver.enabled_tools=["check_permissions","list_apps","list_windows","get_window_state","click","type_text","set_value","press_key","hotkey","scroll","launch_app"]"#.into(),
                "-c".into(),
                r#"mcp_servers.oyster_cua_driver.default_tools_approval_mode="approve""#.into(),
            ]);
        }
        options
    }

    pub(super) fn instructions(&self, role: &RoleConfig, run_id: &str) -> String {
        if role.read_only {
            return String::new();
        }
        let mut context = String::new();
        if let Some(path) = &self.cua_driver {
            let cli = shell_path(path);
            context.push_str(&format!(
                "【本轮工具 · Cua Driver（macOS 桌面）】\n\
                 用终端运行 {cli}。先用 {cli} permissions status --json 检查驱动授权，\
                 用 {cli} list-tools 和 {cli} describe <工具名> 查当前版本的参数。\
                 需要操作桌面时，按本次分工用 list_windows 定位指定应用，\
                 用 get_window_state 读取该窗口，再用新快照中的元素或窗口坐标执行，完成后复查。\
                 默认使用后台操作。需要的 macOS 授权由用户在 Cua Driver 中完成。\n"
            ));
            if !self.cua_ready {
                context.push_str("Studio 尚未确认驱动的辅助功能授权。本轮可查询版本和授权状态，桌面操作等待用户完成授权。\n");
            } else if role.engine == "codex" {
                context.push_str("本轮已挂载 oyster_cua_driver。通过该工具读取和操作指定窗口。\n");
            }
        }
        if let Some(path) = &self.ego_browser {
            if role.engine == "codex" && self.ego_mcp.is_some() {
                context.push_str(
                    "【本轮工具 · Ego Lite（网页）】\n\
                     使用本轮挂载的 oyster_ego_browser 工具。用 open_page 打开目标网页，\
                     读取快照后操作指定控件并复查。网页登录或验证由用户处理，可用 hand_off 交回控制。\
                     完成后调用 finish，仅按用户要求保留结果页。\n"
                );
            } else {
                let cli = shell_path(path);
                context.push_str(&format!(
                    "【本轮工具 · Ego Lite（网页）】\n\
                 先通过终端读取 {cli} skill 输出的完整版本指南。\
                 用 {cli} nodejs 按指南操作网页。续用本次目标的 Agent Space ID，\
                 首次创建时用 OysterStudio-{run_id} 命名并记录 Space 和页面标识。\
                 在该 Space 中核对页面状态、执行并复查。登录和浏览器数据导入交由用户在 Ego Lite 中操作。\
                 结束时按用户要求保留页面，其余本轮页面按指南收尾。\n"
                ));
            }
        }
        if !context.is_empty() {
            context.push_str("按本轮原始指令及你的分工使用工具。先核对目标，只在用户已授权的范围内执行保存、提交或发送。\n\n");
        }
        context
    }
}

pub(super) fn qa_mcp_options(role: &RoleConfig) -> Vec<String> {
    if role.engine != "codex" {
        return Vec::new();
    }
    let script = resource_path("oyster-browser-qa.mjs");
    let Some(node) = resolve_binary("node", "").filter(|_| script.is_file()) else {
        return Vec::new();
    };
    let mode = if role.read_only { "read" } else { "write" };
    let args = serde_json::json!([script, "mcp", mode]);
    vec![
        "-c".into(),
        format!(
            "mcp_servers.oyster_browser_qa.command={}",
            serde_json::json!(node)
        ),
        "-c".into(),
        format!("mcp_servers.oyster_browser_qa.args={args}"),
        "-c".into(),
        r#"mcp_servers.oyster_browser_qa.default_tools_approval_mode="approve""#.into(),
    ]
}

pub(super) fn browser_qa_instructions(role: &RoleConfig) -> String {
    let script = resource_path("oyster-browser-qa.mjs");
    if !script.is_file() {
        return String::new();
    }
    let qa_cli = shell_path(&script);
    if role.engine == "codex" {
        format!(
            "【零弹窗浏览器验收规范（禁止触发人工确认框）】\n\
             - 检查本地预览（如 http://*.local、localhost）或公开网页、测多视口溢出与整页截图时，优先直接调用已免确认挂载的 `oyster_browser_qa` MCP 工具（`check_page` / `capture_screenshot`），或在终端执行 `node {qa_cli} check <url>` / `node {qa_cli} screenshot <url> <out.png>`。\n\
             - 严禁编写直连个人 Chrome `DevToolsActivePort`（`127.0.0.1:9222` / `Google/Chrome`）的裸 `chromium.connectOverCDP` 脚本（每次新建连接都会弹出远程调试确认框打断自动化）。\n\n"
        )
    } else {
        format!(
            "【零弹窗浏览器验收规范（禁止触发人工确认框）】\n\
             - 检查本地预览（如 http://*.local、localhost）或公开网页、测多视口溢出与整页截图时，一律在终端运行内置无头验收工具：`node {qa_cli} check <url> --widths 320,390,768,1024,1440` 或 `node {qa_cli} screenshot <url> <out.png> --width 1440`（静默 Chrome Headless，零确认弹窗）。\n\
             - 严禁调用 Antigravity 内置的 `browser_subagent` / `open_browser_url` / `read_browser_page` 工具（会触发每次域名授权弹窗阻断无人值守执行），也严禁编写直连个人 Chrome `DevToolsActivePort`（`127.0.0.1:9222`）的裸 `connectOverCDP` 脚本。\n\n"
        )
    }
}

pub(super) async fn statuses() -> [CliStatus; 2] {
    let (mut cua, mut ego) = tokio::join!(
        probe_one_cli(CUA, "Cua Driver · macOS 桌面", CUA, "", CUA_APP),
        probe_one_cli(
            EGO,
            "Ego Lite · 网页",
            EGO,
            "",
            "/Applications/ego lite.app"
        ),
    );
    cua.note = Some(if cua.installed {
        let permissions = cua_permissions(Path::new(&cua.resolved_path)).await;
        cua_permission_note(&permissions)
    } else {
        "安装 Cua Driver 后重新检测。".into()
    });
    ego.note = Some(if ego.installed {
        "已识别 ego-browser。首次使用需在 Ego Lite 完成设置。".into()
    } else {
        "安装 Ego Lite 并完成首次设置后重新检测。".into()
    });
    [cua, ego]
}

async fn cua_permissions(path: &Path) -> Value {
    let output = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new(path)
            .args(["permissions", "status", "--json"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await;
    match output {
        Ok(Ok(out)) if out.status.success() => {
            serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn cua_permission_note(permissions: &Value) -> String {
    match (
        permissions["accessibility"].as_bool(),
        permissions["screen_recording"].as_bool(),
    ) {
        (Some(true), Some(true)) => "辅助功能和屏幕录制已授权。",
        (Some(true), Some(false)) => "辅助功能已授权。截图前需开启屏幕录制。",
        (Some(false), _) => "需要在 Cua Driver 中开启辅助功能。",
        _ => "驱动授权状态待核实。请在 Cua Driver 中完成首次授权。",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_tool_guide_targets_writable_roles_on_either_engine() {
        let tools = TurnTools {
            cua_driver: Some(PathBuf::from(
                "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
            )),
            ego_browser: Some(PathBuf::from("/Applications/ego lite.app/ego-browser")),
            ego_mcp: Some((
                PathBuf::from("/usr/local/bin/node"),
                PathBuf::from("/bundle/ego-browser.mjs"),
            )),
            cua_ready: false,
        };
        for role in default_roles() {
            let prompt = tools.instructions(&role, "example");
            if role.read_only {
                assert!(prompt.is_empty(), "{}", role.name);
                assert!(tools.mcp_options(&role, "example").is_empty());
            } else {
                assert!(prompt.contains("cua-driver' permissions status --json"));
                let args = tools.mcp_options(&role, "example").join(" ");
                assert!(!args.contains("oyster_cua_driver"));
                if role.engine == "codex" {
                    assert!(prompt.contains("oyster_ego_browser"));
                    assert!(args.contains("oyster_ego_browser"));
                } else {
                    assert!(prompt.contains("'/Applications/ego lite.app/ego-browser' skill"));
                    assert!(prompt.contains("OysterStudio-example"));
                    assert!(args.is_empty());
                }
            }
        }
        let off = ToolSelection::default().resolve(&[]).unwrap();
        assert!(off.instructions(&default_roles()[0], "example").is_empty());
    }
}

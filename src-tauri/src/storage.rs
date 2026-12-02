use super::*;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;

const CURRENT: &str = "oysterstudio_state_v3.json";
const DIRECTOR_PROMPT_PREFIX: &str = "你是 OysterStudio 的总导演兼主控统筹（生蚝导演，运行在 Antigravity Gemini 4 Carbon High 上）。负责拆解目标、协调点子王/前端画师/后端大师/";
const DIRECTOR_PROMPT_SUFFIX: &str = "/常规审查官的产出，合并方案并做最终把关。注意：严禁你自动委派或尝试调用 @特殊审查（该王牌仅用户本人可直调）。";
const OLD_BACKEND: &str = "你是剧组的后端大师（运行在 Codex GPT-6.2-Sol XHigh 上）。你专精后端服务、API 契约、并发锁、数据结构与工程稳健性，写完代码主动运行编译与测试确认无误。";

fn retired_role(id: &str) -> bool {
    matches!(id, "owl_res" | "trade_quote" | "seo_v6")
}

fn update_shipped_prompts(roles: &mut [RoleConfig]) -> bool {
    let mut changed = false;
    for role in roles {
        let old_director = role.id == "oyster_pm"
            && role.system_prompt.starts_with(DIRECTOR_PROMPT_PREFIX)
            && role.system_prompt.ends_with(DIRECTOR_PROMPT_SUFFIX);
        if old_director || (role.id == "hound_be" && role.system_prompt == OLD_BACKEND) {
            if let Some(default) = default_roles().into_iter().find(|r| r.id == role.id) {
                if role.system_prompt != default.system_prompt {
                    role.system_prompt = default.system_prompt;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn read_state(path: &Path) -> io::Result<PersistedData> {
    serde_json::from_reader(File::open(path)?).map_err(io::Error::other)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("缺少状态文件目录"))?;
    let tmp = parent.join(gen_id(".oyster-tmp"));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn save_state(path: &Path, data: &PersistedData) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(data).map_err(io::Error::other)?;
    match fs::read(path) {
        Ok(previous) => {
            // Never rotate damaged data into the last known-good backup.
            serde_json::from_slice::<PersistedData>(&previous).map_err(io::Error::other)?;
            atomic_write(&path.with_extension("json.bak"), &previous)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    atomic_write(path, &bytes)
}

fn untouched_starter(task: &StudioTask) -> bool {
    if task.messages.len() != 1
        || !task.role_sessions.is_empty()
        || task.worktree_dir.is_some()
        || task.lead_role_id != "oyster_pm"
    {
        return false;
    }
    let msg = &task.messages[0];
    if msg.role_id != "oyster_pm" || msg.sender_type != "agent" || !msg.command_line.is_empty() {
        return false;
    }
    (task.title == "Studio 主片场：Antigravity × Codex 协同工作"
        && task.workspace_dir == default_studio_dir()
        && msg.content.starts_with("片场已切换为")
        && !task.rehearsal_fallback)
        || (task.title == "首场试拍：多引擎剧组分工联调"
            && msg.content.starts_with("嘿！片场灯光就绪")
            && env::var("HOME").is_ok_and(|h| h == task.workspace_dir)
            && task.rehearsal_fallback)
}

fn import_legacy(data: &mut PersistedData, old: PersistedData, version: u8, existing: bool) {
    let defaults = default_roles();
    for role in old.roles {
        if retired_role(&role.id)
            || role.id == "raccoon_ops"
            || !matches!(role.engine.as_str(), "agy" | "codex")
        {
            continue;
        }
        if let Some(current) = data.roles.iter_mut().find(|r| r.id == role.id) {
            if version == 2 && !existing {
                current.engine = role.engine;
                current.model = role.model;
                current.effort = role.effort;
                current.read_only = role.read_only || current.id == "opus_arbiter";
                current.user_only = role.user_only || current.id == "opus_arbiter";
                if !role.skill_path.is_empty() {
                    current.skill_path = role.skill_path;
                }
                current.system_prompt = role.system_prompt;
                current.name = role.name;
                current.avatar = role.avatar;
            }
        } else if !defaults.iter().any(|r| r.id == role.id) {
            data.roles.push(role);
        }
    }
    for mut task in old.tasks {
        if data.tasks.iter().any(|t| t.id == task.id) {
            continue;
        }
        if untouched_starter(&task) {
            if version == 2 && !task.auto_approve {
                if let Some(t) = data.tasks.iter_mut().find(|t| {
                    t.title == task.title
                        && t.workspace_dir == task.workspace_dir
                        && t.messages.len() == 1
                        && t.messages[0].content.starts_with("片场已就绪")
                }) {
                    t.auto_approve = false;
                }
            }
            continue;
        }
        if !data
            .roles
            .iter()
            .any(|r| r.id == task.lead_role_id && !r.user_only)
        {
            task.lead_role_id = data.lead("").map(|r| r.id.clone()).unwrap_or_default();
        }
        // Old entries lack a verified execution directory. The original IDs stay in message history.
        task.role_sessions.clear();
        data.tasks.push(task);
    }
    if data.cli_settings.agy_path.is_empty() {
        data.cli_settings.agy_path = old.cli_settings.agy_path;
    }
    if data.cli_settings.codex_path.is_empty() {
        data.cli_settings.codex_path = old.cli_settings.codex_path;
    }
    if !existing && (version == 2 || !data.legacy_imports.contains(&2)) {
        data.cli_settings.paper_vignette = old.cli_settings.paper_vignette;
    }
}

impl SharedStore {
    pub(super) fn open_for_app(dir: &Path) -> Self {
        Self::open(dir).unwrap_or_else(|error| {
            let mut data = default_persisted_data();
            data.tasks.clear();
            Self {
                data: Mutex::new(data),
                storage_path: dir.join(CURRENT),
                active: Mutex::new(None),
                exit_when_idle: AtomicBool::new(false),
                notice: format!(
                    "无法打开工作台记录目录 {}。当前以只读方式启动。{error}",
                    dir.display()
                ),
                blocked: true,
                _file_lock: None,
            }
        })
    }

    pub(super) fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join("oysterstudio.lock"))?;
        let path = dir.join(CURRENT);
        let retained_lock = match lock.try_lock() {
            Ok(()) => Some(lock),
            Err(std::fs::TryLockError::WouldBlock) => None,
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        };
        let mut warnings = Vec::new();
        let mut blocked = retained_lock.is_none();
        if blocked {
            warnings.push("另一个工作台正在使用本机记录，本窗口仅可查看。".to_string());
        }
        let mut needs_save = false;
        let mut recovered = false;
        let exists = path.try_exists()?;
        let backup = path.with_extension("json.bak");
        let mut data = match read_state(&path) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !backup.try_exists()? => {
                needs_save = true;
                default_persisted_data()
            }
            Err(e) => match read_state(&backup) {
                Ok(data) => {
                    if !blocked {
                        if exists {
                            let copy = dir.join(format!("{}.json", gen_id("oysterstudio-damaged")));
                            fs::copy(&path, &copy)?;
                            warnings.push(format!("原始状态文件已保留在 {}。", copy.display()));
                        }
                        recovered = true;
                        needs_save = true;
                        warnings.push("已从上一次有效备份恢复工作台记录。".into());
                    }
                    data
                }
                Err(_) => {
                    blocked = true;
                    warnings.push(format!(
                        "无法读取 {}。原文件已保留，请恢复有效的 JSON 备份后重开。{}",
                        path.display(),
                        e
                    ));
                    let mut display = default_persisted_data();
                    display.tasks.clear();
                    display
                }
            },
        };
        if !blocked {
            for v in [2u8, 1] {
                if data.legacy_imports.contains(&v) {
                    continue;
                }
                let old_path = dir.join(format!("oysterstudio_state_v{v}.json"));
                match read_state(&old_path) {
                    Ok(old) => {
                        import_legacy(&mut data, old, v, exists || recovered);
                        data.legacy_imports.push(v);
                        needs_save = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => warnings.push(format!("旧版 v{v} 记录未能导入，原文件保留。{e}")),
                }
            }
            let role_count = data.roles.len();
            data.roles.retain(|r| !retired_role(&r.id));
            needs_save |= role_count != data.roles.len();
            needs_save |= update_shipped_prompts(&mut data.roles);
            if !data.legacy_skill_defaults_migrated {
                if skills::is_legacy_default_dir(&data.cli_settings.shared_skills_dir) {
                    data.cli_settings.shared_skills_dir.clear();
                }
                data.legacy_skill_defaults_migrated = true;
                needs_save = true;
            }
            let replacement = data.lead("").map(|r| r.id.clone()).unwrap_or_default();
            for task in &mut data.tasks {
                if retired_role(&task.lead_role_id) {
                    task.lead_role_id.clone_from(&replacement);
                    needs_save = true;
                }
                needs_save |= task.finish_interrupted();
                let before = task.role_sessions.len();
                task.role_sessions.retain(|rid, sid| {
                    !retired_role(rid)
                        && task.messages.iter().rev().any(|m| {
                            m.role_id == *rid
                                && m.cli_session_id == *sid
                                && m.execution.is_some()
                                && !m.is_rehearsal
                        })
                });
                needs_save |= before != task.role_sessions.len();
            }
            if needs_save {
                if recovered {
                    let bytes = serde_json::to_vec_pretty(&data).map_err(io::Error::other)?;
                    atomic_write(&path, &bytes)?;
                } else {
                    save_state(&path, &data)?;
                }
            }
        }
        Ok(Self {
            data: Mutex::new(data),
            storage_path: path,
            active: Mutex::new(None),
            exit_when_idle: AtomicBool::new(false),
            notice: warnings.join("\n"),
            blocked,
            _file_lock: retained_lock,
        })
    }

    pub(super) fn update<T>(
        &self,
        change: impl FnOnce(&mut PersistedData) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.blocked {
            return Err(self.notice.clone());
        }
        let mut guard = self.data.lock().map_err(|e| e.to_string())?;
        let mut next = guard.clone();
        let result = change(&mut next)?;
        save_state(&self.storage_path, &next)
            .map_err(|e| format!("记录保存失败，变更未提交。{e}"))?;
        *guard = next;
        Ok(result)
    }
}

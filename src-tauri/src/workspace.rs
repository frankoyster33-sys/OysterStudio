use super::*;
use std::process::Output;

fn directory(raw: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err("请选择绝对路径的工作目录".into());
    }
    let dir = fs::canonicalize(path).map_err(|e| format!("工作目录不可用：{raw}。{e}"))?;
    if !dir.is_dir() {
        return Err(format!("不是目录：{raw}"));
    }
    Ok(dir)
}

async fn git(dir: &Path, args: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .current_dir(dir)
        .env("PATH", build_rich_path())
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("无法启动 Git：{e}"))
}

async fn git_text(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git(dir, args).await?;
    if !out.status.success() {
        return Err(format!(
            "Git {} 失败：{}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim_end_matches(['\r', '\n'])
        .into())
}

pub(super) async fn effective_directory(task: &StudioTask) -> Result<PathBuf, String> {
    let base = directory(&task.workspace_dir)?;
    let Some(raw) = &task.worktree_dir else {
        return Ok(base);
    };
    let tree = directory(raw)?;
    let top = git_text(&tree, &["rev-parse", "--show-toplevel"]).await?;
    let common = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let original = git_text(&base, &common).await?;
    let actual = git_text(&tree, &common).await?;
    if tree != directory(&top)?
        || tree == base
        || directory(&original)? != directory(&actual)?
        || !tree.join(".git").is_file()
    {
        return Err("任务绑定的独立工作树与项目不符，请重新绑定工作目录".into());
    }
    Ok(tree)
}

#[tauri::command]
pub(super) async fn inspect_git_status(dir: String) -> Result<GitStatusInfo, String> {
    let path = directory(&dir)?;
    let inside = git(&path, &["rev-parse", "--is-inside-work-tree"]).await?;
    if !inside.status.success() {
        let reason = String::from_utf8_lossy(&inside.stderr);
        if !reason.contains("not a git repository") {
            return Err(reason.trim().to_string());
        }
        return Ok(GitStatusInfo {
            is_git_repo: false,
            branch: "普通文件夹".into(),
            effective_dir: dir,
            changed_count: 0,
            summary: "当前目录未使用 Git".into(),
            files: vec![],
        });
    }
    let head = git(&path, &["symbolic-ref", "--short", "-q", "HEAD"]).await?;
    let branch = if head.status.success() {
        String::from_utf8_lossy(&head.stdout).trim().into()
    } else {
        git_text(&path, &["rev-parse", "--short", "HEAD"]).await?
    };
    let changes = git_text(
        &path,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    )
    .await?;
    let changed_count = changes.lines().count();
    let summary = if changed_count == 0 {
        "工作树干净 · 无未提交改动".into()
    } else {
        let stats = git_text(&path, &["diff", "--shortstat"]).await?;
        if stats.trim().is_empty() {
            format!("{changed_count} 个变更项")
        } else {
            format!("{changed_count} 个变更项 · {}", stats.trim())
        }
    };
    Ok(GitStatusInfo {
        is_git_repo: true,
        branch,
        effective_dir: dir,
        changed_count,
        summary,
        files: changes.lines().take(12).map(str::to_string).collect(),
    })
}

struct NewTree {
    root: PathBuf,
    path: String,
    branch: String,
    head: String,
}

impl NewTree {
    async fn create(base: &Path) -> Result<Self, String> {
        let root = PathBuf::from(
            git_text(base, &["rev-parse", "--show-toplevel"])
                .await
                .map_err(|e| {
                    format!(
                        "无法创建独立工作树。请选择已有提交的 Git 仓库，或取消隔离后创建场次。{e}"
                    )
                })?,
        );
        let head = git_text(&root, &["rev-parse", "--verify", "HEAD"]).await?;
        let parent = root
            .parent()
            .ok_or("项目根目录不能容纳相邻工作树")?
            .join(".oysterstudio-worktrees");
        fs::create_dir_all(&parent).map_err(|e| format!("无法创建工作树目录：{e}"))?;
        let name = root.file_name().ok_or("缺少仓库名称")?.to_string_lossy();
        let id = uuid::Uuid::new_v4().simple().to_string();
        let branch = format!("oyster/{id}");
        let path = parent.join(format!("{name}-{id}")).display().to_string();
        git_text(&root, &["worktree", "add", "-b", &branch, &path, &head]).await?;
        Ok(Self {
            root,
            path,
            branch,
            head,
        })
    }

    async fn rollback(&self) -> Result<(), String> {
        let current = git_text(&self.root, &["rev-parse", "--verify", &self.branch]).await?;
        if current != self.head {
            return Err(format!("分支已有新提交，已保留 {}", self.path));
        }
        git_text(&self.root, &["worktree", "remove", &self.path]).await?;
        // The old-value check prevents removing a branch advanced by another Git process.
        git_text(
            &self.root,
            &[
                "update-ref",
                "-d",
                &format!("refs/heads/{}", self.branch),
                &self.head,
            ],
        )
        .await?;
        Ok(())
    }
}

async fn finish_change(
    tree: Option<&NewTree>,
    result: Result<StudioTask, String>,
) -> Result<StudioTask, String> {
    if let (Some(tree), Err(cause)) = (tree, &result) {
        if let Err(cleanup) = tree.rollback().await {
            return Err(format!(
                "{cause}。工作树清理需要检查：{}。{cleanup}",
                tree.path
            ));
        }
    }
    result
}

pub(super) async fn create(
    store: &SharedStore,
    title: String,
    dir: String,
    lead: String,
    isolated: bool,
) -> Result<StudioTask, String> {
    let raw = if dir.trim().is_empty() {
        default_studio_dir()
    } else {
        dir.trim().to_string()
    };
    let base = directory(&raw)?;
    if store.blocked {
        return Err(store.notice.clone());
    }
    let tree = if isolated {
        Some(NewTree::create(&base).await?)
    } else {
        None
    };
    let result = store.update(|data| {
        let lead = data.lead(&lead)?.id.clone();
        let mut task = StudioTask {
            id: gen_id("task"),
            title: if title.trim().is_empty() {
                "未命名新场次".into()
            } else {
                title.trim().into()
            },
            workspace_dir: base.display().to_string(),
            worktree_dir: tree.as_ref().map(|t| t.path.clone()),
            worktree_branch: tree.as_ref().map(|t| t.branch.clone()),
            lead_role_id: lead,
            auto_approve: false,
            swarm_mode: true,
            rehearsal_fallback: false,
            pending_run: None,
            role_sessions: HashMap::new(),
            messages: vec![],
            total_tokens: 0,
            updated_at: now_secs(),
        };
        if let Some(t) = &tree {
            task.messages.push(ChatMessage::notice(format!(
                "已创建独立工作树 {}（{}）",
                t.path, t.branch
            )));
        }
        data.tasks.insert(0, task.clone());
        Ok(task)
    });
    finish_change(tree.as_ref(), result).await
}

pub(super) async fn preferences(
    store: &SharedStore,
    id: String,
    auto: bool,
    rehearsal: bool,
    lead: String,
    dir: Option<String>,
    swarm: Option<bool>,
) -> Result<StudioTask, String> {
    let original = store.task(&id)?;
    let target = dir
        .filter(|s| !s.trim().is_empty())
        .map(|s| directory(s.trim()))
        .transpose()?
        .filter(|p| {
            p != Path::new(&original.workspace_dir)
                && Some(p.as_path()) != original.worktree_dir.as_deref().map(Path::new)
        });
    if target.is_some() {
        store.ensure_idle(&id)?;
    }
    let tree = if let (Some(path), Some(_)) = (&target, &original.worktree_dir) {
        Some(NewTree::create(path).await?)
    } else {
        None
    };
    let result = store.update(|data| {
        let lead = data.lead(&lead)?.id.clone();
        let task = data.task_mut(&id)?;
        if let Some(base) = &target {
            store.ensure_idle(&id)?;
            if task.workspace_dir != original.workspace_dir
                || task.worktree_dir != original.worktree_dir
            {
                return Err("工作目录已被另一次操作更新，请刷新后重试".into());
            }
            let old = task.worktree_dir.clone();
            task.workspace_dir = base.display().to_string();
            task.worktree_dir = tree.as_ref().map(|t| t.path.clone());
            task.worktree_branch = tree.as_ref().map(|t| t.branch.clone());
            task.role_sessions.clear();
            let mut text = format!(
                "本场运行目录已改为 {}",
                task.worktree_dir.as_ref().unwrap_or(&task.workspace_dir)
            );
            if let Some(old) = old {
                text.push_str(&format!("。原工作树仍保存在 {old}"));
            }
            task.messages.push(ChatMessage::notice(text));
            task.auto_approve = false;
        } else {
            task.auto_approve = auto;
        }
        if let Some(sw) = swarm {
            task.swarm_mode = sw;
        }
        task.rehearsal_fallback = rehearsal;
        task.lead_role_id = lead;
        task.updated_at = now_secs();
        Ok(task.clone())
    });
    finish_change(tree.as_ref(), result).await
}

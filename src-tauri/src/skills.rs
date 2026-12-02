use super::*;
use std::io::Read;

const MAX_ASSIGNED_SKILLS_PER_ORDER: usize = 3;
const MAX_SUMMARY_CHARS: usize = 86;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedSkillEntry {
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub path: String,
}

pub(super) fn is_legacy_default_dir(dir: &str) -> bool {
    env::var_os("HOME")
        .is_some_and(|home| expand_tilde(dir) == PathBuf::from(home).join(".agents/skills"))
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn read_head(path: &Path, limit: usize) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; limit];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let clean = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        let head: String = clean.chars().take(max_chars).collect();
        format!("{head}…")
    }
}

fn parse_skill_frontmatter(slug: &str, head: &str) -> (String, String) {
    let mut name = slug.to_string();
    let mut desc_parts: Vec<String> = Vec::new();
    let trimmed = head.trim_start_matches('\u{feff}');
    if let Some(after_open) = trimmed.strip_prefix("---") {
        if let Some(end_idx) = after_open.find("\n---") {
            let yaml = &after_open[..end_idx];
            let mut in_desc = false;
            for line in yaml.lines() {
                let raw_trim = line.trim();
                if raw_trim.is_empty() || raw_trim.starts_with('#') {
                    continue;
                }
                let indented = line.starts_with(' ') || line.starts_with('\t');
                if in_desc && indented {
                    desc_parts.push(raw_trim.to_string());
                    continue;
                }
                in_desc = false;
                if let Some(rest) = raw_trim.strip_prefix("name:") {
                    let v = rest.trim().trim_matches(['"', '\'']);
                    if !v.is_empty() {
                        name = v.to_string();
                    }
                } else if let Some(rest) = raw_trim.strip_prefix("description:") {
                    let v = rest.trim().trim_matches(['"', '\'']);
                    if matches!(v, ">" | "|" | ">-" | "|-") || v.is_empty() {
                        in_desc = true;
                    } else {
                        desc_parts.push(v.to_string());
                        in_desc = true;
                    }
                }
            }
        }
    }
    if desc_parts.is_empty() {
        for line in trimmed.lines() {
            let l = line.trim();
            if !l.is_empty() && !l.starts_with("---") && !l.starts_with('#') {
                desc_parts.push(l.to_string());
                break;
            }
        }
    }
    let summary = truncate_chars(&desc_parts.join(" "), MAX_SUMMARY_CHARS);
    (name, summary)
}

pub(super) fn scan_catalog(custom_dir: &str) -> Vec<SharedSkillEntry> {
    let trimmed_custom = custom_dir.trim();
    if matches!(
        trimmed_custom.to_ascii_lowercase().as_str(),
        "" | "none" | "off" | "disabled"
    ) {
        return Vec::new();
    }
    let Ok(read_dir) = fs::read_dir(expand_tilde(trimmed_custom)) else {
        return Vec::new();
    };
    let mut subdirs: Vec<_> = read_dir.flatten().map(|e| e.path()).collect();
    subdirs.sort();
    let mut entries: Vec<SharedSkillEntry> = Vec::new();
    for dir in subdirs {
        let Some(slug) = dir.file_name().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        if slug.starts_with('.') || entries.iter().any(|x| x.slug.eq_ignore_ascii_case(&slug)) {
            continue;
        }
        let skill_md = dir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let Some(head) = read_head(&skill_md, 2048) else {
            continue;
        };
        let (name, summary) = parse_skill_frontmatter(&slug, &head);
        entries.push(SharedSkillEntry {
            slug,
            name,
            summary,
            path: skill_md.display().to_string(),
        });
    }
    entries
}

pub(super) fn director_skill_catalog_prompt(catalog: &[SharedSkillEntry]) -> String {
    if catalog.is_empty() {
        return String::new();
    }
    let rows = catalog
        .iter()
        .map(|s| {
            if s.summary.is_empty() {
                format!("- `{}`", s.slug)
            } else {
                format!("- `{}`：{}", s.slug, s.summary)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "\n【公用技能索引目录（轻量摘要 · 仅供导演点名分配，切勿全量塞给同一人）】\n\
         你可以根据每位卡司本单的具体任务，在 `<oyster-dispatch>` 的对应 order 中通过 `\"skills\": [\"技能名\"]` 为其挂载 **0～{MAX_ASSIGNED_SKILLS_PER_ORDER} 个** 最契合的公用技能（例如：写前端页面配 `modern-web-guidance`，写工程代码/后端配 `karpathy-guidelines`等）。系统会自动把选中技能的 `SKILL.md` 路径挂载给该负责人：\n\
         {rows}\n"
    )
}

pub(super) fn resolve_assigned_skills(
    catalog: &[SharedSkillEntry],
    requested: &[String],
    role_builtin_skill: &str,
) -> Vec<SharedSkillEntry> {
    let mut picked = Vec::new();
    for raw in requested {
        if picked.len() >= MAX_ASSIGNED_SKILLS_PER_ORDER {
            break;
        }
        let key = raw.trim().to_lowercase();
        if key.is_empty() {
            continue;
        }
        if let Some(entry) = catalog.iter().find(|e| {
            e.slug.to_lowercase() == key || e.name.to_lowercase() == key
        }) {
            if entry.path == role_builtin_skill.trim() {
                continue;
            }
            if !picked.iter().any(|p: &SharedSkillEntry| p.slug == entry.slug) {
                picked.push(entry.clone());
            }
        }
    }
    picked
}

pub(super) fn specialist_skills_prompt(assigned: &[SharedSkillEntry]) -> String {
    if assigned.is_empty() {
        return String::new();
    }
    let lines = assigned
        .iter()
        .map(|s| format!("- `{}`：动工前请先读取并严格遵循 `{}`", s.slug, s.path))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "【本轮导演特批挂载技能（动工前必读，作为第一遍做对的标准）】\n{lines}\n\n"
    )
}

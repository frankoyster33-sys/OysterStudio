use super::*;

pub(super) const MAX_SWARM_WAVES: usize = 6;
pub(super) const MAX_TOTAL_STEPS: usize = 20;
pub(super) const MAX_REPAIR_ROUNDS_PER_PHASE: usize = 2;

const OPEN_TAG: &str = "<oyster-dispatch>";
const CLOSE_TAG: &str = "</oyster-dispatch>";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct WorkOrder {
    pub role: String,
    pub task: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub tools: local_tools::ToolSelection,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct DirectorEnvelope {
    #[serde(default)]
    pub status: String, // "dispatch" | "done" | "blocked"
    #[serde(default)]
    pub phase_title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub orders: Vec<WorkOrder>,
}

#[derive(Debug, Clone)]
pub(super) struct WaveStep {
    pub role: RoleConfig,
    pub order_task: Option<String>,
    pub assigned_skills: Vec<String>,
    pub tools: local_tools::ToolSelection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReviewVerdict {
    Pass,
    NeedsFix(Vec<String>),
    Neutral,
}

pub(super) fn parse_director_envelope(raw: &str) -> Option<DirectorEnvelope> {
    let end = raw.rfind(CLOSE_TAG)?;
    let head = &raw[..end];
    let start = head.rfind(OPEN_TAG)? + OPEN_TAG.len();
    let mut inner = head[start..].trim();
    if let Some(rest) = inner.strip_prefix("```json") {
        inner = rest.trim();
    } else if let Some(rest) = inner.strip_prefix("```") {
        inner = rest.trim();
    }
    if let Some(rest) = inner.strip_suffix("```") {
        inner = rest.trim();
    }
    serde_json::from_str::<DirectorEnvelope>(inner).ok()
}

pub(super) fn resolve_order_role<'a>(roles: &'a [RoleConfig], token: &str) -> Option<&'a RoleConfig> {
    let clean = token
        .trim()
        .trim_start_matches('@')
        .trim()
        .to_lowercase();
    if clean.is_empty() {
        return None;
    }
    roles.iter().find(|r| {
        !r.user_only && (r.id.to_lowercase() == clean || r.name.to_lowercase() == clean)
    })
}

pub(super) fn review_verdict(text: &str, roles: &[RoleConfig]) -> ReviewVerdict {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ReviewVerdict::Neutral;
    }
    let mut mentioned_targets = Vec::new();
    for line in trimmed.lines().rev().take(18) {
        let upper = line.to_uppercase();
        if line.contains("【审查裁决】") || upper.contains("VERDICT:") {
            if upper.contains("NEEDS_FIX")
                || line.contains("待修复")
                || line.contains("返修")
                || line.contains("暂缓")
                || line.contains("不通过")
                || line.contains("未通过")
            {
                for r in roles {
                    if !r.read_only
                        && !r.user_only
                        && r.id != "oyster_pm"
                        && (line.contains(&r.name) || line.contains(&r.id))
                    {
                        mentioned_targets.push(r.id.clone());
                    }
                }
                return ReviewVerdict::NeedsFix(mentioned_targets);
            }
            if upper.contains("PASS") || line.contains("通过") {
                return ReviewVerdict::Pass;
            }
        }
    }

    let reject = [
        "暂缓上线",
        "暂缓签字",
        "审查不通过",
        "审查未通过",
        "终审不通过",
        "拒绝签字",
        "不能上线",
        "NEEDS_FIX",
    ]
    .iter()
    .any(|kw| trimmed.contains(kw));
    if reject {
        for r in roles {
            if !r.read_only
                && !r.user_only
                && r.id != "oyster_pm"
                && (trimmed.contains(&format!("@{}", r.name)) || trimmed.contains(&r.name))
            {
                mentioned_targets.push(r.id.clone());
            }
        }
        return ReviewVerdict::NeedsFix(mentioned_targets);
    }

    let pass = ["终审通过", "审查通过", "复审通过", "准予上线"]
        .iter()
        .any(|kw| trimmed.contains(kw));
    if pass {
        return ReviewVerdict::Pass;
    }
    ReviewVerdict::Neutral
}

pub(super) fn specialist_dod_prompt() -> &'static str {
    "【一次做对 · 交接前强制自检标准（与 @审查官 同尺对齐，避免返工）】\n\
     1. **语法与实测必过**：改动过的 PHP/JS/脚本必须在交接前跑语法检查（如 `php -l` / `node --check`）；涉及页面展示必须用零弹窗工具验证桌面与手机端零横向溢出、零破图、零控制台报错。\n\
     2. **权限与公开隔离**：草稿内容、未核准占位槽编号、内部调试字段绝不可向未登录匿名访客输出。\n\
     3. **渐进增强与作用域收窄**：交互按钮保证无 JS 时有真实链接兜底或安全隐藏；新增样式严格限定在当前目标页面选择器内，零污染其他页面。\n\
     4. **输出简洁人话汇报**：回复正文只写给人类制片人看的清晰结论、改动要点与验证结果，严禁在正文中大段粘贴整份源码。\n\n"
}

pub(super) fn director_protocol_prompt(
    roles: &[RoleConfig],
    shared_skills: &[skills::SharedSkillEntry],
    wave_idx: usize,
    unfixed_review: bool,
) -> String {
    let roster = roles
        .iter()
        .filter(|r| !r.user_only && r.id != "oyster_pm")
        .map(|r| {
            format!(
                "- `{}`（id: `{}`, 引擎: `{}`, {}）",
                r.name,
                r.id,
                r.engine,
                if r.read_only { "只读策划/审查" } else { "可读写执行" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let skill_menu = skills::director_skill_catalog_prompt(shared_skills);

    let urgent = if unfixed_review {
        "\n⚠️【当前存在未清零的阻塞级审查缺陷】前序 @审查官 给出了 NEEDS_FIX！你本轮严禁输出 status=\"done\" 或跳去下一阶段，必须立即输出 status=\"dispatch\" 的返修工单，把阻塞级 P0/P1（或首轮实质 P2）指派回对应负责人修复，并在 orders 末尾排入 `审查官` 复审！\n"
    } else {
        ""
    };

    format!(
        "\n【Swarm 跨引擎总控工单协议（当前第 {} 轮调度）】{urgent}\
         你是跨 Antigravity × Codex 的总控导演。可调度卡司如下（严禁调度 @特殊审查）：\n{roster}\n\
         {skill_menu}\n\
         调度铁律：\n\
         1. **按需给下属配发 Skill + 明确验收红线**：派单时在每个 order 的 `\"skills\"` 数组里挑选 **0～3 个** 最匹配该任务的公用技能名，并在 `\"task\"` 里写清验收边界（与审查官同尺），让执行员第一遍就做对！\n\
         2. **总计划分阶段推进 & 防无休止死循环**：前序阶段审查 PASS 后自动派发下一阶段工单；仅针对阻塞级缺陷（P0/P1 及首轮实质 P2）派发返修，纯 P3 锦上添花建议直接结单汇报给用户，绝不反复空转。\n\
         3. **输出干净人话 + 末尾必填 `<oyster-dispatch>`**：正文请用精炼中文向制片人汇报核心进展（不要大段贴代码），最后一行严格附带 `<oyster-dispatch>` JSON：\n\
         - 继续派发工单或返修时：\n\
         <oyster-dispatch>\n\
         {{\"status\":\"dispatch\",\"phase_title\":\"工单标题\",\"orders\":[{{\"role\":\"前端画师\",\"skills\":[\"modern-web-guidance\"],\"task\":\"明确任务、文件边界与自检要求\",\"tools\":{{\"ego_browser\":false,\"cua_driver\":false}}}},{{\"role\":\"审查官\",\"skills\":[\"karpathy-guidelines\"],\"task\":\"聚焦 P0/P1 阻塞项做零弹窗实机审查\"}}]}}\n\
         </oyster-dispatch>\n\
         - 所有阶段均已完成且无阻塞缺陷时：\n\
         <oyster-dispatch>\n\
         {{\"status\":\"done\",\"phase_title\":\"全部工单已闭环交付\",\"orders\":[]}}\n\
         </oyster-dispatch>\n\
         - 遇到必须人类补充信息无法继续时：\n\
         <oyster-dispatch>\n\
         {{\"status\":\"blocked\",\"phase_title\":\"等待制片人补充信息\",\"orders\":[]}}\n\
         </oyster-dispatch>\n",
        wave_idx + 1
    )
}

pub(super) fn reviewer_protocol_prompt(review_round: usize) -> String {
    let scope_lock = if review_round >= 2 {
        format!(
            "2. **【当前为第 {review_round} 次增量复审 · 严禁翻新账扩圈】**：你本轮**只允许**核查上一轮 `NEEDS_FIX` 指出的问题是否已修妥，以及本次修复补丁是否引入了新的 **P0 / P1 严重回归**！严禁对未改动的既有代码追加全新的 P2 / P3 挑刺，防止剧组陷入无限返工死循环！\n"
        )
    } else {
        "2. **【首轮初审分级原则 · 杜绝吹毛求疵卡流程】**：\n\
            - 仅当存在 **P0 / P1 阻塞缺陷**（语法报错、隐私/草稿泄漏、核心交互坏死、红线违背、明显破版溢出）或实质影响用户操作的 **P2 缺陷**时，才允许判 `NEEDS_FIX`；\n\
            - 若仅有 **P3 微调建议 / 极端假设边缘场景 / 风格偏好**，**一律不阻塞通过**，请将其列入报告末尾「可选优化建议（非阻塞）」，并直接给出 `PASS`！\n"
            .into()
    };

    format!(
        "\n【Swarm 分级严审规范（第 {review_round} 次审查）】\n\
         1. 请用简明中文表格输出审查结果（禁止在报告里大段粘贴命令源码）。\n\
         {scope_lock}\
         3. 报告**最后一行**必须单独输出明确裁决标记：\n\
            - 存在必须返修的阻塞项：`【审查裁决】NEEDS_FIX: @前端画师`（指明出问题的负责人，多人逗号分隔）\n\
            - 无阻塞缺陷（含仅有 P3 非阻塞建议）：`【审查裁决】PASS`\n"
    )
}

pub(super) fn plan_next_wave(
    all_roles: &[RoleConfig],
    lead: &RoleConfig,
    wave_messages: &[ChatMessage],
    prior_writable_ids: &[String],
) -> Option<(String, bool, Vec<WaveStep>)> {
    let last_msg = wave_messages.last()?;

    let mut unfixed_targets: Option<Vec<String>> = None;
    for (idx, msg) in wave_messages.iter().enumerate().rev() {
        if matches!(msg.role_id.as_str(), "bulldog_rev" | "opus_arbiter") {
            let writable_ran_after = wave_messages[idx + 1..].iter().any(|later| {
                later.role_id != lead.id
                    && all_roles
                        .iter()
                        .any(|r| r.id == later.role_id && !r.read_only)
            });
            if !writable_ran_after {
                let text = msg.final_reply.as_deref().unwrap_or(&msg.content);
                if let ReviewVerdict::NeedsFix(targets) = review_verdict(text, all_roles) {
                    unfixed_targets = Some(targets);
                }
            }
            break;
        }
    }

    let is_repair = unfixed_targets.is_some();

    if last_msg.role_id == lead.id {
        let reply_text = last_msg
            .final_reply
            .as_deref()
            .unwrap_or(&last_msg.content);
        if let Some(env) = parse_director_envelope(reply_text) {
            let status = env.status.trim().to_lowercase();
            if status == "dispatch" && !env.orders.is_empty() {
                let mut next_steps = Vec::new();
                for order in env.orders {
                    if let Some(role) = resolve_order_role(all_roles, &order.role) {
                        let task_text = order.task.trim().to_string();
                        next_steps.push(WaveStep {
                            role: role.clone(),
                            order_task: (!task_text.is_empty()).then_some(task_text),
                            assigned_skills: order.skills,
                            tools: if role.read_only {
                                local_tools::ToolSelection::default()
                            } else {
                                order.tools
                            },
                        });
                    }
                }
                if !next_steps.is_empty() {
                    if is_repair && !next_steps.iter().any(|s| s.role.id == "bulldog_rev") {
                        if let Some(rev) = all_roles.iter().find(|r| r.id == "bulldog_rev") {
                            next_steps.push(WaveStep {
                                role: rev.clone(),
                                order_task: Some("增量复核前序返修项是否清零且无新增 P0/P1 回归（严禁翻新账扩圈），给出明确【审查裁决】。".into()),
                                assigned_skills: Vec::new(),
                                tools: local_tools::ToolSelection::default(),
                            });
                        }
                    }
                    if next_steps.last().map(|s| s.role.id.as_str()) != Some(lead.id.as_str()) {
                        next_steps.push(WaveStep {
                            role: lead.clone(),
                            order_task: None,
                            assigned_skills: Vec::new(),
                            tools: local_tools::ToolSelection::default(),
                        });
                    }
                    let title = if env.phase_title.trim().is_empty() {
                        "导演派发下一阶段工单".into()
                    } else {
                        env.phase_title.trim().to_string()
                    };
                    return Some((title, is_repair, next_steps));
                }
            }

            if status == "done" {
                if let Some(targets) = unfixed_targets {
                    return synthesize_repair_wave(all_roles, lead, &targets, prior_writable_ids);
                }
            }
            return None;
        }

        if let Some(rev_msg) = wave_messages
            .iter()
            .rev()
            .find(|m| matches!(m.role_id.as_str(), "bulldog_rev" | "opus_arbiter"))
        {
            let rev_text = rev_msg.final_reply.as_deref().unwrap_or(&rev_msg.content);
            if rev_text.contains("【审查裁决】") && unfixed_targets.is_some() {
                return synthesize_repair_wave(
                    all_roles,
                    lead,
                    unfixed_targets.as_ref().unwrap(),
                    prior_writable_ids,
                );
            }
        }
        return None;
    }

    if unfixed_targets.is_some() {
        return Some((
            "审查发现阻塞缺陷 · 移交总导演派发返修工单".into(),
            true,
            vec![WaveStep {
                role: lead.clone(),
                order_task: Some("前序 @审查官 查出了阻塞级待修复问题。请根据审查报告生成聚焦 P0/P1 的返修工单（指派对应负责人修复并在末尾排入 @审查官 增量复审）。".into()),
                assigned_skills: Vec::new(),
                tools: local_tools::ToolSelection::default(),
            }],
        ));
    }

    None
}

fn synthesize_repair_wave(
    all_roles: &[RoleConfig],
    lead: &RoleConfig,
    targets: &[String],
    prior_writable_ids: &[String],
) -> Option<(String, bool, Vec<WaveStep>)> {
    let mut chosen_ids: Vec<String> = targets.to_vec();
    if chosen_ids.is_empty() {
        for id in prior_writable_ids {
            if id != &lead.id && !chosen_ids.contains(id) {
                chosen_ids.push(id.clone());
            }
        }
    }
    if chosen_ids.is_empty() {
        if all_roles.iter().any(|r| r.id == "duck_fe") {
            chosen_ids.push("duck_fe".into());
        } else if all_roles.iter().any(|r| r.id == "hound_be") {
            chosen_ids.push("hound_be".into());
        }
    }

    let mut steps = Vec::new();
    for id in chosen_ids {
        if let Some(r) = all_roles
            .iter()
            .find(|r| r.id == id && !r.read_only && !r.user_only)
        {
            steps.push(WaveStep {
                role: r.clone(),
                order_task: Some("请逐条修复前序 @审查官 报告中指出的阻塞问题，完成后按交接标准自检并简明说明修改行号。".into()),
                assigned_skills: Vec::new(),
                tools: local_tools::ToolSelection::default(),
            });
        }
    }
    if steps.is_empty() {
        return None;
    }
    if let Some(rev) = all_roles.iter().find(|r| r.id == "bulldog_rev") {
        steps.push(WaveStep {
            role: rev.clone(),
            order_task: Some("增量复核刚才的返修改动是否已解决前序阻塞问题且无新 P0/P1 回归（严禁翻新账），确认后输出【审查裁决】PASS。".into()),
            assigned_skills: Vec::new(),
            tools: local_tools::ToolSelection::default(),
        });
    }
    steps.push(WaveStep {
        role: lead.clone(),
        order_task: None,
        assigned_skills: Vec::new(),
        tools: local_tools::ToolSelection::default(),
    });
    Some(("审查未过 · 自动打回负责人返修并复审".into(), true, steps))
}

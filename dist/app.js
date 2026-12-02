(function () {
  const BUILTIN_AVATARS = [
    { file: "avatars/oyster_boss.png", label: "真生蚝导演" },
    { file: "avatars/ink_cat.png", label: "点子王黑猫" },
    { file: "avatars/sailor_duck.png", label: "前端海鸥" },
    { file: "avatars/hound_mechanic.png", label: "后端猎犬" },
    { file: "avatars/bulldog_inspector.png", label: "斗牛犬审查" },
    { file: "avatars/opus_arbiter.png", label: "白头鹰终审" },
    { file: "avatars/raccoon_operator.png", label: "浣熊极客(备用)" },
  ];

  // Curated verified model presets across Antigravity (agy) and OpenAI Codex (codex)
  const MODEL_PRESETS = [
    { key: "agy|gemini-4-carbon-high|high", engine: "agy", model: "gemini-4-carbon-high", effort: "high", label: "AGY · Carbon High" },
    { key: "agy|gemini-4-carbon-medium|medium", engine: "agy", model: "gemini-4-carbon-medium", effort: "medium", label: "AGY · Carbon Med" },
    { key: "agy|gemini-4-neon-xhigh|xhigh", engine: "agy", model: "gemini-4-neon-xhigh", effort: "xhigh", label: "AGY · Neon XHigh" },
    { key: "agy|gemini-4-neon-high|high", engine: "agy", model: "gemini-4-neon-high", effort: "high", label: "AGY · Neon High" },
    { key: "agy|gemini-4-neon-medium|medium", engine: "agy", model: "gemini-4-neon-medium", effort: "medium", label: "AGY · Neon Med" },
    { key: "agy|gemini-4-hydrogen-xhigh|xhigh", engine: "agy", model: "gemini-4-hydrogen-xhigh", effort: "xhigh", label: "AGY · Hydrogen XHigh" },
    { key: "agy|claude-opus-5-5-high|high", engine: "agy", model: "claude-opus-5-5-high", effort: "high", label: "AGY · Opus 5.5 High" },
    { key: "agy|claude-sonnet-5-5-high|high", engine: "agy", model: "claude-sonnet-5-5-high", effort: "high", label: "AGY · Sonnet 5.5 High" },
    { key: "codex|gpt-6.2-sol|xhigh", engine: "codex", model: "gpt-6.2-sol", effort: "xhigh", label: "Codex · 6.2-Sol XHigh" },
    { key: "codex|gpt-6.2-sol|high", engine: "codex", model: "gpt-6.2-sol", effort: "high", label: "Codex · 6.2-Sol High" },
    { key: "codex|gpt-6.2-sol|medium", engine: "codex", model: "gpt-6.2-sol", effort: "medium", label: "Codex · 6.2-Sol Med (操作提速)" },
    { key: "codex|gpt-6.2-astra|xhigh", engine: "codex", model: "gpt-6.2-astra", effort: "xhigh", label: "Codex · Astra 6.2 XHigh" },
    { key: "codex|gpt-6.2-astra|high", engine: "codex", model: "gpt-6.2-astra", effort: "high", label: "Codex · Astra 6.2 High" },
    { key: "codex|gpt-6.1-terra|high", engine: "codex", model: "gpt-6.1-terra", effort: "high", label: "Codex · 6.1-Terra High" },
  ];

  const ENGINE_NAMES = {
    agy: "Antigravity",
    codex: "Codex",
  };

  const hasTauri = Boolean(window.__TAURI__ && window.__TAURI__.core);
  const LOCAL_TOOL_DOCS = {
    "cua-driver": "https://cua.ai/docs/cua-driver/quickstart",
    "ego-browser": "https://lite.ego.app/document/en/docs/quick-start",
  };

  const fallbackData = {
    roles: [
      { id: "oyster_pm", name: "生蚝导演", engine: "agy", model: "gemini-4-carbon-high", effort: "high", avatar: "avatars/oyster_boss.png", title_badge: "总导演 · Carbon High", skill_path: "", system_prompt: "你是生蚝导演。", read_only: false, user_only: false },
      { id: "cat_idea", name: "点子王", engine: "agy", model: "gemini-4-neon-xhigh", effort: "xhigh", avatar: "avatars/ink_cat.png", title_badge: "创意策划 · Neon XHigh", skill_path: "", system_prompt: "你是点子王。", read_only: true, user_only: false },
      { id: "duck_fe", name: "前端画师", engine: "agy", model: "gemini-4-neon-xhigh", effort: "xhigh", avatar: "avatars/sailor_duck.png", title_badge: "前端动效 · Neon XHigh", skill_path: "", system_prompt: "你是前端画师。", read_only: false, user_only: false },
      { id: "hound_be", name: "后端大师", engine: "codex", model: "gpt-6.2-sol", effort: "xhigh", avatar: "avatars/hound_mechanic.png", title_badge: "后端架构 & Computer Use", skill_path: "", system_prompt: "你是后端与全栈工程大师。", read_only: false, user_only: false },
      { id: "bulldog_rev", name: "审查官", engine: "codex", model: "gpt-6.2-astra", effort: "xhigh", avatar: "avatars/bulldog_inspector.png", title_badge: "常规严审 · Astra 6.2", skill_path: "", system_prompt: "你是审查官。", read_only: true, user_only: false },
      { id: "opus_arbiter", name: "特殊审查", engine: "agy", model: "claude-opus-5-5-high", effort: "high", avatar: "avatars/opus_arbiter.png", title_badge: "🔒 仅你可调 · Opus 5.5", skill_path: "", system_prompt: "你是特殊终审大法官。", read_only: true, user_only: true },
    ],
    tasks: [
      {
        id: "task-studio",
        title: "Studio 主片场：Antigravity × Codex 协同工作",
        workspace_dir: "",
        worktree_dir: null,
        worktree_branch: null,
        lead_role_id: "oyster_pm",
        auto_approve: true,
        rehearsal_fallback: false,
        role_sessions: { oyster_pm: "agy-carbon-01", duck_fe: "agy-neon-14", hound_be: "cx-sol-88" },
        total_tokens: 46000,
        messages: [
          {
            id: "m1",
            sender_type: "agent",
            role_id: "oyster_pm",
            role_name: "生蚝导演",
            engine: "agy",
            avatar: "avatars/oyster_boss.png",
            content: "片场已换上 **PUSE 同款浅暖扫描棉纸纹路**，并将 Codex Computer Use 直接整合进 `@后端大师`。\n\n• 平时 `@后端大师` 默认跑 `6.2-Sol XHigh` 攻坚架构；需要操作屏幕/点按桌面应用验证时，直接在右侧栏 **「卡司背后模型速切」** 一键切为 `6.2-Sol Med (操作提速)` 即可。\n• 每个职位背后的模型与思考档位都支持在右侧栏实时切换并自动持久化。",
            cli_session_id: "agy-carbon-01",
            command_line: "agy --output-format stream-json --model gemini-4-carbon-high --mode accept-edits -p <prompt>",
            is_rehearsal: false,
            duration_ms: 1900,
            tokens_used: 3100,
          },
          {
            id: "m2",
            sender_type: "user",
            role_id: "user",
            role_name: "你",
            engine: "",
            avatar: "",
            content: "让 @点子王 构思交互，@前端画师 写界面，接口与本机实机点击联调交给 @后端大师 ，跑完让 @审查官 审一遍 diff！",
            cli_session_id: "",
            command_line: "",
            is_rehearsal: false,
            duration_ms: 0,
            tokens_used: 0,
          },
        ],
      },
    ],
    cli_settings: { agy_path: "", codex_path: "", shared_skills_dir: "", paper_vignette: true },
    shared_skills: [],
  };

  async function api(cmd, args = {}) {
    if (hasTauri) {
      return window.__TAURI__.core.invoke(cmd, args);
    }
    if (cmd === "load_state") return structuredClone(fallbackData);
    if (cmd === "scan_cli_engines") {
      return [
        { engine: "agy", label: "Google Antigravity CLI", binary_name: "agy", resolved_path: "/Applications/Gemini.app/Contents/Helpers/agy", installed: true, version: "1.5.5", install_hint: "/Applications/Gemini.app/Contents/Helpers/agy" },
        { engine: "codex", label: "OpenAI Codex CLI", binary_name: "codex", resolved_path: "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex", installed: true, version: "codex-cli 0.171.0", install_hint: "ChatGPT.app bundled codex" },
      ];
    }
    if (cmd === "inspect_git_status") {
      return { is_git_repo: true, branch: "main", effective_dir: args.dir, changed_count: 0, summary: "工作树干净 · 已就绪", files: ["AGENTS.md", ".gemini/rules/oyster-studio.md"] };
    }
    if (cmd === "switch_role_model") {
      const r = fallbackData.roles.find((x) => x.id === args.roleId);
      if (r) {
        r.engine = args.engine;
        r.model = args.model;
        r.effort = args.effort;
      }
      return structuredClone(fallbackData.roles);
    }
    return null;
  }

  const COLLAPSE_STORAGE_KEY = "oysterstudio_ui_collapse_v1";
  function loadCollapsePrefs() {
    try {
      const parsed = JSON.parse(localStorage.getItem(COLLAPSE_STORAGE_KEY) || "{}");
      return {
        inspectorCollapsed: Boolean(parsed.inspectorCollapsed),
        targets: parsed.targets && typeof parsed.targets === "object" ? parsed.targets : {},
      };
    } catch {
      return { inspectorCollapsed: false, targets: {} };
    }
  }
  function saveCollapsePrefs() {
    try {
      localStorage.setItem(COLLAPSE_STORAGE_KEY, JSON.stringify(state.uiCollapse));
    } catch {}
  }

  const state = {
    roles: [],
    tasks: [],
    sharedSkills: [],
    cliSettings: { agy_path: "", codex_path: "", shared_skills_dir: "", paper_vignette: true },
    uiCollapse: loadCollapsePrefs(),
    cliStatuses: [],
    cliChecks: {},
    cliScanning: false,
    pendingToolApproval: null,
    activeTaskId: null,
    toolSceneId: null,
    selectedRoleId: null,
    editedAvatar: BUILTIN_AVATARS[0].file,
    runningTurn: null,
    storageBlocked: false,
    streamingMap: {},
    mentionOpen: false,
    mentionFilter: "",
    mentionIndex: 0,
    mentionAnchorStart: -1,
  };

  const els = {
    workbench: document.querySelector(".workbench"),
    inspectorToggleBtns: document.querySelectorAll(".btn-toggle-inspector"),
    collapseBtns: document.querySelectorAll("[data-collapse-target]"),
    navBtns: document.querySelectorAll(".nav-btn"),
    views: {
      stage: document.getElementById("view-stage"),
      roles: document.getElementById("view-roles"),
      cli: document.getElementById("view-cli"),
    },
    navTaskCount: document.getElementById("navTaskCount"),
    navRoleCount: document.getElementById("navRoleCount"),
    navCliSummary: document.getElementById("navCliSummary"),
    taskList: document.getElementById("taskList"),
    sidebarCastIcons: document.getElementById("sidebarCastIcons"),
    activeTaskTitle: document.getElementById("activeTaskTitle"),
    chatStream: document.getElementById("chatStream"),
    mentionMenu: document.getElementById("mentionMenu"),
    quickCastBar: document.getElementById("quickCastBar"),
    promptInput: document.getElementById("promptInput"),
    turnTools: document.getElementById("turnTools"),
    chkSwarmMode: document.getElementById("chkSwarmMode"),
    useCuaDriver: document.getElementById("useCuaDriver"),
    useEgoBrowser: document.getElementById("useEgoBrowser"),
    leadRoleSelect: document.getElementById("leadRoleSelect"),
    btnSendTurn: document.getElementById("btnSendTurn"),
    btnStopTurn: document.getElementById("btnStopTurn"),
    btnOpenFinder: document.getElementById("btnOpenFinder"),
    btnOpenTerm: document.getElementById("btnOpenTerm"),
    roleModelSwitcherList: document.getElementById("roleModelSwitcherList"),
    btnJumpRoles: document.getElementById("btnJumpRoles"),
    miniCliList: document.getElementById("miniCliList"),
    gitDirText: document.getElementById("gitDirText"),
    gitBranchText: document.getElementById("gitBranchText"),
    gitStatText: document.getElementById("gitStatText"),
    gitFilesBox: document.getElementById("gitFilesBox"),
    sessionMapList: document.getElementById("sessionMapList"),
    ctxTokenLabel: document.getElementById("ctxTokenLabel"),
    hoseAutoApprove: document.getElementById("hoseAutoApprove"),
    chkRehearsalFallback: document.getElementById("chkRehearsalFallback"),
    studioToast: document.getElementById("studioToast"),
    roleCardsGrid: document.getElementById("roleCardsGrid"),
    roleEditorForm: document.getElementById("roleEditorForm"),
    editRoleId: document.getElementById("editRoleId"),
    editRoleName: document.getElementById("editRoleName"),
    editRoleBadge: document.getElementById("editRoleBadge"),
    editRoleEngine: document.getElementById("editRoleEngine"),
    editRoleModel: document.getElementById("editRoleModel"),
    editRoleEffort: document.getElementById("editRoleEffort"),
    editRoleSkill: document.getElementById("editRoleSkill"),
    editRoleReadOnly: document.getElementById("editRoleReadOnly"),
    editRoleUserOnly: document.getElementById("editRoleUserOnly"),
    editRolePrompt: document.getElementById("editRolePrompt"),
    avatarPickerRow: document.getElementById("avatarPickerRow"),
    btnAddNewRole: document.getElementById("btnAddNewRole"),
    btnDeleteRole: document.getElementById("btnDeleteRole"),
    cliWizardList: document.getElementById("cliWizardList"),
    cliPathsForm: document.getElementById("cliPathsForm"),
    cfgAgyPath: document.getElementById("cfgAgyPath"),
    cfgCodexPath: document.getElementById("cfgCodexPath"),
    cfgSharedSkillsDir: document.getElementById("cfgSharedSkillsDir"),
    sharedSkillsSummary: document.getElementById("sharedSkillsSummary"),
    cfgPaperVignette: document.getElementById("cfgPaperVignette"),
    btnRescanCli: document.getElementById("btnRescanCli"),
    toolApproval: document.getElementById("toolApproval"),
    toolApprovalContext: document.getElementById("toolApprovalContext"),
    toolApprovalDetails: document.getElementById("toolApprovalDetails"),
    btnRejectTool: document.getElementById("btnRejectTool"),
    btnAllowTool: document.getElementById("btnAllowTool"),
    btnJumpCli: document.getElementById("btnJumpCli"),
    btnChangeDir: document.getElementById("btnChangeDir"),
    btnNewTask: document.getElementById("btnNewTask"),
    newTaskModal: document.getElementById("newTaskModal"),
    newTaskForm: document.getElementById("newTaskForm"),
    newTaskTitle: document.getElementById("newTaskTitle"),
    newTaskDir: document.getElementById("newTaskDir"),
    newTaskLead: document.getElementById("newTaskLead"),
    newTaskWorktree: document.getElementById("newTaskWorktree"),
    btnPickModalDir: document.getElementById("btnPickModalDir"),
    btnCancelModal: document.getElementById("btnCancelModal"),
  };

  function popToast(longMsg, shortWord = "OK!") {
    if (els.studioToast && typeof els.studioToast.show === "function") {
      els.studioToast.show(longMsg, shortWord);
    }
  }

  function activeTask() {
    return state.tasks.find((t) => t.id === state.activeTaskId) || state.tasks[0] || null;
  }

  function escapeHtml(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function buildPresetSelectHtml(role) {
    const currentKey = `${role.engine}|${role.model}|${role.effort || "high"}`;
    let matched = false;
    const opts = MODEL_PRESETS.map((p) => {
      const sel = p.key === currentKey;
      if (sel) matched = true;
      return `<option value="${escapeHtml(p.key)}" ${sel ? "selected" : ""}>${escapeHtml(p.label)}</option>`;
    });
    if (!matched) {
      opts.unshift(
        `<option value="${escapeHtml(currentKey)}" selected>${escapeHtml((ENGINE_NAMES[role.engine] || role.engine) + " · " + role.model + (role.effort ? " (" + role.effort + ")" : ""))}</option>`
      );
    }
    opts.push(`<option value="__custom__">自定义模型 ID…</option>`);
    return opts.join("");
  }

  async function handleQuickModelChange(role, rawValue) {
    if (rawValue === "__custom__") {
      state.selectedRoleId = role.id;
      populateRoleForm(role);
      switchView("roles");
      els.editRoleModel.focus();
      return;
    }
    const [engine, model, effort] = rawValue.split("|");
    const nextRoles = await api("switch_role_model", {
      roleId: role.id,
      engine,
      model,
      effort,
    });
    if (nextRoles) {
      state.roles = nextRoles;
      if (hasTauri) state.tasks = (await api("load_state")).tasks;
      if (state.selectedRoleId === role.id) {
        const updatedRole = state.roles.find((r) => r.id === role.id);
        if (updatedRole) populateRoleForm(updatedRole);
      }
      renderAll();
      popToast(`${role.name} 已切换至 ${model} (${effort})`, "Switched!");
    }
  }

  function applyCollapseState() {
    const rightCollapsed = Boolean(state.uiCollapse.inspectorCollapsed);
    if (els.workbench) {
      els.workbench.classList.toggle("inspector-collapsed", rightCollapsed);
    }
    els.inspectorToggleBtns.forEach((btn) => {
      btn.textContent = rightCollapsed ? "⇤ 展开右栏" : "收起右栏 ⇥";
      btn.setAttribute("aria-expanded", String(!rightCollapsed));
    });
    els.collapseBtns.forEach((btn) => {
      const targetId = btn.dataset.collapseTarget;
      const targetEl = targetId ? document.getElementById(targetId) : null;
      const collapsed = Boolean(targetId && state.uiCollapse.targets[targetId]);
      if (targetEl) {
        targetEl.classList.toggle("is-collapsed", collapsed);
      }
      btn.setAttribute("aria-expanded", String(!collapsed));
      const caret = btn.querySelector(".caret");
      if (caret) {
        caret.textContent = collapsed ? "▸" : "▾";
      } else {
        btn.textContent = collapsed ? "▸" : "▾";
      }
    });
  }

  function renderDispatchCard(rawJson) {
    let cleaned = String(rawJson || "").trim();
    cleaned = cleaned.replace(/^```(?:json)?\s*/i, "").replace(/\s*```$/, "").trim();
    try {
      const env = JSON.parse(cleaned);
      const status = String(env.status || "").toLowerCase();
      const title = escapeHtml(env.phase_title || (status === "done" ? "全部工单已闭环交付" : status === "blocked" ? "等待补充信息" : "导演派发下一阶段工单"));
      const badgeText = status === "done" ? "✅ 闭环结单" : status === "blocked" ? "⏸️ 等待确认" : "📋 自动派单";
      const badgeCls = status === "done" ? "done" : status === "blocked" ? "blocked" : "dispatch";
      const orders = Array.isArray(env.orders) ? env.orders : [];
      const ordersHtml = orders.length
        ? `<div class="dispatch-orders">${orders.map((o, idx) => {
            const rName = escapeHtml(String(o.role || "").replace(/^@/, ""));
            const rTask = escapeHtml(String(o.task || ""));
            const skillList = Array.isArray(o.skills) ? o.skills.filter((s) => String(s || "").trim()) : [];
            const skillBadges = skillList
              .map((s) => `<span class="dispatch-skill-tag">🎯 ${escapeHtml(String(s).trim())}</span>`)
              .join("");
            return `<div class="dispatch-order-row"><span class="dispatch-step-num">#${idx + 1}</span><span class="mention-token">@${rName}</span>${skillBadges}<span class="dispatch-task-text">${rTask}</span></div>`;
          }).join("")}</div>`
        : "";
      return `<div class="dispatch-sheet"><div class="dispatch-head"><span class="dispatch-badge ${badgeCls}">${badgeText}</span><strong>${title}</strong></div>${ordersHtml}</div>`;
    } catch {
      return "";
    }
  }

  function formatInlineRich(escaped) {
    let text = escaped;
    text = text.replace(/`([^`\n]+)`/g, "<code>$1</code>");
    text = text.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    text = text.replace(/【审查裁决】\s*(PASS[^\n<]*)/gi, `<span class="verdict-pill pass">审查裁决 · $1</span>`);
    text = text.replace(/【审查裁决】\s*(NEEDS_FIX[^\n<]*)/gi, `<span class="verdict-pill fix">审查裁决 · $1</span>`);
    state.roles.forEach((r) => {
      const escapedName = r.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      text = text.replace(new RegExp(`@${escapedName}`, "g"), `<span class="mention-token">@${escapeHtml(r.name)}</span>`);
    });
    return text;
  }

  function formatRichText(raw) {
    let source = String(raw || "");
    const cards = [];
    source = source.replace(/<oyster-dispatch>([\s\S]*?)<\/oyster-dispatch>/g, (_, inner) => {
      const cardHtml = renderDispatchCard(inner);
      if (!cardHtml) return "";
      const token = `@@OYSTER_CARD_${cards.length}@@`;
      cards.push(cardHtml);
      return `\n\n${token}\n\n`;
    });
    const openIdx = source.lastIndexOf("<oyster-dispatch>");
    if (openIdx >= 0) {
      source = source.slice(0, openIdx).trimEnd() + "\n\n`正在编排下一阶段派单工单…`";
    }

    const codeBlocks = [];
    source = source.replace(/```([a-zA-Z0-9_-]*)\n([\s\S]*?)```/g, (_, lang, code) => {
      const trimmedCode = String(code || "").replace(/\n$/, "");
      const lineCount = trimmedCode ? trimmedCode.split("\n").length : 1;
      const langBadge = lang ? ` · ${escapeHtml(lang)}` : "";
      const htmlBlk = lineCount > 6
        ? `<details class="code-fold"><summary>代码片段${langBadge}（共 ${lineCount} 行 · 点击展开）</summary><pre><code>${escapeHtml(trimmedCode)}</code></pre></details>`
        : `<pre><code>${escapeHtml(trimmedCode)}</code></pre>`;
      const token = `@@OYSTER_CODE_${codeBlocks.length}@@`;
      codeBlocks.push(htmlBlk);
      return `\n\n${token}\n\n`;
    });

    let html = source
      .split(/\n{2,}/)
      .filter((blk) => blk.trim().length > 0)
      .map((blk) => {
        const trimmed = blk.trim();
        if (/^@@OYSTER_(?:CARD|CODE)_\d+@@$/.test(trimmed)) return trimmed;
        const lines = trimmed.split("\n");
        if (
          lines.length >= 2 &&
          lines.every((l) => l.trim().startsWith("|") && l.trim().endsWith("|")) &&
          lines[1].includes("---")
        ) {
          const parseRow = (r) =>
            r.trim().slice(1, -1).split("|").map((c) => formatInlineRich(escapeHtml(c.trim())));
          const headers = parseRow(lines[0]).map((h) => `<th>${h}</th>`).join("");
          const bodyRows = lines.slice(2).map((r) => `<tr>${parseRow(r).map((d) => `<td>${d}</td>`).join("")}</tr>`).join("");
          return `<div class="prose-table-wrap"><table class="prose-table"><thead><tr>${headers}</tr></thead><tbody>${bodyRows}</tbody></table></div>`;
        }
        if (lines.length === 1 && /^#{1,4}\s+/.test(trimmed)) {
          const lvl = trimmed.match(/^#+/)[0].length <= 2 ? "h3" : "h4";
          const headingText = formatInlineRich(escapeHtml(trimmed.replace(/^#{1,4}\s+/, "")));
          return `<${lvl} class="prose-h">${headingText}</${lvl}>`;
        }
        if (lines.every((l) => /^\s*[-*•]\s+/.test(l))) {
          const items = lines
            .map((l) => `<li>${formatInlineRich(escapeHtml(l.replace(/^\s*[-*•]\s+/, "")))}</li>`)
            .join("");
          return `<ul class="prose-list">${items}</ul>`;
        }
        if (lines.every((l) => /^\s*\d+\.\s+/.test(l))) {
          const items = lines
            .map((l) => `<li>${formatInlineRich(escapeHtml(l.replace(/^\s*\d+\.\s+/, "")))}</li>`)
            .join("");
          return `<ol class="prose-list">${items}</ol>`;
        }
        const renderedLines = lines.map((l) => {
          if (/^#{1,4}\s+/.test(l.trim())) {
            return `<strong>${formatInlineRich(escapeHtml(l.trim().replace(/^#{1,4}\s+/, "")))}</strong>`;
          }
          return formatInlineRich(escapeHtml(l));
        });
        return `<p>${renderedLines.join("<br>")}</p>`;
      })
      .join("");

    codeBlocks.forEach((codeHtml, idx) => {
      html = html.replace(`@@OYSTER_CODE_${idx}@@`, codeHtml);
    });
    cards.forEach((cardHtml, idx) => {
      html = html.replace(`@@OYSTER_CARD_${idx}@@`, cardHtml);
    });
    return html;
  }

  function switchView(viewName) {
    els.navBtns.forEach((b) => b.classList.toggle("active", b.dataset.view === viewName));
    Object.entries(els.views).forEach(([k, panel]) => {
      panel.classList.toggle("active", k === viewName);
    });
  }

  function applyPaperSetting() {
    const enabled = state.cliSettings.paper_vignette !== false;
    document.body.classList.toggle("plain-paper", !enabled);
    els.cfgPaperVignette.checked = enabled;
  }

  function renderSidebar() {
    els.navTaskCount.textContent = `${state.tasks.length} 场`;
    els.navRoleCount.textContent = `${state.roles.length} 位卡司`;

    document.getElementById("castFooterCount").textContent = `${state.roles.length} 卡司就位`;
    els.sidebarCastIcons.innerHTML = state.roles
      .slice(0, 5)
      .map((r) => `<img src="${escapeHtml(r.avatar)}" alt="${escapeHtml(r.name)}" title="${escapeHtml(r.name)} (${r.model})">`)
      .join("");

    els.taskList.innerHTML = "";
    state.tasks.forEach((t) => {
      const lead = state.roles.find((r) => r.id === t.lead_role_id);
      const sessionCount = Object.keys(t.role_sessions || {}).length;
      const div = document.createElement("div");
      div.className = "task-item" + (t.id === state.activeTaskId ? " active" : "");
      div.innerHTML = `
        <div class="task-item-title">${escapeHtml(t.title)}</div>
        <div class="task-item-sub">${escapeHtml(lead ? lead.name : "生蚝导演")} · ${sessionCount} 个活跃会话</div>
        <button type="button" class="task-del-btn" title="删除该场次">×</button>
      `;
      div.addEventListener("click", (e) => {
        if (e.target.closest(".task-del-btn")) return;
        state.activeTaskId = t.id;
        switchView("stage");
        renderAll();
        refreshGitStatus();
      });
      div.querySelector(".task-del-btn").addEventListener("click", async (e) => {
        e.stopPropagation();
        const nextTasks = await api("delete_task", { taskId: t.id });
        if (nextTasks) {
          state.tasks = nextTasks;
          if (!state.tasks.some((x) => x.id === state.activeTaskId)) {
            state.activeTaskId = state.tasks[0]?.id || null;
          }
          renderAll();
          refreshGitStatus();
        }
      });
      els.taskList.appendChild(div);
    });
  }

  function renderRightModelSwitcher() {
    els.roleModelSwitcherList.innerHTML = "";
    state.roles.forEach((r) => {
      const row = document.createElement("div");
      row.className = "role-model-row";
      row.innerHTML = `
        <img src="${escapeHtml(r.avatar)}" alt="">
        <span class="role-model-label" title="@${escapeHtml(r.name)}">${r.user_only ? "🔒" : ""}${escapeHtml(r.name)}</span>
        <select class="role-model-select" aria-label="切换 ${escapeHtml(r.name)} 模型">
          ${buildPresetSelectHtml(r)}
        </select>
      `;
      row.querySelector("select").addEventListener("change", (e) => {
        handleQuickModelChange(r, e.target.value);
      });
      els.roleModelSwitcherList.appendChild(row);
    });
  }

  function renderStage() {
    const task = activeTask();
    if (!task) return;

    if (state.toolSceneId !== task.id) {
      state.toolSceneId = task.id;
      setToolSelection();
    }
    els.activeTaskTitle.textContent = task.title;
    els.btnStopTurn.style.display = state.runningTurn?.taskId === task.id ? "inline-flex" : "none";
    els.btnSendTurn.disabled = Boolean(state.runningTurn) || state.storageBlocked;
    els.turnTools.disabled = !hasTauri || els.btnSendTurn.disabled;
    els.btnSendTurn.textContent = state.runningTurn ? "剧组执行中…" : "开拍派单 ↵";

    els.leadRoleSelect.innerHTML = state.roles
      .filter((r) => !r.user_only)
      .map((r) => `<option value="${escapeHtml(r.id)}" ${r.id === task.lead_role_id ? "selected" : ""}>${escapeHtml(r.name)} (${escapeHtml(r.model)})</option>`)
      .join("");

    els.quickCastBar.innerHTML = "";
    state.roles.forEach((r) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "quick-role-btn" + (r.user_only ? " locked-role" : "");
      btn.title = `${r.title_badge || ""} · 当前模型：${r.model} (${r.effort})`;
      btn.innerHTML = `<img src="${escapeHtml(r.avatar)}" alt=""><span>${r.user_only ? "🔒 " : ""}@${escapeHtml(r.name)}</span>`;
      btn.addEventListener("click", () => insertRoleMention(r.name));
      els.quickCastBar.appendChild(btn);
    });

    els.chatStream.innerHTML = "";
    const reviewsByRun = new Map();
    task.messages.forEach((m) => {
      if (m.sender_type === "user") {
        const div = document.createElement("div");
        div.className = "msg-user";
        div.innerHTML = formatRichText(m.content);
        if (m.tools?.cua_driver || m.tools?.ego_browser) {
          const names = [
            m.tools.cua_driver ? "Cua Driver" : "",
            m.tools.ego_browser ? "Ego Lite" : "",
          ].filter(Boolean);
          const record = document.createElement("div");
          record.className = "turn-tool-record";
          record.textContent = "本轮工具 · " + names.join("、");
          div.appendChild(record);
        }
        els.chatStream.appendChild(div);
      } else if (m.sender_type === "system") {
        const div = document.createElement("div");
        div.className = "msg-system";
        div.innerHTML = formatRichText(m.content);
        els.chatStream.appendChild(div);
      } else {
        const runId = m.execution?.run_id;
        const reviews = reviewsByRun.get(runId) || [];
        els.chatStream.appendChild(buildAgentMessageNode(m, false, reviews));
        if (runId && m.execution.status === "completed" && ["bulldog_rev", "opus_arbiter"].includes(m.role_id)) {
          reviewsByRun.set(runId, [...reviews, m]);
        }
      }
    });

    Object.values(state.streamingMap).forEach((streamMsg) => {
      if (streamMsg.task_id === task.id) {
        els.chatStream.appendChild(buildAgentMessageNode(streamMsg, true));
      }
    });

    els.chatStream.scrollTop = els.chatStream.scrollHeight;

    const entries = Object.entries(task.role_sessions || {});
    if (entries.length === 0) {
      els.sessionMapList.innerHTML = `<div style="font-size:12.5px;color:var(--mute);">发出首条指令后自动建立各职位独立 CLI 会话。</div>`;
    } else {
      els.sessionMapList.innerHTML = entries
        .map(([rid, sid]) => {
          const r = state.roles.find((x) => x.id === rid);
          const name = r ? r.name : rid;
          const shortSid = sid.length > 13 ? sid.slice(0, 13) + "…" : sid;
          return `<div class="mini-cli-row" style="cursor:default;"><span><strong>${escapeHtml(name)}</strong></span><span class="status-ok">#${escapeHtml(shortSid)}</span></div>`;
        })
        .join("");
    }

    const tok = Number(task.total_tokens || 0);
    els.ctxTokenLabel.textContent = tok > 0 ? `${tok.toLocaleString()} tokens` : "暂无已报告用量";

    if (els.hoseAutoApprove) {
      els.hoseAutoApprove.checked = Boolean(task.auto_approve);
    }
    if (els.chkSwarmMode) {
      els.chkSwarmMode.checked = task.swarm_mode !== false;
    }
    els.chkRehearsalFallback.checked = Boolean(task.rehearsal_fallback);
  }

  function agentMetaText(m, isStreaming) {
    const meta = m.execution || {};
    const modelStr = meta.model ? ` · ${meta.model}${meta.effort ? " (" + meta.effort + ")" : ""}` : "";
    const engineLabel = (ENGINE_NAMES[m.engine] || m.engine) + modelStr;
    const sidBadge = m.cli_session_id ? ` · #${m.cli_session_id.slice(0, 10)}` : "";
    const durBadge = !isStreaming && m.duration_ms ? ` · ${(m.duration_ms / 1000).toFixed(1)}s` : "";
    const labels = { failed: "失败", cancelled: "已取消", completed: "已完成", rehearsal: "排练" };
    const streamBadge = isStreaming ? " · 正在运行…" : labels[meta.status] ? ` · ${labels[meta.status]}` : "";
    return engineLabel + sidBadge + durBadge + streamBadge;
  }

  function streamClock(m, now) {
    const duration = (from) => {
      const seconds = Math.max(0, Math.floor((now - from) / 1000));
      return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
    };
    const last = m.lastEventAt ? ` · 距上次进度更新 ${duration(m.lastEventAt)}` : "";
    return `已运行 ${duration(m.startedAt)}${last}`;
  }

  function isCommandLogBlock(blk) {
    const t = String(blk || "").trimStart();
    return t.startsWith("执行命令：") || t.startsWith("Command: /bin/") || t.startsWith("/bin/zsh -lc ");
  }

  function splitProseAndCommandLogs(m) {
    const cmdParts = [];
    if (m.cmdLog && String(m.cmdLog).trim()) {
      cmdParts.push(String(m.cmdLog).trim());
    }
    const rawContent = String(m.content || "");
    const rawFinal = String(m.final_reply || "").trim();

    let prose = "";
    if (rawFinal) {
      const finalBlocks = rawFinal.split(/\n{2,}/);
      const cleanFinal = [];
      for (const blk of finalBlocks) {
        if (isCommandLogBlock(blk)) cmdParts.push(blk.trim());
        else cleanFinal.push(blk);
      }
      prose = cleanFinal.join("\n\n").trim();
      if (rawContent && rawContent.trim() !== rawFinal) {
        const prefix = rawContent.endsWith(rawFinal)
          ? rawContent.slice(0, rawContent.length - rawFinal.length).trim()
          : rawContent.trim();
        if (prefix) cmdParts.push(prefix);
      }
    } else if (rawContent.trim()) {
      const proseBlocks = [];
      for (const blk of rawContent.split(/\n{2,}/)) {
        if (isCommandLogBlock(blk)) cmdParts.push(blk.trim());
        else proseBlocks.push(blk);
      }
      prose = proseBlocks.join("\n\n").trim();
    }

    const combinedLogs = cmdParts.join("\n\n").trim();
    const cmdCount = combinedLogs
      ? (combinedLogs.match(/(?:^|\n)执行命令：/g) || []).length || (m.cmdCount || 1)
      : (m.cmdCount || 0);
    return { prose, cmdLogs: combinedLogs, cmdCount };
  }

  function renderAgentProseHtml(m, isStreaming, parsed) {
    const { prose, cmdLogs, cmdCount } = parsed || splitProseAndCommandLogs(m);
    const meta = m.execution || {};
    let mainHtml = "";
    if (prose) {
      mainHtml = formatRichText(prose);
    } else if (isStreaming) {
      const cmdNote = cmdCount > 0 ? `（后台已执行 ${cmdCount} 条核查命令，日志已自动收纳于下方折叠抽屉）` : "";
      mainHtml = `<div class="streaming-placeholder">正在读取工作区与执行任务${escapeHtml(cmdNote)}，完成后将在此直接呈现人类可读结论…</div>`;
    } else if (cmdLogs) {
      mainHtml = `<div class="streaming-placeholder">该轮仅执行了 ${cmdCount || 1} 条后台脚本命令，未输出独立正文结论（可展开下方「后台命令与执行记录」查看明细）。</div>`;
    }
    return mainHtml + (meta.detail ? formatRichText(meta.detail) : "");
  }

  function renderCmdDrawerInnerHtml(m, parsed) {
    const { cmdLogs, cmdCount } = parsed || splitProseAndCommandLogs(m);
    const meta = m.execution || {};
    const runFacts = [m.command_line, meta.cwd, meta.exit_code == null ? "" : `退出码 ${meta.exit_code}`].filter(Boolean);
    if (!runFacts.length && !cmdLogs) return "";
    const countLabel = cmdCount > 0 ? `（含 ${cmdCount} 条脚本命令）` : "";
    const factsHtml = runFacts.length ? `<code>${runFacts.map(escapeHtml).join("<br>")}</code>` : "";
    const logsHtml = cmdLogs
      ? `<pre class="cmd-log-pre">${escapeHtml(cmdLogs)}</pre>`
      : "";
    return `<summary>后台命令与执行记录${escapeHtml(countLabel)}</summary>${factsHtml}${logsHtml}`;
  }

  function reviewSource(review) {
    const { prose } = splitProseAndCommandLogs(review);
    const firstLine = (prose || "").trim().split("\n", 1)[0].replace(/^#+\s*/, "").replace(/\*\*/g, "");
    const characters = Array.from(firstLine);
    const excerpt = characters.slice(0, 130).join("") + (characters.length > 130 ? "…" : "");
    return `<div class="review-source"><strong>同轮 @${escapeHtml(review.role_name)} 原文</strong> ${escapeHtml(excerpt)} <a href="#message-${encodeURIComponent(review.id)}">查看完整审查</a></div>`;
  }

  function buildAgentMessageNode(m, isStreaming, reviews = []) {
    const row = document.createElement("div");
    row.className = "msg-agent";
    row.id = (isStreaming ? "stream-" : "message-") + m.id;
    const parsed = splitProseAndCommandLogs(m);
    const proseHtml = renderAgentProseHtml(m, isStreaming, parsed);
    const progress = isStreaming ? `<div class="agent-progress"><span class="run-phase" role="status">${escapeHtml(m.phase)}</span><span class="run-clock" role="timer">${streamClock(m, Date.now())}</span></div>` : "";
    const drawerInner = renderCmdDrawerInnerHtml(m, parsed);
    const cmdDrawer = `<details class="cmd-details"${drawerInner ? "" : " hidden"}>${drawerInner}</details>`;

    row.innerHTML = `
      <img class="agent-avatar" src="${escapeHtml(m.avatar || "avatars/oyster_boss.png")}" alt="${escapeHtml(m.role_name)}">
      <div class="agent-content-wrap">
        <div class="agent-header">
          <span class="agent-name">${escapeHtml(m.role_name)}</span>
          <span class="agent-meta">${escapeHtml(agentMetaText(m, isStreaming))}</span>
        </div>
        ${progress}
        ${reviews.map(reviewSource).join("")}
        <div class="agent-prose">${proseHtml}</div>
        ${cmdDrawer}
      </div>
    `;
    return row;
  }

  async function refreshGitStatus() {
    const task = activeTask();
    if (!task) return;
    const effectiveDir = task.worktree_dir || task.workspace_dir;
    els.gitDirText.textContent = effectiveDir || "未选择";
    try {
      const info = await api("inspect_git_status", { dir: effectiveDir });
      if (!info || activeTask()?.id !== task.id || (activeTask().worktree_dir || activeTask().workspace_dir) !== effectiveDir) return;
      els.gitBranchText.textContent = info.branch;
      els.gitStatText.textContent = info.summary;
      els.gitFilesBox.innerHTML = (info.files || [])
        .map((f) => `<div>${escapeHtml(f)}</div>`)
        .join("");
    } catch (err) {
      if (activeTask()?.id !== task.id || (activeTask().worktree_dir || activeTask().workspace_dir) !== effectiveDir) return;
      els.gitStatText.textContent = String(err);
      els.gitBranchText.textContent = "状态不可用";
      els.gitFilesBox.replaceChildren();
    }
  }

  function cliConnectionActions(engine) {
    const row = document.createElement("div");
    row.className = "cli-tool-note";
    row.innerHTML = `<span role="status" aria-atomic="true"></span>
      <button type="button" class="ink-pill">检查连接</button>
      <button type="button" class="ink-pill">去登录</button>`;
    const [status, check, login] = row.children;
    const name = ENGINE_NAMES[engine] || engine;
    check.setAttribute("aria-label", `${name} 检查连接`);
    login.setAttribute("aria-label", `${name} 去登录`);

    function update() {
      const result = state.cliChecks[engine];
      status.textContent = result?.detail || "可检查当前登录与连接。";
      status.className = result?.status === "ready" ? "status-ok"
        : result && result.status !== "busy" && result.status !== "opened" ? "status-warn" : "";
      check.disabled = login.disabled = result?.status === "busy";
    }

    async function run(openLogin) {
      if (state.cliChecks[engine]?.status === "busy") return;
      const pending = {
        status: "busy",
        detail: openLogin ? "正在打开终端登录…" : "正在检查连接…",
      };
      state.cliChecks[engine] = pending;
      update();
      let result;
      try {
        if (openLogin) {
          await api("open_cli_login", { engine });
          result = { status: "opened", detail: "已打开终端。完成登录后，回到这里检查连接。" };
        } else {
          result = await api("check_cli_connection", { engine });
        }
      } catch (err) {
        result = { status: "unavailable", detail: String(err) };
      }
      if (state.cliChecks[engine] === pending) state.cliChecks[engine] = result;
      update();
    }

    check.addEventListener("click", () => run(false));
    login.addEventListener("click", () => run(true));
    update();
    return row;
  }

  function renderCliPanels() {
    const installedCount = state.cliStatuses.filter((s) => s.installed).length;
    els.navCliSummary.textContent = state.cliStatuses.length
      ? `${installedCount}/${state.cliStatuses.length} 可执行`
      : state.cliScanning ? "检测中…" : "待检测";

    if (els.sharedSkillsSummary) {
      const n = (state.sharedSkills || []).length;
      const offMode = ["", "off", "none", "disabled"].includes(String(state.cliSettings.shared_skills_dir || "").trim().toLowerCase());
      els.sharedSkillsSummary.textContent = offMode
        ? "公用技能索引已关闭"
        : n > 0
        ? `已索引 ${n} 项公用技能（导演端仅注入 ~${Math.max(120, n * 23)} tokens 轻量一行摘要，不会撑爆上下文；按单仅给对应负责人挂载 0–3 项）`
        : "指定目录中暂无可用技能";
    }

    els.miniCliList.innerHTML = state.cliStatuses
      .map((s) => {
        const st = s.installed
          ? `<span class="status-ok">可执行 (${escapeHtml(s.version.replace("codex-cli ", ""))})</span>`
          : `<span class="status-warn">未连接</span>`;
        return `<div class="mini-cli-row" data-jump="cli"><span><strong>${escapeHtml(s.binary_name)}</strong> · ${escapeHtml(ENGINE_NAMES[s.engine] || s.label)}</span>${st}</div>`;
      })
      .join("");
    els.miniCliList.querySelectorAll(".mini-cli-row").forEach((el) => {
      el.addEventListener("click", () => switchView("cli"));
    });

    els.cliWizardList.innerHTML = "";
    state.cliStatuses.forEach((s) => {
      const card = document.createElement("div");
      card.className = "cli-engine-row";
      const badge = s.installed
        ? `<span class="status-ok">可执行 · ${escapeHtml(s.version)}</span>`
        : `<span class="status-warn">${escapeHtml(s.version || "不可用")}</span>`;
      const pathLine = s.installed
        ? `当前二进制：<code>${escapeHtml(s.resolved_path)}</code>`
        : `检查路径 <code>${escapeHtml(s.resolved_path || s.install_hint)}</code>`;

      card.innerHTML = `
        <div class="cli-engine-top">
          <div>
            <strong style="font-size:16px;">${escapeHtml(s.label)}</strong>
            <div style="font-size:13px;color:var(--mute);margin-top:2px;">${pathLine}</div>
          </div>
          <div>${badge}</div>
        </div>
      `;
      if (hasTauri && s.installed && (s.engine === "agy" || s.engine === "codex")) {
        card.appendChild(cliConnectionActions(s.engine));
      }
      if (s.note) {
        const note = document.createElement("div");
        note.className = "cli-tool-note";
        const text = document.createElement("span");
        text.textContent = s.note;
        note.appendChild(text);
        const url = LOCAL_TOOL_DOCS[s.engine];
        if (url) {
          const guide = document.createElement("button");
          guide.type = "button";
          guide.className = "ink-pill";
          guide.textContent = "设置说明";
          guide.setAttribute("aria-label", `${s.label} 设置说明`);
          guide.addEventListener("click", () => api("open_external_target", { path: url, target: "browser" }));
          note.appendChild(guide);
        }
        card.appendChild(note);
      }
      els.cliWizardList.appendChild(card);
    });
  }

  function renderRolesManager() {
    if (!state.selectedRoleId || !state.roles.some((r) => r.id === state.selectedRoleId)) {
      state.selectedRoleId = state.roles[0]?.id || null;
    }

    els.roleCardsGrid.innerHTML = "";
    state.roles.forEach((r) => {
      const card = document.createElement("div");
      card.className = "role-tile" + (r.id === state.selectedRoleId ? " selected" : "");
      const skillNote = r.skill_path ? `<div style="font-size:12.5px;color:var(--forest);font-weight:700;">已挂载角色技能</div>` : "";
      card.innerHTML = `
        <div class="role-tile-head">
          <img src="${escapeHtml(r.avatar)}" alt="${escapeHtml(r.name)}">
          <div style="min-width:0;flex:1;">
            <div style="font-weight:800;font-size:15.5px;">@${escapeHtml(r.name)}</div>
            <div style="font-size:13px;color:${r.user_only ? "var(--crimson)" : "var(--mute)"};font-weight:${r.user_only ? "800" : "600"};">${escapeHtml(r.title_badge || "")}</div>
            ${skillNote}
          </div>
        </div>
        <select class="role-model-select" aria-label="切换 ${escapeHtml(r.name)} 背后模型">
          ${buildPresetSelectHtml(r)}
        </select>
      `;
      card.addEventListener("click", (e) => {
        if (e.target.tagName === "SELECT") return;
        state.selectedRoleId = r.id;
        populateRoleForm(r);
        renderRolesManager();
      });
      card.querySelector("select").addEventListener("change", (e) => {
        e.stopPropagation();
        handleQuickModelChange(r, e.target.value);
      });
      els.roleCardsGrid.appendChild(card);
    });

    const selected = state.roles.find((r) => r.id === state.selectedRoleId);
    if (selected && els.editRoleId.value !== selected.id) {
      populateRoleForm(selected);
    }
  }

  function populateRoleForm(role) {
    els.editRoleId.value = role.id || "";
    els.editRoleName.value = role.name || "";
    els.editRoleBadge.value = role.title_badge || "";
    els.editRoleEngine.value = role.engine === "codex" ? "codex" : "agy";
    els.editRoleModel.value = role.model || "";
    els.editRoleEffort.value = role.effort || "high";
    els.editRoleSkill.value = role.skill_path || "";
    els.editRoleReadOnly.checked = Boolean(role.read_only);
    els.editRoleUserOnly.checked = Boolean(role.user_only);
    els.editRolePrompt.value = role.system_prompt || "";
    state.editedAvatar = role.avatar || BUILTIN_AVATARS[0].file;
    renderAvatarPicker();
  }

  function renderAvatarPicker() {
    els.avatarPickerRow.innerHTML = "";
    BUILTIN_AVATARS.forEach((av) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "avatar-choice" + (state.editedAvatar === av.file ? " picked" : "");
      btn.title = av.label;
      btn.innerHTML = `<img src="${av.file}" alt="${av.label}">`;
      btn.addEventListener("click", () => {
        state.editedAvatar = av.file;
        renderAvatarPicker();
      });
      els.avatarPickerRow.appendChild(btn);
    });
  }

  function renderAll() {
    applyPaperSetting();
    applyCollapseState();
    renderSidebar();
    renderRightModelSwitcher();
    renderStage();
    renderRolesManager();
    renderCliPanels();
  }

  /* @ MENTION AUTOCOMPLETE */
  function getFilteredMentionRoles() {
    const q = state.mentionFilter.trim().toLowerCase();
    if (!q) return state.roles;
    return state.roles.filter(
      (r) =>
        r.name.toLowerCase().includes(q) ||
        r.engine.toLowerCase().includes(q) ||
        (r.model || "").toLowerCase().includes(q) ||
        (r.title_badge || "").toLowerCase().includes(q)
    );
  }

  function renderMentionMenu() {
    const list = getFilteredMentionRoles();
    if (!state.mentionOpen || list.length === 0) {
      els.mentionMenu.classList.remove("open");
      return;
    }
    state.mentionIndex = Math.max(0, Math.min(state.mentionIndex, list.length - 1));
    const task = activeTask();
    els.mentionMenu.innerHTML = "";
    list.forEach((r, idx) => {
      const sid = task?.role_sessions?.[r.id];
      const stateText = r.user_only ? "🔒 仅你直调" : sid ? `续聊 #${sid.slice(0, 7)}` : "独立新对话";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "mention-item" + (idx === state.mentionIndex ? " active" : "");
      btn.innerHTML = `
        <img src="${escapeHtml(r.avatar)}" alt="">
        <div style="min-width:0;">
          <div class="mention-item-title">${escapeHtml(r.name)}</div>
          <div class="mention-item-sub">${escapeHtml(ENGINE_NAMES[r.engine] || r.engine)} · ${escapeHtml(r.model)}${r.effort ? " (" + escapeHtml(r.effort) + ")" : ""} · ${escapeHtml(stateText)}</div>
        </div>
      `;
      btn.addEventListener("click", () => commitMentionChoice(r));
      els.mentionMenu.appendChild(btn);
    });
    els.mentionMenu.classList.add("open");
  }

  function checkMentionTrigger() {
    const ta = els.promptInput;
    const pos = ta.selectionStart || 0;
    const before = ta.value.slice(0, pos);
    const match = before.match(/(?:^|\s)@([^\s@]*)$/);
    if (match) {
      state.mentionOpen = true;
      state.mentionFilter = match[1] || "";
      state.mentionAnchorStart = before.lastIndexOf("@");
      renderMentionMenu();
    } else {
      state.mentionOpen = false;
      els.mentionMenu.classList.remove("open");
    }
  }

  function commitMentionChoice(role) {
    const ta = els.promptInput;
    const pos = ta.selectionStart || 0;
    if (state.mentionAnchorStart >= 0) {
      const prefix = ta.value.slice(0, state.mentionAnchorStart);
      const suffix = ta.value.slice(pos);
      const inserted = `@${role.name} `;
      ta.value = prefix + inserted + suffix;
      const nextCursor = (prefix + inserted).length;
      ta.focus();
      ta.setSelectionRange(nextCursor, nextCursor);
    } else {
      insertRoleMention(role.name);
    }
    state.mentionOpen = false;
    els.mentionMenu.classList.remove("open");
  }

  function insertRoleMention(roleName) {
    const ta = els.promptInput;
    const start = ta.selectionStart ?? ta.value.length;
    const end = ta.selectionEnd ?? ta.value.length;
    const token = `@${roleName} `;
    ta.value = ta.value.slice(0, start) + token + ta.value.slice(end);
    const pos = start + token.length;
    ta.focus();
    ta.setSelectionRange(pos, pos);
  }

  function extractMentionedRoleIds(text) {
    const lower = text.toLowerCase();
    return state.roles
      .map((role) => ({ id: role.id, index: lower.indexOf("@" + role.name.toLowerCase()) }))
      .filter((hit) => hit.index >= 0)
      .sort((a, b) => a.index - b.index)
      .map((hit) => hit.id);
  }

  function setToolSelection(tools) {
    els.useCuaDriver.checked = Boolean(tools?.cua_driver);
    els.useEgoBrowser.checked = Boolean(tools?.ego_browser);
  }

  async function sendTurn() {
    const task = activeTask();
    if (!task || state.runningTurn || state.storageBlocked) return;
    const text = els.promptInput.value.trim();
    if (!text) return;

    const mentionedRoleIds = extractMentionedRoleIds(text);
    const tools = { cua_driver: els.useCuaDriver.checked, ego_browser: els.useEgoBrowser.checked };
    setToolSelection();
    els.promptInput.value = "";
    state.mentionOpen = false;
    els.mentionMenu.classList.remove("open");
    const runId = crypto.randomUUID();
    state.runningTurn = { taskId: task.id, runId };
    state.streamingMap = {};
    renderStage();

    try {
      const updated = await api("dispatch_turn", {
        taskId: task.id,
        userText: text,
        mentionedRoleIds,
        runId,
        tools,
      });
      if (updated) {
        const i = state.tasks.findIndex((t) => t.id === updated.id);
        if (i >= 0) state.tasks[i] = updated;
      }
    } catch (err) {
      if (activeTask()?.id === task.id && !state.tasks.find((t) => t.id === task.id)?.messages.some((m) => m.id === `request-${runId}`) && !els.promptInput.value) {
        els.promptInput.value = text;
        setToolSelection(tools);
      }
      popToast(String(err), "Error");
    } finally {
      if (state.runningTurn?.runId === runId) state.runningTurn = null;
      state.streamingMap = {};
      renderAll();
      refreshGitStatus();
    }
  }

  /* EVENT BINDINGS */
  els.inspectorToggleBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      state.uiCollapse.inspectorCollapsed = !state.uiCollapse.inspectorCollapsed;
      saveCollapsePrefs();
      applyCollapseState();
    });
  });

  els.collapseBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const targetId = btn.dataset.collapseTarget;
      if (!targetId) return;
      state.uiCollapse.targets[targetId] = !state.uiCollapse.targets[targetId];
      saveCollapsePrefs();
      applyCollapseState();
    });
  });

  els.navBtns.forEach((btn) => {
    btn.addEventListener("click", () => switchView(btn.dataset.view));
  });

  els.btnJumpCli.addEventListener("click", () => switchView("cli"));
  els.btnJumpRoles.addEventListener("click", () => switchView("roles"));

  els.promptInput.addEventListener("input", checkMentionTrigger);
  els.promptInput.addEventListener("click", checkMentionTrigger);
  els.promptInput.addEventListener("keydown", (e) => {
    if (state.mentionOpen) {
      const list = getFilteredMentionRoles();
      if (e.key === "ArrowDown") {
        e.preventDefault();
        state.mentionIndex = (state.mentionIndex + 1) % Math.max(1, list.length);
        renderMentionMenu();
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        state.mentionIndex = (state.mentionIndex - 1 + list.length) % Math.max(1, list.length);
        renderMentionMenu();
        return;
      }
      if ((e.key === "Enter" || e.key === "Tab") && list[state.mentionIndex]) {
        e.preventDefault();
        commitMentionChoice(list[state.mentionIndex]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        state.mentionOpen = false;
        els.mentionMenu.classList.remove("open");
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      sendTurn();
    }
  });

  els.btnSendTurn.addEventListener("click", sendTurn);

  els.btnStopTurn.addEventListener("click", async () => {
    if (!state.runningTurn || state.runningTurn.taskId !== activeTask()?.id) return;
    await api("cancel_active_turn", state.runningTurn);
    popToast("已请求停止本轮，等待进程退出", "Cut!");
  });

  els.leadRoleSelect.addEventListener("change", async () => {
    const task = activeTask();
    if (!task) return;
    const updated = await api("update_task_prefs", {
      taskId: task.id,
      autoApprove: task.auto_approve,
      rehearsalFallback: task.rehearsal_fallback,
      leadRoleId: els.leadRoleSelect.value,
      workspaceDir: null,
    });
    if (updated) {
      Object.assign(task, updated);
      renderSidebar();
    }
  });

  if (els.hoseAutoApprove) {
    els.hoseAutoApprove.addEventListener("change", async () => {
      const task = activeTask();
      if (!task) return;
      const updated = await api("update_task_prefs", {
        taskId: task.id,
        autoApprove: Boolean(els.hoseAutoApprove.checked),
        rehearsalFallback: task.rehearsal_fallback,
        leadRoleId: task.lead_role_id,
        workspaceDir: null,
      });
      if (updated) Object.assign(task, updated);
    });
  }

  if (els.chkSwarmMode) {
    els.chkSwarmMode.addEventListener("change", async () => {
      const task = activeTask();
      if (!task) return;
      const enabled = Boolean(els.chkSwarmMode.checked);
      const updated = await api("update_task_prefs", {
        taskId: task.id,
        autoApprove: task.auto_approve,
        rehearsalFallback: task.rehearsal_fallback,
        leadRoleId: task.lead_role_id,
        workspaceDir: null,
        swarmMode: enabled,
      });
      if (updated) Object.assign(task, updated);
      popToast(enabled ? "已开启导演 Swarm 自动派单与返修闭环" : "已切回单轮直通模式", enabled ? "Swarm ON" : "Manual");
    });
  }

  els.chkRehearsalFallback.addEventListener("change", async () => {
    const task = activeTask();
    if (!task) return;
    const updated = await api("update_task_prefs", {
      taskId: task.id,
      autoApprove: task.auto_approve,
      rehearsalFallback: Boolean(els.chkRehearsalFallback.checked),
      leadRoleId: task.lead_role_id,
      workspaceDir: null,
    });
    if (updated) Object.assign(task, updated);
  });

  els.btnChangeDir.addEventListener("click", async () => {
    const task = activeTask();
    if (!task) return;
    const chosen = await api("pick_directory");
    if (chosen) {
      const updated = await api("update_task_prefs", {
        taskId: task.id,
        autoApprove: task.auto_approve,
        rehearsalFallback: task.rehearsal_fallback,
        leadRoleId: task.lead_role_id,
        workspaceDir: chosen,
      });
      if (updated) {
        Object.assign(task, updated);
        renderStage();
        refreshGitStatus();
        popToast("已更新工作目录", "Linked!");
      }
    }
  });

  els.btnOpenFinder.addEventListener("click", () => {
    const task = activeTask();
    if (task) api("open_external_target", { path: task.worktree_dir || task.workspace_dir, target: "finder" });
  });

  els.btnOpenTerm.addEventListener("click", () => {
    const task = activeTask();
    if (task) api("open_external_target", { path: task.worktree_dir || task.workspace_dir, target: "terminal" });
  });

  /* NEW TASK MODAL */
  els.btnNewTask.addEventListener("click", () => {
    const cur = activeTask();
    els.newTaskTitle.value = "";
    els.newTaskDir.value = cur?.workspace_dir || "";
    els.newTaskLead.innerHTML = state.roles
      .filter((r) => !r.user_only)
      .map((r) => `<option value="${escapeHtml(r.id)}">${escapeHtml(r.name)} (${escapeHtml(r.model)})</option>`)
      .join("");
    els.newTaskModal.classList.add("open");
    els.newTaskTitle.focus();
  });

  els.btnCancelModal.addEventListener("click", () => {
    els.newTaskModal.classList.remove("open");
  });

  els.btnPickModalDir.addEventListener("click", async () => {
    const chosen = await api("pick_directory");
    if (chosen) els.newTaskDir.value = chosen;
  });

  els.newTaskForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const created = await api("create_task", {
      title: els.newTaskTitle.value,
      workspaceDir: els.newTaskDir.value,
      leadRoleId: els.newTaskLead.value,
      createWorktree: Boolean(els.newTaskWorktree.checked),
    });
    els.newTaskModal.classList.remove("open");
    if (created) {
      state.tasks.unshift(created);
      state.activeTaskId = created.id;
      switchView("stage");
      renderAll();
      refreshGitStatus();
      popToast("新剧组场次已开拍", "Action!");
    }
  });

  /* ROLE EDITOR */
  els.btnAddNewRole.addEventListener("click", () => {
    const blank = {
      id: "",
      name: "新卡司专员",
      engine: "codex",
      model: "gpt-6.2-sol",
      effort: "high",
      avatar: BUILTIN_AVATARS[7].file,
      title_badge: "专项职责",
      skill_path: "",
      system_prompt: "请在此定义该职位的职责范围与交付规范。",
      read_only: false,
      user_only: false,
    };
    state.selectedRoleId = "";
    populateRoleForm(blank);
  });

  els.roleEditorForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const payload = {
      id: els.editRoleId.value,
      name: els.editRoleName.value.trim(),
      engine: els.editRoleEngine.value,
      model: els.editRoleModel.value.trim(),
      effort: els.editRoleEffort.value,
      avatar: state.editedAvatar,
      title_badge: els.editRoleBadge.value.trim(),
      skill_path: els.editRoleSkill.value.trim(),
      system_prompt: els.editRolePrompt.value,
      read_only: Boolean(els.editRoleReadOnly.checked),
      user_only: Boolean(els.editRoleUserOnly.checked),
    };
    const nextRoles = await api("upsert_role", { role: payload });
    if (nextRoles) {
      state.roles = nextRoles;
      if (hasTauri) state.tasks = (await api("load_state")).tasks;
      state.selectedRoleId = nextRoles.find((r) => r.name === payload.name)?.id || nextRoles[0]?.id;
      renderAll();
      popToast("职位设定已保存", "Saved!");
    }
  });

  els.btnDeleteRole.addEventListener("click", async () => {
    const rid = els.editRoleId.value;
    if (!rid) return;
    try {
      const nextRoles = await api("delete_role", { roleId: rid });
      if (nextRoles) {
        state.roles = nextRoles;
      if (hasTauri) state.tasks = (await api("load_state")).tasks;
        state.selectedRoleId = nextRoles[0]?.id || null;
        if (state.roles[0]) populateRoleForm(state.roles[0]);
        renderAll();
        popToast("已删除该职位", "Removed");
      }
    } catch (err) {
      popToast(String(err), "Oops");
    }
  });

  /* CLI WIZARD */
  async function scanCli(showToast = false) {
    if (state.cliScanning) return;
    state.cliScanning = true;
    els.btnRescanCli.disabled = true;
    if (!state.cliStatuses.length) els.navCliSummary.textContent = "检测中…";
    const settings = state.cliSettings;
    try {
      const statuses = await api("scan_cli_engines");
      if (state.cliSettings === settings && statuses) state.cliStatuses = statuses;
      if (showToast) popToast("引擎与本机工具已重新检测", "Ready!");
    } catch (err) {
      popToast(String(err), "Oops");
    } finally {
      state.cliScanning = false;
      els.btnRescanCli.disabled = false;
      renderCliPanels();
    }
  }

  els.btnRescanCli.addEventListener("click", () => scanCli(true));

  els.cliPathsForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const settings = {
      agy_path: els.cfgAgyPath.value.trim(),
      codex_path: els.cfgCodexPath.value.trim(),
      shared_skills_dir: els.cfgSharedSkillsDir ? els.cfgSharedSkillsDir.value.trim() : "",
      paper_vignette: Boolean(els.cfgPaperVignette.checked),
    };
    const statuses = await api("save_cli_settings", { settings });
    for (const engine of ["agy", "codex"]) {
      if (state.cliSettings[`${engine}_path`] !== settings[`${engine}_path`]) {
        delete state.cliChecks[engine];
      }
    }
    state.cliSettings = settings;
    if (statuses) state.cliStatuses = statuses;
    if (hasTauri) {
      const refreshed = await api("load_state");
      if (refreshed?.shared_skills) state.sharedSkills = refreshed.shared_skills;
    }
    renderAll();
    popToast("路径、公用 Skills 与棉纸设置已保存", "Saved!");
  });

  /* TAURI REALTIME EVENTS */
  function renderToolApproval(request) {
    state.pendingToolApproval = request;
    els.toolApproval.hidden = !request;
    if (!request) {
      els.toolApprovalContext.textContent = "";
      els.toolApprovalDetails.textContent = "";
      return;
    }
    els.toolApprovalContext.textContent = request.role_name + " · " + request.cwd;
    els.toolApprovalDetails.textContent = [request.title, request.details].filter(Boolean).join("\n");
    els.btnRejectTool.disabled = false;
    els.btnAllowTool.disabled = !request.can_allow_once;
  }

  async function answerToolApproval(allow) {
    const request = state.pendingToolApproval;
    if (!request) return;
    els.btnAllowTool.disabled = els.btnRejectTool.disabled = true;
    try {
      await api("answer_tool_approval", {
        taskId: request.task_id,
        runId: request.run_id,
        approvalId: request.id,
        allow,
      });
      if (state.pendingToolApproval?.id === request.id) renderToolApproval(null);
    } catch (error) {
      if (state.pendingToolApproval?.id === request.id) renderToolApproval(request);
      popToast(String(error), "Oops");
    }
  }

  els.btnRejectTool.addEventListener("click", () => answerToolApproval(false));
  els.btnAllowTool.addEventListener("click", () => answerToolApproval(true));

  let clockTimer = null;
  function tickStreamClocks() {
    const messages = Object.values(state.streamingMap);
    const now = Date.now();
    for (const m of messages) {
      const clock = document.getElementById("stream-" + m.id)?.querySelector(".run-clock");
      if (clock) clock.textContent = streamClock(m, now);
    }
    clockTimer = messages.length ? setTimeout(tickStreamClocks, 1000) : null;
  }

  function onStreamEvent(p) {
    if (!p || !p.message_id) return;
    const task = state.tasks.find((t) => t.id === p.task_id);
    if (task?.messages.some((m) => m.id === p.message_id)) return;
    const now = Date.now();
    const m = state.streamingMap[p.message_id] ??= {
      id: p.message_id, task_id: p.task_id, role_id: p.role_id, role_name: p.role_name,
      engine: p.engine, avatar: p.avatar, execution: { model: p.model, effort: p.effort },
      command_line: p.command_line, is_rehearsal: p.is_rehearsal, content: "",
      cmdLog: "", cmdCount: 0,
      startedAt: Number(p.started_at) * 1000 || now, lastEventAt: 0,
      phase: `已启动 ${p.engine}，等待引擎响应`,
    };
    if (p.cli_session_id) m.cli_session_id = p.cli_session_id;
    if (p.status !== "start") m.lastEventAt = now;
    if (p.status === "progress") m.phase = p.text;
    if (p.status === "cmd_log") {
      m.cmdLog = m.cmdLog ? `${m.cmdLog}\n\n${p.text}` : String(p.text || "");
      m.cmdCount = (m.cmdCount || 0) + 1;
    }
    if (p.status === "delta") {
      m.content += p.text;
      if (p.engine !== "agy") m.phase = "正在整理交付结论";
    }
    if (p.status === "snapshot") m.content = p.text;
    if (clockTimer === null) clockTimer = setTimeout(tickStreamClocks, 1000);
    if (activeTask()?.id !== m.task_id) return;

    const chat = els.chatStream;
    const atBottom = chat.scrollHeight - chat.scrollTop - chat.clientHeight < 32;
    const row = document.getElementById("stream-" + m.id);
    if (row) {
      const parsed = splitProseAndCommandLogs(m);
      row.querySelector(".agent-meta").textContent = agentMetaText(m, true);
      const phase = row.querySelector(".run-phase");
      if (phase.textContent !== m.phase) phase.textContent = m.phase;
      row.querySelector(".run-clock").textContent = streamClock(m, now);
      if (p.status === "delta" || p.status === "snapshot" || p.status === "cmd_log") {
        row.querySelector(".agent-prose").innerHTML = renderAgentProseHtml(m, true, parsed);
      }
      if (p.status === "cmd_log") {
        const detailsEl = row.querySelector(".cmd-details");
        if (detailsEl) {
          const wasOpen = detailsEl.open;
          detailsEl.innerHTML = renderCmdDrawerInnerHtml(m, parsed);
          detailsEl.hidden = false;
          detailsEl.open = wasOpen;
        }
      }
    } else {
      chat.appendChild(buildAgentMessageNode(m, true));
    }
    if (atBottom) chat.scrollTop = chat.scrollHeight;
  }

  if (hasTauri && window.__TAURI__.event) {
    window.__TAURI__.event.listen("agent-stream", (ev) => onStreamEvent(ev.payload));
    window.__TAURI__.event.listen("tool-approval", (ev) => renderToolApproval(ev.payload));

    window.__TAURI__.event.listen("task-updated", (ev) => {
      const updated = ev.payload;
      if (!updated) return;
      if (updated.pending_run) state.runningTurn = {taskId: updated.id, runId: updated.pending_run};
      else if (state.runningTurn?.taskId === updated.id) state.runningTurn = null;
      (updated.messages || []).forEach((m) => {
        delete state.streamingMap[m.id];
      });
      const idx = state.tasks.findIndex((t) => t.id === updated.id);
      if (idx >= 0) state.tasks[idx] = updated;
      else state.tasks.unshift(updated);
      renderSidebar();
      renderStage();
    });
  }

  /* INIT */
  async function init() {
    const loaded = await api("load_state");
    if (loaded) {
      state.roles = loaded.roles || [];
      state.tasks = loaded.tasks || [];
      state.sharedSkills = loaded.shared_skills || [];
      state.cliSettings = loaded.cli_settings || state.cliSettings;
      state.storageBlocked = Boolean(loaded.read_only);
      if (loaded.active_turn) state.runningTurn = {taskId: loaded.active_turn[0], runId: loaded.active_turn[1]};
      if (loaded.pending_approval) renderToolApproval(loaded.pending_approval);
      if (loaded.startup_notice) {
        const notice = document.getElementById("storageNotice");
        notice.textContent = loaded.startup_notice;
        notice.hidden = false;
      }
      if (state.storageBlocked) els.btnSendTurn.disabled = true;
      state.activeTaskId = state.tasks[0]?.id || null;
      state.selectedRoleId = state.roles[0]?.id || null;
      if (state.roles[0]) populateRoleForm(state.roles[0]);
    }
    els.cfgAgyPath.value = state.cliSettings.agy_path || "";
    els.cfgCodexPath.value = state.cliSettings.codex_path || "";
    if (els.cfgSharedSkillsDir) {
      els.cfgSharedSkillsDir.value = state.cliSettings.shared_skills_dir || "";
    }
    renderAll();
    void scanCli();
    refreshGitStatus();

    const params = new URLSearchParams(location.search);
    if (params.get("openMention") === "1") {
      state.mentionOpen = true;
      state.mentionFilter = "";
      renderMentionMenu();
    }
    if (params.get("view")) {
      switchView(params.get("view"));
    }
  }

  window.addEventListener("unhandledrejection", (event) => {
    popToast(String(event.reason), "Error");
    renderAll();
    event.preventDefault();
  });
  init();
})();

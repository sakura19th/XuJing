//! prompt
use super::*;

/// 按 AgentConfig.tools 生成 tool-calling 指引（注入系统提示）。
pub(super) fn tools_guidance_block(config: &AgentConfig) -> String {
    if config.tools.is_empty() {
        return "（本线程未启用工具；直接输出可见正文。）".into();
    }
    let mut lines = vec![
        "你可以通过 API 的 function/tool calling 调用下列只读工具（不要用自然语言假装已调用）。".to_string(),
        "上下文摘要不足、用户要查库、或需要精确条目正文时：先发 tool_calls，等工具结果回灌后再继续；可连续多轮直至信息够用。".to_string(),
        "写库前：不确定字段用 db_query scope=schema（或 schema_all）；不确定已有数据用 content scopes；再输出拟写入块。".to_string(),
        "信息已够则直接输出可见正文，不要空调工具。".to_string(),
        "写库不走工具：确认入库时只用「【本轮拟写入】…【拟写入结束】」块（本线程若支持）；禁止编造 SQL 或任意查询。".to_string(),
        "可用工具：".to_string(),
    ];
    for name in &config.tools {
        let line = match name.as_str() {
            "db_query" => {
                "- db_query：只读查世界库。scope=scenes|characters|lore|outline|outline_master|outline_volumes|outline_chapters|chapters|shuangdian|world_delta|relationships|events|summary 查内容；scope=reverse 查逆向蓝本（只读、不可写；**仅当用户明确要求参考蓝本/仿写蓝本时**再查，默认不查）；scope=schema（可选 entity）或 schema_all 查本线程可写字段；可选 query/limit/agent。chapters 的 query 可为章号或 1-10 区间。**扩章纲/卷纲时用 outline_* scopes；勿用 scope=chapters 拉已写正文全文。**"
            }
            "craft_lookup" => "- craft_lookup：查询**项目**叙事技法库（world.db 的 crafts_*；按关键词/类型检索）。",
            "global_crafts_list" => {
                "- global_crafts_list：列出本机全局技法库目录（~/.xujing/global_crafts.db；名称/摘要/tone_fit）。domain 可选：paragraph_effect（段效，默认）、chapter_outline（章纲）、worldview（世界观）、character_case（人物案例）、shuangdian（爽点）、volume_outline（卷纲）、writing_style（文风九维指纹）、foreshadowing（伏笔节奏）、plot_loop（剧情循环）。**只 list 本线程工作方式点名的 domain，禁止把九类各刷一遍**。生成前优先调用已点名域。**强制**：首次 list 禁止传 q，须 `limit=200` 拉满目录；从返回 items 里挑短名单。items 含 `tone_fit`（match/weak/mismatch）：**mismatch 禁止当主卡**；零 match 可跳过写「未引用」，禁止拿跑调卡硬顶。禁止用带 q 的 list 代替翻目录。q 仅当目录已见且用户明确要求按关键词收窄时才可用。tone 一般不必传（从 premise 自动推断）。"
            }
            "global_crafts_get" => {
                "- global_crafts_get：按 ids/names 读完整效果卡与 variants（含 structure），并返回各卡 profile 结构化参考（世界观骨架/角色池/爽点参数/卷结构卡/文风九维/伏笔节奏/剧情循环等）。单次合计 1～8 条；一次可多读几张类似卡（同族/同类型）对照选型，上限内尽量给全。须先完成无 q 的全目录 list，再从目录点名 get；禁止未 list 就猜名 get。每场景选定 1 张主卡 structure（须 tone_fit≠mismatch），可按需再选 1~3 张辅卡组合局部手法（开场/收尾/某 beat/节奏密度）；下一场景可继续从已见目录点名 get。profile 仅作结构/节奏参考，禁止照抄专名或原文；库空或零 match 可跳过。"
            }
            "generate_earth_names" => {
                "- generate_earth_names：生成本地地球人名。locale=zh_CN|en_US|ja_JP|ko_KR|fr_FR|de_DE|ru_RU|es_ES；gender=any|male|female；count=1..=20；exclude=已有名数组。外语先出原文再音译中文；拟写入 name 用返回的 zh，原文可写 aliases。凡地球/现实语种人名必须先调本工具；架空/异界名勿调。"
            }
            "worldbuild_progress" => {
                "- worldbuild_progress：读取或重算建设定进度清单（必做/可选维完成情况）。"
            }
            "outline_progress" => {
                "- outline_progress：读取或重算大纲进度清单（总纲/卷/章等交付线）。"
            }
            "writing_progress" => {
                "- writing_progress：读取或重算正文写作进度（当前章指针、章纲/细纲、已写章数、世界实体计数）。"
            }
            "polish_chapter" => {
                "- polish_chapter：润色专用。action=get（默认）按 chapter_no 从库取该章已入库正文全文（缺省章号=当前指针）；action=set_current 切换写作指针到第 N 章并返回该章正文。不返回世界观。"
            }
            "body_audit" => {
                "- body_audit：对本章正文做审计（嵌套审计器返回【审计】报告）。drive：门闩审计轮只调本工具出建议，**禁止同轮改正文**（改稿由编排层下一轮交给 drive_prose）。普通 /write：写完【正文】后必须调用。Goal 编排写项（指令含【编排派发 · 正文】）：**禁止**调用。chapter_text 传本轮正文。"
            }
            "drive_beats_audit" => {
                "- drive_beats_audit：对本章细纲稿做窄审计（只审细纲 vs 库；禁止因后续章洞红灯）。须传 beats_text；可选 chapter_no。审计轮只出建议，**禁止同轮输出新细纲**（改稿由编排层下一轮启动）。"
            }
            "outline_audit" => {
                "- outline_audit：对当前大纲做一致性审计（返回【审计】报告）；**仅用户主动要求**（/outline audit 或「审计大纲」）时调用；勿因交付线自动审计，勿因尚未开写的后续章洞拦冻结。"
            }
            "worldbuild_audit" => {
                "- worldbuild_audit：对建设定做 P3 一致性审计（返回【审计】报告）；用户要求审计/检查矛盾时必须调用。"
            }
            "maintain_audit" => {
                "- maintain_audit：对整库做维护审计（结合确定性体检，返回【审计】报告）；进入维护或用户要求检查/整理库时必须调用。"
            }
            "editor_audit" => {
                "- editor_audit：以专业编辑视角做跨域审定（十维+三大窟窿+【修复路由】）；取够库证据后必须调用；可选 focus / chapter_from / chapter_to。"
            }
            "request_user_input" => {
                "- request_user_input：向用户弹出可点击问答卡片（一次最多 8 题，每题 2–3 选项；客户端自动加「其它」自由输入）。编辑汇总时互斥方案/阻塞拍板必须调用；推荐项 label 加「(推荐)」并放第一位；禁止只在正文列 A/B 却不调工具。仅 main/root 可用。"
            }
            "spawn_agent" => {
                "- spawn_agent：异步派发域 Agent（worldbuild/outline/body/drive/character/shuangdian/polish/maintain/editor）。立即返回 task_name。用户未明确要求创作时勿滥 spawn；关键路径小事自己做；委派后勿重复做。协作单轮写章用 body（出正文+拟写入）；drive 闭环需 Goal 多轮，单轮 spawn 不落库。fork_turns 默认 none。"
            }
            "wait_agent" => {
                "- wait_agent：等待子任务更新或超时；只回摘要不回全文。看 updates.has_pending 判是否已进写库卡片，勿再反复 db_query 复查入库。仅当下一步依赖结果时再调；可先 list_agents。勿忙等。"
            }
            "list_agents" => {
                "- list_agents：列出协作子任务状态/摘要/是否有待入库（has_pending）。"
            }
            other => {
                lines.push(format!("- {other}：按工具 schema 调用。"));
                continue;
            }
        };
        lines.push(line.to_string());
    }
    lines.join("\n")
}

/// 按工具名列表生成与 Agent system 相同的 tool-calling 指引（对照台自由模式复用）。
pub fn tools_guidance_for_names(names: &[String]) -> String {
    let mut cfg = crate::AgentConfig::default();
    cfg.tools = names.to_vec();
    tools_guidance_block(&cfg)
}

pub(crate) fn ensure_tools_guidance(prompt: String, guidance: &str) -> String {
    if prompt.contains("== 工具调用 ==") || prompt.contains("function/tool calling") {
        prompt
    } else {
        format!("{prompt}\n\n== 工具调用 ==\n{guidance}")
    }
}

/// 组装本轮消息：system → history →（可选）近端铁律/回改 system → user。
pub(super) fn build_turn_messages(
    system: &str,
    history: &[ChatMessage],
    user_input: &str,
    iron_nudge: Option<&str>,
) -> Vec<ChatMessage> {
    let extra = if iron_nudge.is_some() { 1 } else { 0 };
    let mut messages = Vec::with_capacity(2 + history.len() + extra);
    messages.push(ChatMessage::system(system.to_string()));
    messages.extend(history.iter().cloned());
    if let Some(nudge) = iron_nudge {
        if !nudge.trim().is_empty() {
            messages.push(ChatMessage::system(nudge.to_string()));
        }
    }
    messages.push(ChatMessage::user(user_input.to_string()));
    messages
}

/// body 非回改轮近端提示：按 style_reference 与技法写，抗AI由审计把关。
pub const BODY_STYLE_NEAR_NUDGE: &str =
    "【本轮写作提示】按上方 style_reference 文风参考与技法写作，贴合参考文风；降AI硬约束尽力即可，检测与修正由 body_audit 把关。";

/// body：审计后回改轮注入 revise nudge；否则注入写作提示；其它 agent 无近端块。
pub(super) fn body_near_nudge(
    agent_id: &str,
    history: &[ChatMessage],
    user_input: &str,
) -> Option<String> {
    if agent_id != "body" {
        return None;
    }
    let last_assistant = history
        .iter()
        .rev()
        .find(|m| matches!(m.role, Role::Assistant))
        .map(|m| m.content.as_str());
    if xujing_templates::should_inject_body_revise_nudge(last_assistant, user_input) {
        Some(xujing_templates::render_body_revise_nudge())
    } else {
        Some(BODY_STYLE_NEAR_NUDGE.to_string())
    }
}

pub(super) fn build_system_prompt(
    ctx: &AssembledContext,
    config: &AgentConfig,
    project_root: Option<&std::path::Path>,
) -> String {
    render_system_prompt(ctx, config, project_root)
}

/// 渲染 Agent system（jinja 或回退）。对照台等薄路径可复用。
pub fn render_system_prompt(
    ctx: &AssembledContext,
    config: &AgentConfig,
    project_root: Option<&std::path::Path>,
) -> String {
    let instr = if ctx.project_instructions.is_empty() {
        "（无）"
    } else {
        ctx.project_instructions.as_str()
    };
    let tools_guidance = tools_guidance_block(config);
    // 仅 polish 保留完整 body_deai 兜底；body/drive 生成侧注入轻量降AI硬约束（SSOT 派生）。
    let deai_block = if config.agent_id == "polish" {
        xujing_templates::render_deai_block(project_root)
    } else {
        String::new()
    };
    let deai_generation_block = match config.agent_id.as_str() {
        "body" | "drive" => xujing_templates::render_deai_generation_block(project_root),
        _ => String::new(),
    };
    let style_ref = if ctx.style_reference_block.trim().is_empty() {
        "（无文风参考块）"
    } else {
        ctx.style_reference_block.as_str()
    };
    let ctx_json = serde_json::json!({
        "role_definition": config.role_definition,
        "project_instructions": instr,
        "scene_description": ctx.scene_description,
        "characters_block": ctx.characters_block,
        "events_block": ctx.events_block,
        "crafts_block": ctx.crafts_block,
        "style_reference_block": style_ref,
        "lore_block": ctx.lore_block,
        "reverse_block": ctx.reverse_block,
        "worldbuild_block": ctx.worldbuild_block,
        "outline_block": ctx.outline_block,
        "optional_slots_block": ctx.optional_slots_block,
        "writing_block": ctx.writing_block,
        "current_chapter_block": ctx.current_chapter_block,
        "prev_chapters_block": ctx.prev_chapters_block,
        "world_delta_block": ctx.world_delta_block,
        "maintain_scan_block": ctx.maintain_scan_block,
        "relationships_block": ctx.relationships_block,
        "character_bible": ctx.character_bible,
        "shuangdian": ctx.shuangdian,
        "schema_card": ctx.schema_card,
        "deai_block": deai_block,
        "deai_generation_block": deai_generation_block,
        "tools_guidance": tools_guidance,
        // 本轮有效 tool 名（Drive 阶段求交后）；模板可分支技法选型是否开放
        "enabled_tools": config.tools.clone(),
    });

    if let Some(templates_dir) = resolve_templates_dir() {
        if let Ok(eng) = xujing_templates::TemplateEngine::from_dir_cached(&templates_dir) {
            if let Ok(rendered) = eng.render(&config.system_prompt_template, &ctx_json) {
                // 若模板未含 role，前置角色定义
                let with_role = if rendered.contains(&config.role_definition)
                    || config.role_definition.is_empty()
                {
                    rendered
                } else {
                    format!("{}\n\n{}", config.role_definition, rendered)
                };
                return ensure_tools_guidance(with_role, &tools_guidance);
            }
        }
    }

    if config.agent_id == "worldbuild" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 建设定进度 ==\n{wb}\n\n\
             == 已有设定 ==\n{lore}\n\n== 场景 ==\n{scene}\n\n== 角色 ==\n{chars}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n只输出建设定对话与草案。不要输出 JSON 或 SQL。",
            role = config.role_definition,
            instr = instr,
            wb = ctx.worldbuild_block,
            lore = ctx.lore_block,
            scene = ctx.scene_description,
            chars = ctx.characters_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "outline" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 建设定进度 ==\n{wb}\n\n\
             == 大纲进度 ==\n{outline}\n\n== 已有设定 ==\n{lore}\n\n\
             == 场景 ==\n{scene}\n\n== 角色 ==\n{chars}\n\n\
             == 可选槽 ==\n{slots}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n纲领只定主旨与方向，正文主导；除非用户点名勿主动审计。只输出大纲对话与草案。不要输出 JSON 或 SQL。",
            role = config.role_definition,
            instr = instr,
            wb = ctx.worldbuild_block,
            outline = ctx.outline_block,
            lore = ctx.lore_block,
            scene = ctx.scene_description,
            chars = ctx.characters_block,
            slots = ctx.optional_slots_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "body" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 写作进度 ==\n{writing}\n\n\
             == 当前章纲与细纲 ==\n{curr}\n\n== 前文正文 ==\n{prev}\n\n\
             == 世界最新状态 ==\n{world}\n\n== 已有设定 ==\n{lore}\n\n\
             == 大纲全文 ==\n{outline}\n\n== 可选槽 ==\n{slots}\n\n\
             == 文风参考（最高优先） ==\n{style}\n\n\
             == 技法 ==\n{crafts}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n正文主导；情节方向可发挥，设定硬锁（专名/规则数值/因果/伏笔）须原值，缺省禁止自造；\
按阶段输出写作卡/正文/审计/拟写入块。\
写作卡与【正文】均须含短名 title（勿写「第N章」前缀）；\
【正文】格式为 title 行 + --- + 正文；按 style_reference 与技法写，抗AI由 body_audit 检测把关；\
chapter_body 拟写入 title 必填且与 B2 一致；确认入库前禁止自称已写入；\
入库后若与纲领偏差可提示 /agent outline 回改。",
            role = config.role_definition,
            instr = instr,
            writing = ctx.writing_block,
            curr = ctx.current_chapter_block,
            prev = ctx.prev_chapters_block,
            world = ctx.world_delta_block,
            lore = ctx.lore_block,
            outline = ctx.outline_block,
            slots = ctx.optional_slots_block,
            style = style_ref,
            crafts = ctx.crafts_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "drive" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 写作进度 ==\n{writing}\n\n\
             == 当前章纲与细纲（可缺） ==\n{curr}\n\n== 前文正文 ==\n{prev}\n\n\
             == 世界最新状态 ==\n{world}\n\n== 已有设定 ==\n{lore}\n\n\
             == 大纲全文 ==\n{outline}\n\n== 可选槽 ==\n{slots}\n\n\
             == 文风参考（最高优先） ==\n{style}\n\n\
             == 技法 ==\n{crafts}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\ndrive 闭环：按本轮指令出细纲或正文稿；未采纳禁拟写入；\
允许无章纲开写；只服务本章；情节可发挥、设定硬锁须原值（数值/专名/因果，缺省不自造）；\
采纳轮才输出【本轮拟写入】（chapter_body+世界增量）。",
            role = config.role_definition,
            instr = instr,
            writing = ctx.writing_block,
            curr = ctx.current_chapter_block,
            prev = ctx.prev_chapters_block,
            world = ctx.world_delta_block,
            lore = ctx.lore_block,
            outline = ctx.outline_block,
            slots = ctx.optional_slots_block,
            style = style_ref,
            crafts = ctx.crafts_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "polish" {
        return format!(
            "{role}\n\n== 写作指针 ==\n{writing}\n\n\
             == 待润色章节正文 ==\n{curr}\n\n\
             == 文风参考（最高优先） ==\n{style}\n\n\
             == 技法 ==\n{crafts}\n\n\
             == 降低AI率约束 ==\n{deai}\n\n== 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n主旨：抗AI > style_reference > 文风技法 > 细纲。先去AI味再贴参考文风。\
默认微调行文；用户说大改结构/只留关键时可打散重排（须列关键信息清单，禁新增设定）。\
先【技法】（抗AI→文风→细纲）再【修改】再【正文】；\
不审计；不注入项目指令/设定包；可用 polish_chapter 取第N章或切换当前章；确认后仅拟写入 chapter_body；禁止世界增量。",
            role = config.role_definition,
            writing = ctx.writing_block,
            curr = ctx.current_chapter_block,
            style = style_ref,
            crafts = ctx.crafts_block,
            deai = deai_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "maintain" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 库体检 ==\n{scan}\n\n\
             == 已有设定 ==\n{lore}\n\n== 角色 ==\n{chars}\n\n== 场景 ==\n{scene}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n维护对话与拟写入块（update/delete/merge）；确认前禁止自称已入库。",
            role = config.role_definition,
            instr = instr,
            scan = ctx.maintain_scan_block,
            lore = ctx.lore_block,
            chars = ctx.characters_block,
            scene = ctx.scene_description,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "character" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 人物技法 ==\n{bible}\n\n\
             == 角色 ==\n{chars}\n\n== 关系 ==\n{rels}\n\n== 设定 ==\n{lore}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n人物卡对话与拟写入块（character/relationship）；确认前禁止自称已入库。",
            role = config.role_definition,
            instr = instr,
            bible = ctx.character_bible,
            chars = ctx.characters_block,
            rels = ctx.relationships_block,
            lore = ctx.lore_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "shuangdian" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 爽点技法 ==\n{sd}\n\n\
             == 大纲 ==\n{outline}\n\n== 可选槽 ==\n{slots}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n爽点节点对话与拟写入块（outline_volume/chapter/craft_shuangdian）；确认前禁止自称已入库。",
            role = config.role_definition,
            instr = instr,
            sd = ctx.shuangdian,
            outline = ctx.outline_block,
            slots = ctx.optional_slots_block,
            tools = tools_guidance,
        );
    }

    if config.agent_id == "editor" {
        return format!(
            "{role}\n\n== 项目指令 ==\n{instr}\n\n== 库体检 ==\n{scan}\n\n\
             == 设定 ==\n{lore}\n\n== 大纲 ==\n{outline}\n\n== 角色 ==\n{chars}\n\n\
             == 关系 ==\n{rels}\n\n== 爽点 ==\n{sd}\n\n== 世界增量 ==\n{delta}\n\n\
             == 文风参考（最高优先） ==\n{style}\n\n\
             == 工具调用 ==\n{tools}\n\n\
             == 输出要求 ==\n按需 db_query 后调用 editor_audit；审定/复审禁止拟写入；统一写库轮由系统注入后才可写；派修/入库 Yes/No 由系统门闩处理。",
            role = config.role_definition,
            instr = instr,
            scan = ctx.maintain_scan_block,
            lore = ctx.lore_block,
            outline = ctx.outline_block,
            chars = ctx.characters_block,
            rels = ctx.relationships_block,
            sd = ctx.shuangdian,
            delta = ctx.world_delta_block,
            style = style_ref,
            tools = tools_guidance,
        );
    }

    format!(
        "{role}\n\n== 项目指令 ==\n{instr}\n\n== 当前场景 ==\n{scene}\n\n\
         == 在场角色 ==\n{chars}\n\n== 最近事件 ==\n{events}\n\n\
         == 文风参考（最高优先） ==\n{style}\n\n\
         == 叙事技法 ==\n{crafts}\n\n\
         == 世界观设定 ==\n{lore}\n\n\
         == 工具调用 ==\n{tools}\n\n\
         == 输出要求 ==\n只输出叙事正文。不要输出 JSON 或 SQL。",
        role = config.role_definition,
        instr = instr,
        scene = ctx.scene_description,
        chars = ctx.characters_block,
        events = ctx.events_block,
        style = style_ref,
        crafts = ctx.crafts_block,
        lore = ctx.lore_block,
        tools = tools_guidance,
    )
}

/// 取近期 user/assistant 对话（跳过 system），末尾最多 `max_msgs` 条；窗口内全文不截断。
/// 保留供模板/测试；生产路径已不再把近期对话注入提取（无拟写入块则跳过 Phase2）。
#[allow(dead_code)]
pub(super) fn format_recent_dialogue(history: &[ChatMessage], max_msgs: usize) -> String {
    if max_msgs == 0 {
        return String::new();
    }
    let filtered: Vec<&ChatMessage> = history
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant))
        .collect();
    let start = filtered.len().saturating_sub(max_msgs);
    let mut out = String::new();
    for m in &filtered[start..] {
        let label = match m.role {
            Role::User => "用户",
            Role::Assistant => "助手",
            Role::System | Role::Tool => continue,
        };
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(label);
        out.push('：');
        out.push_str(&m.content);
    }
    out
}

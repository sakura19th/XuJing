# 虚静（xujing）— Agent 开发约束

> 每次改动前必读本文件；改动完成后检查是否需要同步更新。
> 本文件是**编码 Agent / 开发者**的约束文档，≠ 产品功能里的 `~/.xujing/AGENTS.md`。
> 细则以代码 / 模板 / 配置为 SSOT；历史流水见 [docs/agent-changelog.md](docs/agent-changelog.md)（非必读）。

| 字段 | 内容 |
|------|------|
| 产品名称 | 虚静 |
| 包名 / CLI | `xujing` |
| 依据 | [prd.md](prd.md) v0.4 |
| 用户文档 | 仓库根 [README.md](README.md)（GitHub 发布用，≠ 本文件） |
| 当前阶段 | Worldbuild + Outline + Body + Drive + Polish + Character + Shuangdian + Maintain + Editor + Tool Loop + Goal + Main 协作委派 + 全局技法库（只读 tool 可循环；写库仍 Phase2） |

---

## 1. 产品与命名

- 产品：CLI 优先的 AI 交互式小说引擎。
- 世界状态 **SSOT** = 项目 `world.db`（`.xujing/world.db`）。
- **全局技法库** = 本机 `~/.xujing/global_crafts.db`（跨项目；不进 world.db）：`paragraph_effect` / `chapter_outline` / `worldview` / `character_case` / `shuangdian` / `volume_outline` / `writing_style` / `foreshadowing`。
- Web：浏览 + **空闲时**白名单表编辑；CLI 持锁时只读。全局技法库可独立浏览/编辑/提取（不依赖 ProjectLock）。
- 「叙事技法（Craft）」≠ Codex Skills；勿混名。

---

## 2. 硬约束（评审否决项）

1. **模块化**：按 crate 职责分界；禁止巨型单文件混杂 TUI / SQL / Prompt / HTTP。**单文件实现 ≤1500 行**（不含大块 `#[cfg(test)]`）；超过 = 否决。建议 ≤800；已 ≥800 须**先拆再加**。
2. **扩展点**：LLM / Agent / Tool / 上下文组装 / 技法进化 / Slash / 评估 / OutputHandler / SessionStore / Compactor / Subagent / MCP / Collaboration / **Goal** → 一律 **trait + Registry + 配置启用**。
3. **禁止**散落 `match "openai" => …` / 巨型 `if cmd == …`；业务只依赖 trait。
4. **禁止**在 Rust 源码硬拼大段 Prompt / SQL；模板在 `templates/`，SQL 经仓库或安全绑定模板。
5. **流式展示**：用户可见定稿**仅** `Narrative` 正文；工具/审计禁止把可执行 SQL / 原始 payload 当终叙事。例外：`/extract` 与 Tool Loop / 嵌套审计可尾窗预览（默认最新 10 行，非定稿）。**思维链** `ReasoningDelta` 可上屏，**不**写入 transcript / DB / 章节。
6. **写回**：生成 → 提取 `state_changes` → pending → 审批 → 事务 commit；Esc/失败默认不 commit。读库可用 **Tool Loop**；写库**不**经模型 `db_write`，统一 Phase2 / 拟写入块。
7. **CLI 不直接写 SQL / 拼 Prompt**；Web **禁止**复制 Agent 逻辑；Web 写库须经 `xujing-db` 白名单 API。
8. 领域枚举以 **DB / 配置种子** 为权威；Rust 侧开放字符串或可扩展枚举。
9. **借鉴 Codex**：新交互/Agent/Tool 先查 [`docs/codex-main`](docs/codex-main)；协议可缩到 Chat Completions；写库仍守 pending。
10. **说明要通俗易懂**：文档/关键注释/用户可见说明用通俗中文；术语先人话再点名；讲清「为什么」和「会看到什么」。

---

## 3. 已拍板技术决策

| 项 | 决定 |
|----|------|
| 语言 / DB | Rust 2021；**本期仅 SQLite** |
| Agent 配置 | `config/*_agent.json`；system 模板在 `templates/`；全局 `~/.xujing/llm.toml` 覆盖 model/provider |
| Web | `xujing-web`：axum + React SPA（`web/`）；默认 `127.0.0.1:7878` |
| CLI 锁 | `.xujing/cli.lock`；`run` 获取、退出释放；`xujing unlock` 强制清除 |
| Web 写门闩 | **仅** `ProjectLock` 未持有时可写；持锁浏览只读、写 API **403「CLI 占用」** |
| 可写表白名单 | `scenes` `characters` `character_states` `events` `crafts_writing_styles` `crafts_shuangdian` `crafts_character` `crafts_foreshadowing` `crafts_outline_master` `crafts_outline_volume_chapter` `crafts_outline_beats` `crafts_custom` `outputs` `lore_entries` `outline_docs` `outline_master` `outline_volumes` `outline_chapters` `outline_beats` `outline_refs` `chapters` `items` `item_states` `faction_states` `relationships` `reverse_custom`（禁改 migrations / `*_state` 手改 / sessions 元数据；**`reverse_runs`/`reverse_payloads` 只读**） |
| Web 编辑 | 单行 CRUD + 二次确认；审计 `web_edit_logs`；无通用 undo。正文例外：`chapter_body_revisions` 可预览/恢复 |
| 大纲标题 | 卷/章人眼「第N卷/章 {短名}」；`title` 存短名 |
| Tool Loop | 流式+续轮；有正文定稿禁扔掉重问；写库仍 Phase2 |
| LLM | `stub` / `openai_compatible`；profiles 在 `~/.xujing/llm.toml`；Key：环境变量 → profile `api_key` →（可选）`credentials.enc`；无 key 报错不静默 stub；示例见 [`config/llm.toml.example`](config/llm.toml.example) |
| `/model` | 只切 **default** profile；routing 钉死的用途不受影响；`drive_prose` 空时先跟 `drive` 再 default |
| `drive_prose` | Drive **正文 gen/revise（含按审计改稿）** 专用 routing；细纲 gen/改/审计编排与采纳用 `drive`；嵌套 audit 用 `body_audit`/`drive_beats_audit` |
| Schema | 迁移权威见 [`crates/xujing-db/src/migrate.rs`](crates/xujing-db/src/migrate.rs)（当前至 v16，含 reverse 蓝本、章节修订、`plot_enrichment` 等） |
| 预留 stub | `AiAutoExtractAssembler`、`NoopMcpBridge`、`NoopCollaborationHub`、`NoopEvaluator` |

### Agent tools（`db_write` 注册但不暴露给模型）

| Agent | tools |
|-------|--------|
| narrative (main) | `db_query` `craft_lookup` `generate_earth_names` `reference_read` `get_goal` `update_goal` `request_user_input` `spawn_agent` `wait_agent` `list_agents` |
| worldbuild | `db_query` `worldbuild_progress` `worldbuild_audit` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| outline | `db_query` `outline_progress` `outline_audit` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| body | `db_query` `writing_progress` `craft_lookup` `reference_read` `global_crafts_list` `global_crafts_get` `body_audit`（**无** goal 工具；自由写） |
| drive | 配置同 body + `drive_beats_audit`；**运行时按 `DriveRuntime.allowed_tools` 求交**：细纲 gen=`global_crafts_*`+lookup+`reference_read`+query+progress；细纲 revise=仅 `db_query`+`reference_read`（**禁技法选型**）；细纲 audit=`drive_beats_audit`(+query)；**正文 gen/revise=`db_query`+`reference_read`（查设定核对硬锁，禁技法选型）**；章级正文 audit=`body_audit`(full)；采纳=空。**审计与改稿分轮**：审计只出建议；改稿另轮（正文用 `drive_prose`） |
| maintain | `db_query` `maintain_audit` |
| character | `db_query` `craft_lookup` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| shuangdian | `db_query` `craft_lookup` `reference_read` `global_crafts_list` `global_crafts_get` |
| editor | `db_query` `editor_audit` `request_user_input` |
| polish | `craft_lookup` `global_crafts_list` `global_crafts_get` `polish_chapter` |

### Main 协作委派（非 Goal）

- **定位**：`/agent main`（narrative）结对导演：会话/澄清/编排/汇报；**禁止亲自写正文或【本轮拟写入】**；一切创作/写库 → `spawn_agent` → `wait_agent`/`list_agents`。**不**替代 `/goal` 长链路 checklist。
- **实现**：`xujing-core::CollabRuntime`（SessionMeta.collab 摘要）+ `xujing-agent` collab 工具（Tool Loop 回调，禁直接 invoke）+ CLI `tui/collab.rs`（mailbox、流式前缀 `〔agent/task〕`、pending 门闩、Esc 连带取消）。
- **task**：由 main 根据用户要求自行组织完整指令（目标/章号/方向/硬约束/交付）；系统仅加一句极简纪律前缀，不机械拼装模板。
- **写章选域**：协作单轮写章/改章 → **`body`**（task 须要求正文+【本轮拟写入】；单轮可落库）；**`drive` 闭环**（细纲→正文→采纳）仅 Goal/`/write` 多轮编排，单轮 spawn 不落库，协作下勿用 drive 写章。
- **落库判断**：`wait_agent`/`list_agents` 的 `has_pending=true` 即写库块已进卡片门闩；勿再反复 `db_query` 复查是否入库。
- **硬规则**：白名单 `worldbuild|outline|body|drive|character|shuangdian|polish|maintain|editor`；禁 main/递归；子轮深度锁 1（无 collab/goal/request_user_input）；默认 `fork_turns=none`；并发默认 3；Goal `executing|verifying` 时 spawn 拒绝；写库仍 pending 卡片；`[agent].max_tool_rounds` 默认 12（main 编排回合余量）。

### Goal（不可破）

- 入口：`/goal` = Assist（全部门闩用户卡片）；`/goal-auto` = Unattended（LLM 代确认，非静默 Auto）。确认档写入 `ThreadGoal.confirm`。
- 流程：`planning`（主模型 checklist）→ `executing`（派发域 Agent）→ 全勾后 `verifying` → complete / 重计划。**每次设目标新建 Goal**（清计划/运行时，不清世界库）。
- **派发隔离**：域 Agent 无总目标、空 transcript；指令仅本项 title/brief/章号。`get_goal`/`update_goal` **仅 narrative**。
- **打勾**：动作发生后 Goal LLM 对照项标题判断；黄灯可完成；禁仅凭绿灯/已有正文秒勾；not_done+retry ≤2；审计红灯/无总评硬覆盖 `done=false`。
- **写章默认 `drive.chapter`**（`/write <章号> [要求]` 同）：**人手**先效果澄清（Clarify：铰链提问或【效果】草案→用户确认）→细纲 gen→AuditBeats（**只建议**）→红则改细纲（≤2）→非红 **整章一次生成正文**（`drive_prose`，约 2500–3500 字，不再按拍分镜）→铁律预检→`body_audit`(full) 整章审→红则改正文（≤2）→采纳。**Unattended（`/goal-auto`）跳过效果澄清**直接细纲。fallback 与 `goal_plan` 对齐：每章只排 `drive.chapter`（闭环已含审+采纳），**不再强制** `body.audit`。`body.set_chapter` 仅用户明确自由写。`body.audit` **按章**就绪。
- **交付门闩**：拟写入未闭合/空响应/无拟写入/铁律自检失败，同项最多重试 2 次后暂停。
- **审计红灯闭环**：ForceAudit 须文末 `总评：红灯|黄灯|绿灯`；红灯 → 域 Agent 修补写库 → 再 ForceAudit（`max_audit_fix_rounds`，默认 2）。`audit_mode`：`minimal` 只修致命红；`strict` 红+黄同修。修补轮定点改句、禁整章换皮；**须跨 entity 一致性**（同规则多实体引用用 `db_query` 逐一同步）。修补摘录保【矛盾定点】/清单红项/总评。**同一红项跨轮重复（签名重叠）判 stalled 直接转用户介入，不再空转**。Unattended 修补写回直接入库再复审。用尽仍红默认暂停；`auto_accept_audit_exhaust` 或 Unattended+仅文风红可采纳。**修补写库 title/name 沿用原条目原名，禁「（审计修补版）」等后缀**（upsert 按 entry_type+title/name 精确匹配，后缀会新建双源条目）；**数值/公式改动须与全库其它引用处常量自洽**（如校准后灵觉 1→5 需 4 属性点=40 积分，非 1 属性点）。
- **Drive 审计闭环**：细纲/正文审计后编排层优先取审计 tool 完整输出（含标准 `总评：` 行）作灯色依据，模型复述作回退；nudge 强制复述保留总评行。`DRIVE_MAX_AUDIT_FIX_ROUNDS`（默认 2）内**仅红灯**自动改稿；**黄灯（含无人值守）不强制改稿**，直接进采纳门闩；无人值守时门闩由 LLM 代确认（与 Goal 一致）。正文修补轮用尽后：**仅文风类红灯（`ai_smell`/`style_taboo`）且无人值守 → 默认采纳**，避免「改不完的 AI 味」死循环；**报号连排（`roster_cadence`）非文风类**，用尽仍红不默认采纳。灯色解析失败保守视为未通过，绝不误放行。**采纳写正文**：编排层从会话【正文】草稿确定性拆出纯正文（`split_prose_draft`）注入 `chapter_body`，不依赖模型抄写整章；`body: |` 多行解析按 literal 处理，正文内 `title:`/`---` 不截断 body。**章短名**：正文短名取 `parse_drive_title`（正文 `title:` 优先、细纲回退），`split_prose_draft` 拆出纯正文 body，禁止 `title:`/`---` 混入 body。**交付门闩**：拟写入含 `chapter_body` 但写库失败（过短/解析空/缺 outline_chapter_id）→ 禁止 `DriveStage::Done`、禁止「已采纳入库」，计入 Goal 交付失败（≤2 后暂停）。**event/character_state 场景引用**：`scene_id` 为中文名或 `scene_name` 时按名查 `scenes` 解析为 UUID，找不到落空（不写中文名当 FK 导致整条失败）。**锁字保真**：细纲 `lock_terms:` 块抽锁字清单注入正文/改稿 prompt（块止于顶层字段或 `【细纲结束】`，禁吞结束标记）；`body_audit` 传 `beats_ref` 以细纲原文核对锁字原字兑现，近义改写红灯。**细纲人物温度**：半数以上拍摘要仅为核验步骤、无对照/内心/反常 → `beat_temperature` 红。**结构门闩**：细纲须含【细纲】块+编号 beats+`ending_hook` 行，gen/revise 输出无效直接另开改稿轮（计 fix_count），审计非红但结构无效也强制改稿。**幂等**：已写章无人值守自动跳过（planner 置 Done 不重派）；手动 `/drive` 对已有正文弹重写确认。
- **修订/仿写**：须 nudge∧commit 才就绪；禁交付线/已有正文秒勾；重写计划禁先审旧稿。Goal **不**排 extract/reverse。
- maintain delete/merge **不**经 Goal。落盘：`ThreadGoal` + `runtime` 进 SessionMeta；`/resume` 恢复编排、**不覆盖 world.db**。
- 配置：`[goal]`；模板 `goal_*.jinja`；细节在 `xujing-agent/src/goal/` + `xujing-core/src/goal.rs`。

### `/extract` 与 `/gc`（互斥边界）

| | `/extract` | `/gc` / `/global-crafts` |
|--|------------|--------------------------|
| 写哪 | 项目 `world.db`（crafts_* / reverse_*） | 本机 `global_crafts.db` |
| kind / domain | `writing_style`（默认）、`outline_master`/`vc`/`beats`、`character`、`shuangdian`、`custom` | `pe`/`co`/`wv`/`cc`/`sd`/`vo`/`ws`/`fh`/`all` |
| 拒绝 | pe/co/wv/cc/sd/vo/fh → 请改 `/gc`；`ws` 仍是项目文风 | — |
| reverse | 人手；既有 kind → `reverse_runs`/`reverse_payloads`（只读蓝本）；`custom` → `reverse_custom`；**不**写世界表 | — |
| resume | 无参只选**项目**最新未完成；全局 run 自动分流 `/gc` | 无参只选**全局**最新未完成 |
| 消费 | `craft_lookup` / 归属槽注入 | `global_crafts_list` / `global_crafts_get` |

切分：`--chapters` / `--chunks`（范围 N 或 A-B）；`/gc` 另有 `--chapter`/`--chunk` 互斥；`[extractor].window_tokens`（0=不切窗；全部 `/gc` 域 TokenChunk 超阈时 `analysis_windows`/`soft_windows`）；`[extractor].max_parallel`（默认 4，`/gc run all` 域级并发上限）。UTF-8 失败回退 GBK。细则：`xujing-craft` + `templates/extractor_*`。`/gc wv|cc` 全书 LLM 合并失败时用累积 `worldview_pool`/`character_case_pool` 确定性入库（不写空壳卡；cc 含专名待人工去专名，TUI/Web 收尾提示降级警告）。pe/co/ws 单窗 LLM 失败记 `*_failed_units.json`、保留已成功窗（对齐 wv 族）；pe/co 续跑仍尊重 `run_meta.unit_indices`（旧 scout 子集），新 all 显式清空。
`/gc run all`：八类按 pe→co→wv→cc→sd→vo→ws→fh；**默认 chunk**；先点名主角+4 人再提 cc；**八域全书同款切窗**（无 pe/co 优例筛选）；**默认域级并行**（permit 在任务内；进度按域分路，思维链按域进侧栏、不抢他域尾窗）；`--sequential` 顺序；父 run 前缀 `all_`（状态在 `all_checkpoint.json`，通用 stage 仍写 `checkpoint.json`）。未完成或部分失败**不**标 done，`/gc resume` 在原 `all_*` 目录续跑失败域（禁止新开父 run；旧停在 scout 的 checkpoint 跳过挑选直接 domains）。

### 写作与技法优先级

1. 项目根 `style_reference.txt`（硬加载·最高）
2. 项目 `reference/` 参考文档（世界观/设定/时间线等，支持 txt/md/html；仅注入目录清单，**按需 `reference_read` 读全文**；涉设定核对时硬约束，不凭空猜测）
3. 全局技法八类（生成侧优先 list→get 选型；本章首次 list **禁 `q`**、`limit=200`；get 单次可点名 1～8 张卡，选 **1 张主卡**定主 structure + 1~3 张辅卡取局部手法组合，禁机械拼装多套 structure；返回含各卡 `profile_json` 结构化参考，仅作结构/节奏参考，禁止照搬专名或原文）
   - **文风**：`style_reference.txt` > 全局 `writing_style` > 项目 `crafts_writing_styles`；body 自由写强制 list/get 主文风卡；Drive 正文仍禁技法选型
   - **伏笔**：全局 `foreshadowing` 为可换皮节奏卡；outline 起草 `foreshadow_json` 前与 Drive 细纲强制；不落地项目 `/extract`
4. 项目 `crafts_*`（辅助）
5. 内置中国网文默认（`config/default_cn_web_novel_style.txt`）

- **抗 AI**：body/drive **不**注入完整 `body_deai`；靠 `body_audit` + B4/Goal 定点修；polish 保留兜底。规则：`config/body_deai_rules.json` + `templates/body_deai.jinja`。禁填充式「谁没有做什么」叙述腔（对白/情节必需否定/范文人物对照放行）。铁律扫描（先否后肯）跳过「是不是」、不误伤「不是一个 X」金句。
- **文风贴合**：Drive 正文 gen/改稿用户指令近端注入 `style_reference` 摘录；与简易抗 AI 冲突时范文句式听参考。正文审计 `ai_smell`/`style_taboo` 正向贴合（明显不像才红；程序化扫描未过仍可红）。章禁报号连排。
- 浅白 / 读者解释：`plain_reader_level.jinja` / `reader_explain.jinja`（独立硬约束）。
- 创意发挥：创作型 Agent（body/drive/narrative/outline/worldbuild/character/shuangdian）注入 `creative_flare.jinja`——优先不寻常、反套路；不得破坏硬锁与可读性。
- 技法自检：消费技法 Agent 可见旁白须以 `【技法】…【技法结束】` 开头（`craft_self_check.jinja`）。
- 归属 Agent 注入完整 `profile_json`；跨线程仅 `prompt_block`。逆向蓝本**不**被动注入，按需 `db_query scope=reverse`。
- **拟写入**：仅完整 `【本轮拟写入】…【拟写入结束】` 产生 pending；字段名须字母/`_` 开头。

### 各 Agent 一句话

| 线程 | 要点 |
|------|------|
| main / narrative | 结对导演：澄清+卡片提问+强制异步委派域 Agent；禁止亲自写正文/写库 |
| worldbuild | 开书必做维（仅设定、不含剧情与开场；清单见 `worldbuild_checklist.json`；禁写 scene） |
| outline | 方向级纲领；O1 写开场 scene（地点/时间/初始处境/激励事件），第1章须落地该开场；O5 审计**仅用户主动**；不审未发生后续洞 |
| body | 自由正文/跳过细纲；B2 title+正文 → audit → 拟写入；**非**默认写章 |
| drive | **默认写章**：效果确认→细纲→审细纲→**整章一次写正文**→`body_audit`(full) 审正文→采纳；草稿 SessionMeta |
| polish | 抗AI > style_ref > 技法；默认真微调；可结构大改；仅 `chapter_body` |
| character | 完整卡+关系；worldbuild 仅 L1 简卡 |
| shuangdian | 卷/章爽点节点 S0–S4 |
| maintain | 体检+audit+update/delete/merge；删前快照 |
| editor | 手动审定→草案→汇总卡片→统一拟写入；≠ Goal |

审计 tool：`*_audit` 嵌套 LLM；`strict`（零通融+清单 severity=red 唯一红源；自拟五维降权为附加观察，红仅作黄灯建议；证据从红）/ `minimal`（仅致命红）；文末强制总评灯色。直调：`/write|outline|worldbuild|maintain|editor audit`。

### Slash 索引

```
/help /status /mode
/sessions /resume [id前缀] /fork [turn] /rewind /compact
/agent [main|worldbuild|outline|body|drive|maintain|character|shuangdian|editor|polish|lore]
/skip /worldbuild /outline [audit] /write [<章号> [要求]=Drive闭环|status|audit] /drive /maintain [audit] /editor [audit]
/goal|/goal-auto [<目标>|pause|resume|clear|status]
/extract [run|reverse|resume|back|runs]  /gc|/global-crafts [run|resume|runs]
/craft /usage /scene /character /model /history /save
```

- `/resume`：恢复 transcript + agent_thread + goal runtime；**不覆盖 world.db**（库回退用 `/rewind`）。
- Tab 补全来自 `CommandRegistry`（禁 TUI 硬编码指令名列表）。
- 确认 UI：统一可点击问答卡片（非打字 Yes/No）。

### CLI / 路径 / Web

```
xujing init | run | serve [--port 7878] | unlock | secrets set|clear | llm-check
```

```
项目/.xujing/{world.db,cli.lock,sessions/,snapshots/,compare_runs/,extractor_runs/}
项目/{extractor/,reference/,style_reference.txt}
~/.xujing/{llm.toml,global_crafts.db,credentials.enc,AGENTS.md}
仓库/{config/*_agent.json,templates/,web/,typecho/XujingCompare/}
```

Web API 权威：[`crates/xujing-web/src/routes/`](crates/xujing-web/src/routes/)。全局技法提取与 CLI `/gc` 同语义。模型对照台：独立横评、不写 chapters、快照在 `.xujing/compare_runs/`。

正文配置（项目 `xujing.toml`）：`[writing] prev_chapters` / `inject_full_world_delta`；`[extractor] chunk_tokens` / `window_tokens` 等。写第 N 章时世界增量按章截断到开写前。

里程碑 M1–M5 及主 Agent 已完成；明确不做见 [`待深化项.md`](待深化项.md)。

---

## 4. 代码规范

- Edition 2021；库 `thiserror`、二进制 `anyhow`；`cargo test --workspace` 须绿。
- **安装**：优先仓库根 `install.bat`。禁止默认裸 `cargo install`（易刷 crates.io 超时）；必要时加 `--offline`。
- **发布打包**：Windows `package.bat` → `dist/xujing-v*-windows-x64.zip`；macOS 须在 Mac 上 `./package-mac.sh`（可设 `TARGET=x86_64-apple-darwin`）→ `macos-arm64|x64.zip`（`package-mac.bat` 仅 Windows 提示）。CI：`.github/workflows/package.yml`（手动 / 推送 `v*` 标签 → Artifact + Release）。
- **功能更新收尾（强制）**：
  1. `cargo test --workspace`（或相关 crate `--lib`）
  2. `install.bat`（或 release 编译后拷 `xujing.exe` 到 `%USERPROFILE%\.cargo\bin`）
  3. `xujing --version` 能跑
- **大文件拆分**（对齐 §2.1）：
  1. 硬顶 1500 / 软顶 800；≥800 **先拆再加**
  2. `foo.rs` → `foo/mod.rs` + 子文件；**对外路径与 crate 根 `pub use` 不变**
  3. 多文件 `impl Type` 按域分；禁整份拷贝、双重定义
  4. 只搬文件不改行为；每目标 `cargo test -p <crate>`

### 当前 ≥800 热点（先拆再加）

| 簇 | 代表（约行） |
|----|----------------|
| craft 同构提取 | `paragraph_effect` ~1288、`shuangdian_case`/`character_case`/`worldview`/`reverse` ~1037–1155 |
| db | `repo/mod` ~1158、`migrate` ~1014、maintain/outline/body/global_crafts/crafts 多个 900+ |
| cli / core | `complete` ~1080、`tui/editor` ~1069、`goal.rs` ~1057、`main`/`tool_loop` 等 |
| web | `app.css` ~1065、`GlobalCraftsPane.tsx` ~831 |

不计债：`docs/codex-main/**`、研究文档、lockfile、static 打包产物。优先收益：craft 公共 pipeline。

---

## 5. crate 边界与命令

```text
web/                 # Vite+React → xujing-web/static
crates/
  xujing-cli/        # TUI、serve/unlock、secrets、llm-check、锁
  xujing-web/        # axum API + SPA；routes/ 按 HTTP 域
  xujing-core/       # lock、config、pending、session、goal 模型
  xujing-agent/      # Narrative、tools、audit_tool、goal 编排
  xujing-context/    # SqlTemplate + stub
  xujing-craft/      # /extract 与 /gc 提取器
  xujing-db/         # migrate、repo、web_edit、global_crafts
  xujing-commands/   # slash + completions
  xujing-llm/        # Stub + OpenAI 兼容 + compare
  xujing-templates/
```

```bash
cargo test --workspace
cd web && npm install && npm run build   # 改了前端时
install.bat                              # 推荐 release 安装
package.bat                              # Windows 发布 zip
# macOS：在 Mac 上 ./package-mac.sh（Windows 上 package-mac.bat 仅提示）
# CI：.github/workflows/package.yml（手动或 git push tag v*）
xujing init --name 试作 --path ./my-novel
xujing run --project ./my-novel
xujing serve --project ./my-novel
xujing unlock --project ./my-novel
xujing llm-check --project ./my-novel
```

---

## 6. 工作方式

1. 读本文件 → 做一小步 → 验证 → **打包安装通过** → 必要时更新本文件（行为变更另在 changelog 顶部加一行）→ 汇报。
2. 不确定先问；解释遵守 §2.10。
3. 一步一验；结束前必须按 §4 收尾，不得只编译不安装。

### 最近变更（全文见 changelog）

| 日期 | 变更 |
|------|------|
| 2026-08-17 | **`/gc` 并行预览与切窗韧性**：思维链按域分侧栏（`思维链 ·` 不进域键、他域不抢焦点）；pe/co/ws 单窗 LLM 失败记 `*_failed_units.json` 并保留已成功窗；pe/co 续跑仍尊重 `unit_indices`；Web 全量摘要 `chapters_analyzed` 取各域 units 最大值；提取进度从 `render.rs` 拆到 `extract_preview.rs` |
| 2026-08-17 | **发布 CI**：`.github/workflows/package.yml` 打 Windows exe zip + macOS arm64/x64；手动或 `v*` 标签发 Release；`package-mac.sh` 支持 `TARGET=` |
| 2026-08-17 | **`/gc` 统一世界观切窗 + all 真并行**：`analysis_windows` 为 pe/co/ws 与 wv 族共用；去掉 pe/co 优例 scout；`/gc run all` 默认并行（`--sequential` 顺序），permit 进 spawn 内，进度按域分路不打断 |
| 2026-08-16 | **`/gc run all` 全量提取**：八类；默认 chunk；点名主角+4；父 run `all_` 在原目录续跑；部分失败不标 done；Web「提取全部」 |
| 2026-08-16 | **`/gc` 八类**：新增 `writing_style`（一书一文风九维指纹，`wsg_`；仿 wv 整卡替换）与 `foreshadowing`（伏笔节奏同族并卡，`fh_`；仿 vo）；`/extract ws` 仍项目文风，`/extract fh` 导向 `/gc`；消费侧 body/polish 文风、outline+drive 细纲伏笔 |
| 2026-08-16 | **喜剧基调防压迫**：`genre_from_text` 优先命中喜剧/搞笑/轻小说→`xiju` 种子；`global_crafts_list` 按 premise 推断 tone、返回 `tone_fit`，mismatch 沉底禁主卡，零 match 可「未引用」；Goal/大纲/Drive 澄清/conflict_seed 按喜剧分叉，禁默认「紧张→小挫→钩」与生存/暴露主轴 |
| 2026-08-16 | **Drive 回归整章一次生成（取消按拍）**：删 `tui/drive/shot.rs` 拍循环编排（GenShot/镜级 `drive_shot_audit`/拼接/`body_audit scope=stitch`）；正文改为**整章一次生成**（新增 `render_drive_prose_gen` + `drive_prose_gen.jinja`）→ 铁律预检 → `body_audit`(full) 整章审 → 正文门闩；`prose.rs` 增 `start_drive_prose_gen`/`start_drive_prose_audit`，`DriveRuntime.allowed_tools` 去掉拍循环分支（`AuditProse` 恒 `body_audit`）。**dsh 门闩卡注入审计灯色**：`headless.rs` 在卡片 `context.summary` 追加 `drive_gate_context_summary`（stage/字数/审计总评/定点），DSH 看卡即决策；插件 skill/index/README 同步「红改黄收、不追黄灯、最多改一次收口」 |
| 2026-08-16 | **无头门闩 dsh 模式（DSH 代替人类点卡片）**：`xujing exec` 新增 `--gate auto|dsh`；dsh 下 `/goal` 保持 Assist，写库/计划/验收/Drive 每张门闩卡片落盘 `.xujing/gate.json` 并轮询 `.xujing/gate.answer.json`（新增 `gate_sink.rs`），DSH 经插件 `xujing_gate_read/answer/wait` 逐张作答后继续，杜绝 `/goal-auto` 内部 LLM 代确认；`auto` 保留原无人值守行为。dsh-plugin 增后台 `ctx.shell.start` 进程 + 三工具 + `xujing_exec.gate` 参数。**门闩防护**：Drive 门闩未识别选项（含越界 choice 落「其它」）重新挂卡、绝不兜底采纳/进正文；「修改」须带 note（无 note 重挂卡、卡上下文提示 DSH 补意见）；答案漏题视为无效继续等；dsh 墙钟放宽 4h（auto 仍 1h） |
| 2026-08-16 | **无头 exec + DSH 插件 dsh-xujing**：新增 `xujing exec --message …`（复用 RunParams 与 Drive/Goal/审计闭环，非 TUI 跑单轮/无人值守目标并落库，`--out` 出 JSON 报告，退出码语义化，`--max-turns` 空闲边界截停）；`finish_run` 拆成 `prepare_session`/`acquire_project_lock`/`build_run_params` 共享给 `headless::run`；`pump_gen_msgs` 增 `headless` 旗标（无头下 `NeedUserInput` 自动取消）。仓库根新增 `dsh-plugin/`（DSH bundle：`xujing_status`/`xujing_exec`/`xujing_db_query`/`xujing_build` 四工具 + `xujing-autopilot` skill + `tool:xujing` 提示词段），装进 `dsh web` profile 后可在网页端自动指挥虚静写作。**去AI味铁律强化**：铁律扫描新增「段末升华」禁词表与「三段排比」检测（句号式 + 顿号连排式，共用尾词判定）；默认文风/`body_deai_rules`/body 与 drive 系统提示改「句长长短交替硬约束」（15～30 主力 + ≤10 落锤 + ≥40 铺陈）、对白占三四成、吐槽内心、比喻每千字 ≤3；`global_crafts` list/get 改只读打开、库未建时降级空目录 |
| 2026-08-15 | **Drive 写章前效果确认**：人手 `/write`/`/drive`/`/goal` 先 Clarify（铰链或【效果】草案→确认）再细纲；`/goal-auto` 跳过；`/write <章号> [要求]` 与 `/drive` 对齐 |
| 2026-08-14 | **开场归大纲**：建设定删 `opening_scene`、硬禁 scene；outline O1 写开场 scene，第1章须落地；大纲清单新增必做 `opening_scene` |
| 2026-08-14 | **压清单腔 + 锁字脏项**：细纲半数拍无人物温度红；镜级/stitch 报号连排红（非文风）；接缝禁复贴末句；`lock_terms` 块止于【细纲结束】 |
| 2026-08-14 | **Drive 一拍一镜**：正文按细纲 beats 逐拍生成（末句续写+可选 pe:）→每拍 `drive_shot_audit`→拼接→`body_audit scope=stitch` 章级换题审；`DriveRuntime` 增 shot_*；拆分 tui/drive 与 agent/drive |
| 2026-08-13 | **Main 强制委派**：narrative 禁止亲自写正文/【本轮拟写入】；创作一律 spawn；task 由 main 自行组织，系统仅极简纪律前缀（去 goal_item_task 拼装） |
| 2026-08-12 | **Main 协作委派（Codex spawn+wait）**：narrative 增 `spawn_agent`/`wait_agent`/`list_agents`+`request_user_input`；`CollabRuntime` 落 SessionMeta；CLI 异步子轮+mailbox+流式前缀+pending 门闩；Goal 执行中互斥；子线程禁再委派/问用户 |
| 2026-08-12 | **Drive 七项优化**：①`global_crafts_get` 支持 `variants` 局部读取 + 进程内卡缓存（库不瘦身）；②正文 gen/revise 后程序化铁律预检（`prose_precheck_fix_count`，未过先进预检改稿省 body_audit）；③正文 gen 注入上章末状态+人物状态；④边界清单黄灯（outline_fidelity/chapter_continuity/world_consistency）强制改稿；⑤细纲审计黄灯改向钉入正文 gen；⑥改稿轮审计报告 `condense_audit_report_for_revise` 只传定点；⑦lock_terms 排除通用名词 + get 未命中换卡 + event timestamp 禁 00:00 |
| 2026-08-11 | **审计旗标跨域污染根治**：`ToolCallSummary` 增加 `tool` 字段保留真实工具名；`note_goal_audits_from_text` 按工具名分域、删除裸【审计】/【审计】+章/世界观+【审计】跨域猜域兜底（根因：worldbuild 内联审计红灯被误写为 outline 红灯 → 大纲写库门闩被假红灯反复拦截）；审计摘录/报告全文改按域各存一份（`GoalAuditMemos`），修补 nudge 与红灯去重收敛只读本域；写库门闩上下文加 `current_item_cap`、`goal_gate_judge` 模板区分本项/他项红灯（非本项红灯不拦截）；drive 审计报告提取按 `*_audit` 工具名过滤；`maybe_continue_goal` 加不可能态自愈（`outline_audit_done` 但库中无大纲章 → 清 outline 旗标重审；body 同理）；`/goal resume` 可自愈旧污染数据 |
| 2026-08-10 | **大纲提示词·网文读者服务**：对照台 `model_compare_agent_user` 新增「网文读者服务」条件块（仅创作域 outline/drive/narrative/shuangdian/character/worldbuild：失得配平、爽点≥5且类型多元、每章情绪弧≥2次升降、反派输得起）+10 项必填输出结构清单+禁降级措辞；`outline_system` 增网文读者服务硬约束、O3 卷纲爽点+失得配平必做、O4 章纲 `emotion_arc`/`ending_hook`/`shuangdian` 改必填、硬规则13改「爽点必含」；`goal_nudge_outline` 明确五要素+失得配平 |
| 2026-08-10 | **建设定数值模糊化+审计聚焦冲突**：worldbuild_system 新增【数值与留白】——默认模糊（无必要不引入计算数值），确需引入须可推演/全库自洽/术语统一；拟写入块补字段拼写核对与拆批防截断。审计 preamble（strict/minimal）与 worldbuild_audit 新增「待议不引申」——审计只查已写入内容的真实冲突错误，暂未明确/留白/TBD 只记待议不引申新内容新数值；goal_nudge_audit_fix 新增「暂未明确非修补对象」，禁止修补轮借机补造新设定/新公式 |
| 2026-08-10 | **项目参考文档 reference/（html 支持）**：`reference_read` list/read 扩展支持 `.html`/`.htm`（自动去标签/去 script/style/head 块、解常见实体后供摘要与全文读取）；修复「reference 里放 html 时 list 返回 0 篇、模型读不到」的问题 |
| 2026-08-10 | **项目参考文档 reference/**：`xujing init` 生成 `reference/`（README 说明，文档平铺目录下）；上下文注入目录清单（文件名+首行摘要，排除 README，Token 裁剪最末）；新增 `reference_read` tool（list 目录 / read 单篇全文，UTF-8→GBK，单篇 40k 字截断，仅纯文件名禁路径穿越）；接入 7 个创作型 Agent 与 Drive 各阶段（正文 gen/revise 允许核对参考文档，仍禁技法选型） |
| 2026-08-09 | **模型对照 Typecho 展示插件**：Web「导出 JSON」+ `typecho/XujingCompare` 短代码展示；system+user、index 序、真实 model、单列紧凑、字号/明暗；**读者投票** 0.0–10.0（主显示均分，Cookie+IP 限频，`data/votes/`；**HMAC 日滚 token** 防伪，不用 Typecho protect/goBack）；展开长文 **JS fixed 吸顶条**（对齐默认头）；后台导入/增量合并/清投票/删单候选（同步清票）；钩子 `'\Widget\Base\Contents'::contentEx`；需 Typecho 1.2+/1.3.x |
| 2026-08-09 | **正文上下文瘦身**：body/drive 正文生成的世界观设定从全量 200 条收敛为「本章章纲 `lore_refs` 引用条目；无引用为全库标题清单 + db_query 提示」；大纲正文阶段近端化（文档头+总纲+卷纲+当前章，`render_outline_full_block_near`）；Drive 正文 gen/revise 白名单放回仅 `db_query`（禁技法选型）；Drive 目标章号取 `current_chapter_no`，世界增量自此真正按章截断到开写前 |
| 2026-08-09 | **Drive 采纳空转全修**：①`body: \|` 多行 literal 解析，正文内 `title:`/`---` 不再截断 body（根因「正文过短」）；②Drive 采纳由编排层 `split_prose_draft` 从【正文】草稿确定性注入 `chapter_body`；③`chapter_body` 写库失败禁止 `DriveStage::Done`/「已采纳入库」，计入 Goal 交付失败（≤2 后暂停）；④event/character_state 的 `scene_id` 中文名/`scene_name` 按名解析为 UUID，找不到落空，禁中文名当 FK；⑤无人值守黄灯不强制改稿（仅红灯自动改稿）；⑥fallback 每章只排 `drive.chapter` 去强制 `body.audit` |
| 2026-08-09 | **Drive 五类问题修复**：①锁字契约（细纲 `lock_terms:` 块→运行时抽 `DriveRuntime.lock_terms`→正文/改稿 prompt 注入）；②`body_audit` 增 `beats_ref` 以细纲原文核锁字近义改写红灯；③已写章幂等（planner 跳过已提交章；手动 `/drive` 弹重写确认）；④细纲结构门闩（`validate_beats_draft`：缺【细纲】/编号 beats/`ending_hook` 判无效开改稿轮，审计非红但结构无效也强制改稿）；⑤`ReviseBeats` allowed_tools 收敛为仅 `db_query`（禁技法选型） |
| 2026-08-08 | **Drive 审计闭环死循环修复**：审计轮 `last_audit` 优先取审计 tool 完整输出（含标准总评行）作灯色依据、复述回退；审计 nudge 强制复述保留总评行；drive 门闩无人值守走 LLM 代确认；正文修补轮用尽后仅文风红灯+无人值守默认采纳；`drive_*_audit_ok` 解析失败保守 false 不再误放行 |
| 2026-08-08 | **审计自拟五维降权**：strict 档【自拟五维】改为附加观察（红项仅黄灯建议，不拉红总评）；红判只由清单 severity=red 决定；「疑点从红」改「证据从红」；body/worldbuild/outline/maintain/editor 五模板同步 |
| 2026-08-08 | **审计修补循环收敛**：修补 prompt 增跨 entity 一致性+收敛自检；修补摘录保【矛盾定点】/清单红项/总评（替换 1800 字截断）；`db_query` 多关键词分词 OR 匹配；红灯签名跨轮重叠判 stalled 转用户介入（`/goal resume` 清除） |
| 2026-08-08 | **审计修补防双源漂移+数值自洽**：修补写库 title/name 沿用原名、禁「（审计修补版）」后缀（upsert 按 entry_type+title/name 精确匹配，后缀新建双源条目）；数值/公式/区间改动须与全库引用处常量自洽；engine.rs 增防回归断言 |
| 2026-08-06 | **`/gc vo` 卷纲全局技法**：domain=volume_outline 六类卡；仿 shuangdian 管线（装箱/切窗/pool 增量归并/分批同族并卡 6-10 张）；profile 采情绪模块卡字段；同步卷纲相关提示词（outline_system/shuangdian_system/goal_nudge_outline/extractor_outline_volume_chapter） |
| 2026-08-05 | **Drive 默认写章**：`/write`/Goal 默认 `drive.chapter`；`DriveStage.allowed_tools` 运行时求交（正文无 tool）；细纲 gen 后默认审计、非红才正文；技法仅细纲阶段 |
| 2026-08-05 | **细纲逆向保真 + 正文硬锁分层**：reverse outline_beats 扩 hard_rules/causal_chain/terms/tone_channels；技法 `information_fidelity`；body/drive「设定硬锁/情节软参考」；body_audit 增 outline_fidelity；对照台 free/body 保真一句 |
| 2026-08-05 | **抗AI审计修复**：章首/章末腔归 ai_smell（免误阻断文风红采纳）；灯色解析去裸「红灯」、截断总评、取最后总评；比喻铁律对齐五段窗口；polish 读项目 deai |
| 2026-08-05 | **精简 agent.md**：否决项+不变量+权威源指针；§8 历史流水迁至 `docs/agent-changelog.md`；补 ≥800 热点指针 |
| 2026-08-04 | 大文件硬顶 1500 + TUI/Goal 再拆；Goal 审计全文落盘 |
| 2026-08-04 | 大文件按逻辑拆分（repo/tui/routes/craft/goal…）；workspace 测试全绿 |
| 2026-08-04 | Goal 审计死锁全面修复（minimal/铁律自检/定点修补/style-only 采纳等） |
| 2026-08-03 | 文风优先级与抗AI：生成侧去完整 deai；全局技法升为首要写作参考 |

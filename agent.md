# 虚静（xujing）— Agent 开发约束

> 每次改动前必读本文件；改动完成后检查是否需要同步更新。
> 本文件是**编码 Agent / 开发者**的约束文档，≠ 产品功能里的 `~/.xujing/AGENTS.md`。

| 字段 | 内容 |
|------|------|
| 产品名称 | 虚静 |
| 包名 / CLI | `xujing` |
| 依据 | [prd.md](prd.md) v0.4 |
| 当前阶段 | **Worldbuild + Outline + Body + Drive + Polish + Character + Shuangdian + Maintain + Editor + Tool Loop + Goal + 全局技法库（段效/章纲/世界观/人物案例/爽点，管理+Web分析）**（只读 tool 可循环；写库仍 Phase2；`/goal` 确定性总调度） |

---

## 1. 产品与命名

- 产品：CLI 优先的 AI 交互式小说引擎。
- SQL 数据库是世界状态**唯一真相来源（SSOT）**（项目 `world.db`）。
- **全局技法库**另存本机 `~/.xujing/global_crafts.db`（跨项目共用；不进 world.db）：`paragraph_effect` / `chapter_outline` / `worldview` / `character_case` / `shuangdian`。
- Web：浏览 + **空闲时**白名单表手动编辑；CLI 持锁时只读。**全局技法库**可浏览/编辑/删效果卡与 variant，并可在网页选 `extractor/` 书按 domain 提取（与 CLI 同语义；不依赖 ProjectLock）。
- 「叙事技法（Craft）」≠ Codex Skills；勿混名。

---

## 2. 硬约束（评审否决项）

1. **模块化**：按 crate 职责分界；禁止巨型单文件混杂 TUI / SQL / Prompt / HTTP。**单文件实现不得超过 1500 行**（不含大块 `#[cfg(test)]`）；超过 1500 = 本项否决。建议 ≤800 行；已 ≥800 的文件新增功能须**先拆再加**，禁止继续堆。
2. **扩展点**：LLM / Agent / Tool / 上下文组装 / 技法进化 / Slash / 评估 / OutputHandler / SessionStore / Compactor / Subagent / MCP / Collaboration / **Goal（跨域编排）** → 一律 **trait + Registry + 配置启用**。
3. **禁止**散落 `match "openai" => …` / 巨型 `if cmd == …`；业务只依赖 trait。
4. **禁止**在 Rust 源码硬拼大段 Prompt / SQL；模板落在 `templates/`，SQL 经仓库接口或安全绑定模板。
5. **流式展示**：用户可见定稿内容**仅叙事正文**（`Narrative`）；工具/嵌套审计**禁止**把可执行 SQL / 原始 payload 当地终叙事。例外：`/extract` 与 **Agent Tool Loop / 嵌套审计** 可流式尾窗预览各阶段输出（默认最新 10 行，非定稿）。**思维链**：`ReasoningDelta` 原文流式上屏——主聊阶段标题 + 尾窗最新 10 行；右侧固定小窗累积全文并可独立滚动（滚轮 / `PgUp`/`PgDn` / `Alt+↑↓`）；**不**写入 session transcript / DB / 正文章节。
6. **写回**：生成 → 第二阶段提取 `state_changes` → pending → 按审批策略确认 → 事务 commit；Esc/失败默认不 commit。读库可用 **Tool Loop**（模型按需 `tool_calls`）；写库**不**经模型 `db_write`，统一 Phase2 / 拟写入块。
7. **CLI 不直接写 SQL / 拼 Prompt**；Web **禁止**复制一套 Agent 逻辑；Web 写库须经 `xujing-db` 白名单 API（禁止 Web 层拼任意 SQL）。
8. 领域枚举（技法 type 等）以 **DB / 配置种子** 为权威；Rust 侧开放字符串或可扩展枚举。
9. **借鉴 Codex**：实现新交互/Agent/Tool 能力前，先查阅仓库内 [`docs/codex-main`](docs/codex-main) 对应实现；能抄则抄、能借鉴则借鉴（协议面可缩水到 Chat Completions；写库仍遵守虚静 pending 约束）。
10. **说明要通俗易懂**：写给开发者的文档（尤其本文件）、关键代码注释、对用户可见的说明，一律用通俗中文。少堆术语；必须用术语时先说人话再点技术名。讲清「为什么」和「用户/开发者会看到什么」，不要只串内部函数名。

---

## 3. 已拍板技术决策

| 项 | 决定 |
|----|------|
| 语言 | Rust（edition 2021） |
| 数据库 | **本期仅 SQLite** |
| 叙事 System Prompt | `templates/narrative_system.jinja`；注入 `tools_guidance`（按 `AgentConfig.tools`）；模板缺失回退 `format!` |
| Agent 配置 | `config/narrative_agent.json`（项目或仓库根）；全局 `llm.toml` 的 active profile 覆盖 model/provider |
| Web | `xujing-web`：axum JSON API + React SPA（`web/`）；默认 `127.0.0.1:7878` |
| CLI 锁 | `.xujing/cli.lock`；`run` 获取、退出释放；`xujing unlock` 强制清除 |
| Web 编辑门闩 | **仅** `ProjectLock` 未持有时可写；持锁时浏览只读、写 API **403「CLI 占用」** |
| 可写表白名单 | `scenes` `characters` `character_states` `events` `crafts_writing_styles` `crafts_shuangdian` `crafts_character` `crafts_foreshadowing` `crafts_outline_master` `crafts_outline_volume_chapter` `crafts_outline_beats` `crafts_custom` `outputs` `lore_entries` `outline_docs` `outline_master` `outline_volumes` `outline_chapters` `outline_beats` `outline_refs` `chapters` `items` `item_states` `faction_states` `relationships` `reverse_custom`（禁改 `schema_migrations` / `worldbuild_state`/`outline_state`/`writing_state` 手改 / 直接改 sessions 元数据文件；**`reverse_runs`/`reverse_payloads` 只读浏览，不入可写白名单**） |
| Web 编辑 | 单行更新 / INSERT / DELETE（二次确认）；审计写入 `web_edit_logs`；**不做通用 undo**。**正文章节例外**：`chapter_body_revisions` 保留每次写入全文；阅读器可预览并「恢复为当前」 |
| 全库浏览 | `/api/db/tables`、`/api/db/{table}` 分页 LIMIT 100；表名须安全标识且存在于 `sqlite_master`；行键优先 `id`，无则用 `project_id`（`outline_state` / `worldbuild_state`） |
| 大纲人眼标题 | 卷 `第{n}卷 {title}`、章 `第{n}章 {title}`；`title` 存短名；总纲展示跟 `outline_docs.title`；排序用 `volume_no`/`chapter_no` |
| 用量 | `[usage] enabled = true`；粗估 chars/4 → `usage_logs`；`/usage` |
| TUI | Idle：`Shift+Enter` 换行、`Enter` 发送；多行粘贴折叠为 `【已粘贴 N 行】`（Enter 展开发送；bracketed paste + PasteBurst 防换行误发）；闪烁光标；`/` 指令与参数 Tab 补全；输入框按显示宽度逐字折行（避免 `/goal ` 后中文被 WordWrapper 整词挤下行）；Streaming 可纠偏；**ToolCalling / Extracting** 仅排队禁纠偏 |
| Token 状态栏 | `ctx≈N/budget`（粗估 + `window_tokens * budget_ratio`） |
| Tool Loop | **流式 + 续轮**（Chat Completions 版 Codex 节奏）：每一轮带着工具列表 stream；流里出字就显示，出工具就执行再续轮。有正文就定稿，禁止扔掉重问。带着工具列表若回空包且已查过库：再不带工具流一次。次数用完仍要工具则强制收尾。写库仍走 Phase2 |
| Agent tools | narrative: `db_query`+`craft_lookup`+`generate_earth_names`+`get_goal`+`update_goal`；worldbuild: `db_query`+`worldbuild_progress`+`worldbuild_audit`+`generate_earth_names`+`global_crafts_list`+`global_crafts_get`；outline: `db_query`+`outline_progress`+`outline_audit`+`generate_earth_names`+`global_crafts_list`+`global_crafts_get`；body：`db_query`+`writing_progress`+`craft_lookup`+`global_crafts_list`+`global_crafts_get`+`body_audit`（**不含** `get_goal`/`update_goal`，Goal 派发隔离）；drive：同 body + `drive_beats_audit`；maintain: `db_query`+`maintain_audit`；character: `db_query`+`craft_lookup`+`generate_earth_names`+`global_crafts_list`+`global_crafts_get`；shuangdian: `db_query`+`craft_lookup`+`global_crafts_list`+`global_crafts_get`；editor: `db_query`+`editor_audit`+`request_user_input`；polish: `craft_lookup`+`global_crafts_list`+`global_crafts_get`+`polish_chapter`；`db_write` 注册但不暴露给模型 |
| Goal 编排 | `[goal] enabled/confirm/max_plan_items/max_verify_rounds/max_audit_fix_rounds/auto_accept_audit_exhaust`；**`/goal`=Assist 全部门闩用户确认**，**`/goal-auto`=Unattended LLM 代确认**（门闩调 goal 路由选选项并写理由进 transcript，非静默 Auto）；确认档写入本次 `ThreadGoal.confirm`；主模型 checklist（连续写章优先写N→审N交错）→ 动作发生后 **Goal LLM 对照项标题判断打勾**（黄灯可完成；禁止仅凭绿灯/已有正文秒勾；同一项 not_done+retry 最多 2 次；**审计项红灯/无总评裁判硬覆盖 done=false**（用尽且 `auto_accept_audit_exhaust`、或 **Unattended 且红灯仅文风类（ai_smell/style_taboo）** 时可采纳，`audit_red_is_style_only` 判定）；**`body.audit` 就绪/灯色按章：只认 `body_audited_chapters` + 按章 lights，禁止「指针章+全局 done」假完成**）→ 全勾验收；未写明正文章数时 `body_chapter_limit=-1`（跟计划）；**派发轮域 Agent 无 Goal 上下文**（指令仅本项 title/brief/章号、空 transcript；总目标与反馈在编排层）；**正文写项同轮不审计**（禁 `body_audit`/同轮回改，写出即拟写入）；**交付门闩**：拟写入未闭合/空响应/无拟写入/正文铁律自检未通过同项最多重试 2 次后暂停；**审计** `worldbuild/outline/body.audit`→ForceAudit（须文末固定`总评：红灯|黄灯|绿灯`；缺总评最多重审 2 次后暂停；仍禁止写库）；**总评红灯→自动修补写库→再 ForceAudit**（上限 `max_audit_fix_rounds`，默认 2；修补要求按 `ThreadGoal.audit_mode`：`minimal`=只修红灯致命项、黄灯可带待议推进，`strict`=红+黄同修；**修补轮注入当前章旧稿定点改句、禁整章换皮**；**Unattended 下修补轮写回直接放行入库**（先入库再审计，避免代确认见红灯反复跳过死循环），入库后清审计旗并自动复审计；黄/绿无红可勾选不修；用尽仍红默认暂停，`auto_accept_audit_exhaust=true` 或 Unattended+仅文风红时默认采纳）；`body.audit` 章号优先计划项/`第N章`标题；**修订项就绪须 nudge∧成功 commit**，裁判注入写库证据；`[llm.routing] goal` |
| LLM Provider | `stub` / `openai_compatible`；多命名 profile 存于全局 `~/.xujing/llm.toml` |
| LLM profiles | `[llm].default` + `[llm.profiles.<名>]`（provider/model/base_url/**api_key**/可选 temperature/**extra_body**（含 top_p/top_k））；可选 `[llm].http_proxy`（仅 LLM 出网，空=直连；Web 设置可写；改后需重启 `run`/`serve`）；`schema_version`；`[llm.routing]` 按用途选 profile（空=跟随 default；含 `model_compare_audit`） |
| Provider 选型 | 按用途 `resolve_profile`；`openai_compatible` 无 key 则报错（不静默 stub） |
| API Key 优先级 | ① 环境变量 → ② 当前 profile 明文 `api_key` → ③（可选）`credentials.enc`；**主路径为 ~/.xujing/llm.toml** |
| `/model` | 列出/切换 **default** profile；已在 routing 钉死的用途不受影响 |
| 预留 stub | `AiAutoExtractAssembler`、`NoopMcpBridge`、`NoopCollaborationHub`、`NoopEvaluator` |

### Slash

```
/help /status /mode
/sessions /resume [id前缀] /fork [turn] /rewind /compact

`/resume`：无参打开会话选择器（按 `updated_at` 最新在前，默认选中最新；↑↓ 选择，Enter 确认，Esc 取消）。有 id 前缀则直接匹配恢复。
选择器与 `/sessions` 展示「最新用户输入摘要 · turns · 本地 YYYY-MM-DD HH:MM:SS」，不展示 session id；Tab 补全 `insert` 仍用完整 id。
无实质用户输入的空会话：退出 TUI 时删除，且不出现在 list。
`/resume` 与 `xujing run --session`：**恢复对话 transcript + `agent_thread` + `SessionMeta.goal`（含计划勾选与编排运行时：审计旗、修补/交付计数、nudge/commit 证据等）**；**不覆盖 `world.db`**（世界库保持当前；库回退请用 `/rewind`）。`/fork` 仍按旁路会话快照恢复库。旧 meta 无 `goal.runtime` 时运行时为空（与历史行为一致）；旧 meta 无 `agent_thread` 时仍按 `worldbuild_state` 启发式。
`/rewind`：同会话改口。打开用户消息选择器（↑↓ / Enter / Esc）；截断到该条**发送前**（不含该条），原文填回输入框可改后重发；尽量恢复该点前最近 commit 快照。与 `/fork`（新建旁路会话）不同。
对话区助手正文（Narrative）支持 Markdown 渲染（标题/粗斜体/列表/代码块等）。
/agent [main|worldbuild|outline|body|drive|maintain|character|shuangdian|editor|polish|lore]  /skip  /worldbuild [status]  /outline [status|audit]  /write [章号|status|audit]  /drive [章号|status]  /maintain [status|audit]  /editor [audit]
/goal [<目标>|pause|resume|clear|status]  /goal-auto [<目标>|…]  /extract [run|reverse|resume|back|runs]  /gc|/global-crafts [run|resume|runs]  /craft  /usage
/scene [名]  /character [名]  /model [profile名]  /history [n]  /save
```

`/goal` / `/goal-auto`：跨域总调度入口（借鉴 Codex Goal）。**每次设目标新建 Goal**（清空旧计划/勾选/编排运行时，不清世界库）。流程：`planning`（主模型 JSON checklist）→ `executing`（按项切线程/nudge/审计；**不**调用 extract/reverse；**动作已发生后由 Goal LLM 对照项标题判断是否打勾**，总评黄灯可完成；禁止仅凭绿灯或「库里已有正文」秒勾）→ 全勾后 `verifying`（主模型验收）→ `complete` 或带缺口重计划（上限 `max_verify_rounds`）。**审计红灯闭环**：`worldbuild.audit` / `outline.audit` / `body.audit` ForceAudit 后若总评红灯，编排层自动派域 Agent 修补写库（拟写入+门闩），成功 commit 后清审计旗再 ForceAudit（上限 `max_audit_fix_rounds`，默认 2）；修补要求按 `ThreadGoal.audit_mode`：**`minimal`（推进正文/开写类目标）只修红灯致命项**，黄灯可带待议进入下一步；**`strict`（大纲/修订类目标）红灯与黄灯都须修**；**`/goal-auto` 下修补轮写回直接放行入库**（不弹代确认门闩），入库后自动清旗并复审计——红灯是待入库的修补对象而非拒绝入库理由；无红灯（黄/绿）才可勾选、黄灯本身不触发修补；用尽仍红默认暂停，`auto_accept_audit_exhaust=true` 时默认采纳打勾。**审计严格度由主模型按用户输入意图在计划 JSON 顶层 `audit_mode` 给出**：写大纲/梳理/重编/修订/细纲 → `"strict"`（前置与正文审计零通融严格验收）；推进正文/连续写N章/开写/扩章 → `"minimal"`（前置与 `body.audit` 只查致命项：缺最小要素/金手指自毁/硬规则自毁，够开写够推进即放行，允许数值不闭环与待议留白）；未显式给出时 Rust 侧按目标文本关键词兜底（判定顺序**先 strict 后 minimal**：命中大纲/梳理/规划/设定/整理/编排/审计词→strict；命中推进正文/写正文/连续写/开写/扩章/**重写/重新写/改写/修改第/修订第** 等正文修订词→minimal；默认 strict）。ForceAudit 本身仍禁止写库。`pause`/`resume`/`clear`/`status` 两入口共用。**`/goal resume`**：重置审计修补、交付失败、缺总评重审、未完成项裁判轮次（`verifying` 时另清验收轮次），**不清世界库、不抹审计红旗**（仍红则再派修补）。**Goal 落盘**：`ThreadGoal`（目标/计划/勾选/**审计模式**）与 `ThreadGoal.runtime`（审计旗、修补计数等）写入 SessionMeta；`persist_goal` / 写库 / 回合审计后落盘；`/resume` 与 `run` 启动时恢复到编排内存。**主聊天窗下方固定 Goal 进度坞**。

- **`/goal <目标>`**：`confirm=assist`，**全部门闩弹问答卡片**（三固定选项 +「其它」）：计划确认、写库、技法审计/入库、extract 同源覆盖、验收未过重计划。
- **`/goal-auto <目标>`**：`confirm=unattended`，同上门闩由 **LLM 代确认**（`goal_gate_judge.jinja` + goal 路由；选择与理由写入 transcript）；红灯/修订用尽仍暂停。模型侧禁止假「确认复述」。
- 确认档存于 `ThreadGoal.confirm`；配置 `[goal] confirm` 仅作旧会话缺字段兜底（默认 unattended）。另有 `max_plan_items=12`、`max_verify_rounds=5`、`max_audit_fix_rounds=2`、`auto_accept_audit_exhaust=false`（启动读 `xujing.toml` 时 toml_edit 只补缺这些键，不覆盖已有值）；未写明章数时上限为「跟计划」（`-1`，计划落地后回填最大 `chapter_no`）；识别「前N章/前三章」等；卷纲交付可用 `outline_volumes_target`（目标「N卷」或逆向蓝本 volumes 数）。`[llm.routing] goal` 选主模型/代确认 profile（空=跟随 default）。模板 `goal_plan.jinja` / `goal_verify.jinja` / `goal_gate_judge.jinja` / `goal_item_task.jinja` / `goal_nudge_audit_fix.jinja` / `goal_item_done.jinja`。Capability 须在目录内；解析失败可用启发式回退计划。执行轮：`SwitchAndNudge`/`SetChapterAndNudge` 注入「本项任务」（仅 `item.title`+`brief`+章号，**不含**总目标 objective）；红灯修补轮 `audit_fix=true` 改注 `goal_nudge_audit_fix`（含审计摘录，强制拟写入）；`ForceAudit` 写入 `scope_note`/`focus`（优先 brief，否则 title）。**派发轮** `start_goal_nudge_turn`：**空 chat history**（GoalNudge 仍写入 transcript 供 UI/resume）；域 Agent 只见本条指令 + 世界库组装。**修订/仿写项**：就绪须 `nudge_done ∧ commit_done`（讨论稿不进裁判）；成功写库记入 `committed_item_ids` + `commit_evidence` 注入 `goal_item_done`（禁止仅因 reviewing/旧黄灯假阴性）。`get_goal`/`update_goal(complete|blocked)` **仅 narrative/主线程**（终局以主模型验收 JSON / update_goal 为准，**禁止**因「当前章已有正文」秒完成）；域 Agent 不暴露这两工具。**≠** 自由聊天总调度；maintain delete/merge **不**经 Goal。

- 自然语言目标由主模型拆计划（如「连续写10章」「修改1-5章」「仿写 extractor/某书.txt」）；启发式章数仅作回退提示（当前章有正文则相对章数从下一章起算）。
- **修订/仿写/蓝本**：目标或计划项含「修订|修改|回改|重写|重编|重新编排|重新写|仿写|蓝本」或 `imitate_mode`/`skip_generative_outline` 时，**禁止**用「大纲交付线已满足 / 第N章已有正文」秒勾；须真正 nudge/改写世界表（正文修订项就绪须 `nudge∧commit`）。**重写/重编类目标**：计划**禁止**先排「审计现有/旧稿」；顺序为 `重写第N章 → 审计重写后第N章`。无 `extractor/` 路径的「仿写」仍保留 `imitate_mode`（不再静默清掉）。
- **仿写**：Goal **不**排 extract.run / reverse；技法与蓝本一律人手 `/extract run|reverse … --brief "…"`；`crafts_ready` 默认放开，不再卡技法门闩。
- **`/extract reverse [kind] [文件]`**：人手逆向；既有 kind **只写入** `reverse_runs`/`reverse_payloads`（蓝本只读）；**`custom` 写入 `reverse_custom`**；**不**写入 `outline_*`/`characters`/`lore_entries` 等世界表。

`/extract`：无参列出 `extractor/`；`/extract run [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief "…"]` **项目技法**切段提取（写 `world.db` crafts_* / reverse；**拒绝** pe/co/wv/cc/sd，请改 `/gc`）。`kind`：`writing_style` 默认 | `outline_master`/`master` | `outline_volume_chapter`/`vc` | `outline_beats`/`beats` | `character`/`char` | `shuangdian`/`sd` | `custom`/`adhoc`/自由/自定义。**`/extract reverse [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief "…"]`** 逆向（kind 同项目序，默认 `writing_style`；`custom` 须 `--brief`）：既有 kind 每段 snapshot→extract→merge→**UPSERT `reverse_payloads`**；**`custom`→`reverse_custom`**。**`custom` 两阶段**：先 LLM 按 brief+抽样定提取格式（schema），再按格式切段抽取+合并。`--custom=意图` 为 `--brief` 可选别名（仅 `--custom` 且未写 kind 时默认 `custom`；与 `--brief` 并存时以 `--brief` 为准）。落盘 `chunk_NNN_{delta,existing,merged}.json`。parse 失败跳过写库。**`outline_volume_chapter` 逆向 payload 只含卷纲**（`volumes`+`complete`+`boundary_notes`，忽略 chapters）。**`character` 逆向**：深卡字段进 payload JSON。**前N章 / 章范围**：从第一个「第N章/回」起算，标题前「开篇」不计入；按编号章**出现顺序**取前 N 个，或 `--chapters=2-5`/`2..5`/`2-`；非法范围报错。`--chunks=N|A-B` 只分析指定段（可与 `--chapters` 并存）；装箱在截章之后。读文件 UTF-8 失败则回退 GBK。各 run kind 独立审计、独立 crafts_* 表（custom→`crafts_custom`）、一源一行 UPSERT；同源覆盖先确认。`resume|back|runs` 按 `checkpoint.kind`/目录名续跑（**全局 pe_/co_/wv_ 自动分流 `/gc resume`**；**无参 resume 只选项目 run 中最新未完成**）；**custom** 不支持 resume。**注入深度**：专用槽与 `crafts_block` 对归属 Agent 注入完整 `profile_json`（空/`{}` 回退 `prompt_block`）；跨线程 optional_slots / 非归属 Agent 仅 `prompt_block`。归属：character→character；shuangdian→shuangdian；outline_master/vc→outline；**polish→writing_styles+outline_beats**；伏笔始终简述。**写作技法优先级**：**项目根 `style_reference.txt`（硬加载·最高）> 全局技法库五类（段效/章纲/世界观/人物案例/爽点：生成时优先调用、写作参考次之）> 库内 `crafts_writing_styles` 等项目技法（辅助）> 内置中国网文默认**（[`config/default_cn_web_novel_style.txt`](config/default_cn_web_novel_style.txt)）。文风维度仍为：**style_reference > 库内文风技法 > 默认中国网文**。**抗AI不再注入正文生成侧**（body/drive），改为 `body_audit` 审计检测 + B4/Goal 定点修正；polish 仍保留抗AI兜底。浅白/读者解释/硬规则为独立硬约束、不属文风。`init` 创建 `style_reference.txt` 占位；组装注入 `style_reference_block`（body/polish/drive/narrative/editor + body_audit + 文风 extract/reverse）。无库内文风时注入默认中国网文，自检不得写「未注入」。文风提取偏氛围/感觉，不设 prompt_block 字数区间与条数硬下限；密度数字仍归 deai。**body 生成**另注入文风/细纲/爽点的 `prompt_block` 简述 + `body_deai`；**body_audit** 另注入完整文风/细纲/爽点 Profile（对照时参考 txt 优先）。outline 注入 master+vc+character+`{{shuangdian}}`（简述）；**不**被动注入逆向蓝本或自定义笔记（用户要求参考时 `db_query scope=reverse|crafts_custom|reverse_custom`；`craft_lookup` 可 type=custom；全局技用法 `global_crafts_list`/`global_crafts_get`）。**技法自检**：消费技法的 Agent（body/polish/outline/character/shuangdian/main/editor）每轮有可见旁白时须以 `【技法】…【技法结束】` 开头做自检（模板 `craft_self_check.jinja`）；TUI 以 Magenta 分色；不写入 chapters.body。B4 定点回改另出【修改】块；近端在审计后回改轮注入 `body_revise_nudge`（非回改轮仍为铁律 nudge）。

`/gc` / `/global-crafts`：本机**全局技法**提取（写 `~/.xujing/global_crafts.db`，**≠** `/extract`）。`/gc run [pe|co|wv|cc|sd] [文件] [--chapter[=N|A-B]|--chunk[=N|A-B]] [--character=名字]`（默认 pe）。**切分**：`--chapter`/`--chapters` 按编号章（默认）；`--chunk`/`--chunks` 按 `[extractor].chunk_tokens` 装箱；**互斥**；有 `=` 再读范围（N / A-B / A-）；**单元内切窗阈值可配**：`[extractor].window_tokens`（token，粗估 chars/4；默认 80000≈32 万字符，超过才 `soft_windows` 再切窗；**0=不切窗，整个章/装箱段一次 LLM 直接喂**），CLI 与 Web 共用，断点续跑时随 run_meta 恢复。domain：`pe`/`paragraph_effect`/段效、`co`/`chapter_outline`/章纲、`wv`/`worldview`/世界观、`cc`/`character_case`/人物案例（**去专名类型化角色卡**；`--character=名字` 只聚焦单角色，其真名仅作 chunk 归并键**不入库**）、`sd`/`爽点`/`sdc`/`shuangdian_case`（**按类型归并的去专名爽点技法卡**；`sd`/`爽点` 仅在 `/gc` 语境映射全局爽点，项目级 `/extract run shuangdian` 不受影响）。`/gc runs` · `/gc resume [run]`（**pe/co/wv/cc/sd** 均可断点续跑；恢复 `extract_unit`/切片/聚焦角色/切窗阈值；**无参只选全局 run 中最新未完成**，不串项目 run）。写作消费仍用 **`global_crafts_list` / `global_crafts_get`**。

`/model`：无参列出全局 llm.toml profiles（`*` 标记当前 default）与非空 routing；有参只切换 **default**（含 provider/base_url/api_key）；routing 已写死的用途不受影响。

`/skip`：仅 worldbuild 线程；将 `worldbuild_state` 置为 `deferred` 并切回 main。
`/worldbuild`：查看清单完成度；无参 status 或任意参数可进入 worldbuild 线程。
`/outline`：查看大纲清单；`/outline audit` **仅用户主动**时直调 `outline_audit`；其它参数进入 outline 线程。纲领只定主旨与方向，不主动审计未发生的后续章洞。
`/write`：查看写作进度；`/write <章号>` 设当前章并切入 body；`/write audit` 直调 `body_audit`；其它参数进入 body 线程。正文主导，纲领作方向参考。
`/maintain`：显示确定性库体检；`/maintain audit` 直调 `maintain_audit`；其它参数进入 maintain 线程。
`/editor`：切入编辑审定线程；`/editor audit` 后台执行 `editor_audit`（标题栏可见进度、Esc 取消等待）。按用户要求自动 `db_query` 取库后审定；报告含跨章重复专项【重复定点】与【修复路由】；**卡片**问是否收集草案——Yes 依次派 Agent **收集草案（禁止拟写入）** → editor **汇总**（可调 `request_user_input` 一次最多 8 题卡片拍板）→【最终入库稿】+【入库建议】→ **卡片**确认写库 → **editor 一次拟写入**（硬格式 `entity:`/`action:`）→ **卡片** pending 确认 → `commit_editor_pending`；不通过保留草案可再出【入库建议】；任意 editor 轮出现【入库建议】通过都会进写库门闩；解析失败保留草案可说「重新统一写库」；No 等待合并审计要求后重审。CLI 内写库/技法/extract 覆盖等确认均用同一套可点击问答卡片（不再打字 Yes/No）。**手动触发**，不插入 O5/B3 自动关口；轻派修 ≠ `/goal` 跨域编排。
`/agent polish`：注入 `style_reference` + 文风/细纲技法 + `body_deai` + 当前章正文（**不**注入项目指令/设定包/类型卖点主旨）；主旨抗AI > 参考文风 > 技法；默认微调行文；用户说「大改结构/只留关键」等可打散重排（须列关键信息清单，禁新增设定）；**不**审计；工具 `craft_lookup`+`polish_chapter`（get 第N章 / set_current 改指针）；确认后 `commit_body_pending`（仅 `chapter_body`）。
`/agent character`：完整人物卡创建/修改与关系维护；worldbuild 仅开书简卡。`/character [名]`：只读列表/详情。
`/agent shuangdian`：书内卷/章爽点节点与节奏（S0–S4）；确认后 patch `outline_volumes.shuangdian_json` / `outline_chapters.shuangdian`，可 UPSERT `crafts_shuangdian`（`agent:project_plan`）。大纲线程只保留粗范门闩。
`/worldbuild audit`：直调 `worldbuild_audit`。
`init` 后若 `worldbuild_state=in_progress`，`run` 默认进入 worldbuild 线程；建设定完成后引导 `/agent outline`；方向级纲领冻结后引导 `/agent body` 或 `/write`（允许带着非致命洞开写）。

Tab 补全：指令名 + `/model` profiles、`/scene`、`/character`、`/mode`、`/agent`、`/write`、`/editor`、`/goal`、`/goal-auto`、`/history` 参数；预览栏在输入框上方，↑↓ 选择，Enter/Tab 确认；光标后暗色 ghost 显示选中后缀。候选来自 `CommandRegistry` 与 Completer（禁止 TUI 硬编码指令名列表）。
空输入栏（无补全弹层）↑↓ 浏览本会话历史提交（含斜杠）；连续相同不重复记；编辑召回文本后退出浏览。↑↓ 不再滚动聊天区（鼠标滚轮仍可滚）。

### CLI 子命令

```
xujing init | run | serve [--port 7878] | unlock
xujing secrets set [--provider openai_compatible]
xujing secrets clear
xujing llm-check
```

### LLM 接入（手工冒烟）

```toml
# ~/.xujing/llm.toml
[llm]
schema_version = 3
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-..."
# temperature = 0.7
# extra_body = { top_p = 0.9, top_k = 40, reasoning_effort = "medium" }  # 采样 + 思考强度等
# http_proxy 写在 [llm] 段（非 profile 内）：http_proxy = "http://127.0.0.1:7890"  # 可选；空=直连

[llm.routing]
# "" = 跟随 default；可按 Agent / Audit / Extract 分段钉死 profile
body = ""
body_audit = ""
extract_chunk = ""
```

启动时若缺 `schema_version` / routing 键 / 默认 profiles，会用 **toml_edit** 只补缺（借鉴 Codex `DocumentMut`，**保留注释与既有键顺序**），不覆盖已有值。完整注释模板见 `config/llm.toml.example`。显式 `save_llm_config` 整文件 serde 仍会丢掉注释。

```bash
xujing llm-check --project ./my-novel
xujing run --project ./my-novel
# 会话内：/model    列出；/model openai  切换 default（钉死 routing 不变）
```

`secrets set` / `credentials.enc` 仍可用但**暂不推荐**；优先把 key 写在对应 profile 的 `api_key`。

### Web（React SPA）

前端源码：`web/`（Vite + React + TS）。发布前构建：

```
cd web && npm install && npm run build
```

产物写入 `crates/xujing-web/static/`，由 `xujing serve` 托管。开发时可 `npm run dev`（代理到 `7878`）。

单页三栏：左（输出/会话/阅读/对照/**段落效果·章纲技法·世界观·人物案例·爽点技法** + 设置）· 中（正文/transcript/章节阅读/设置/行详情/模型对照台/**全局效果卡**）· 右（表 → 行；对照模式下隐藏）。

**全局技法库**（可写）：左栏五入口按 domain 分流 → 中栏浏览/编辑 `gc_effects`/`gc_variants`；段效/章纲支持**智能合并**；世界观一书一卡、**一条骨架摘要**、不智能合并（可看 `profile_json` tags/设定）；人物案例为**类型化角色卡**（去专名、variants 按发展历程阶段）；爽点技法为**按类型归并的去专名爽点卡**（variants 为同型不同实现，可看 `profile_json` 十二维参数摘录）。网页「从参考小说提取」走 **`POST /api/global-crafts/extract`**（与 CLI **`/gc run`** 同语义；**≠** `/extract`）→ `~/.xujing/global_crafts.db`。导出 `GET /api/global-crafts/export?domain=`。

**全局技法 tool**（与项目 `craft_lookup`/`crafts_*` 分离）：

- 命名：`global_crafts_<verb>`，对应本机库 `~/.xujing/global_crafts.db`。现：`global_crafts_list`（轻量目录）、`global_crafts_get`（完整卡+variants）。
- **domain**：卡上的品类字段；tool 必识别已注册域。已注册：`paragraph_effect`（段效）、`chapter_outline`（章纲技法）、`worldview`（一书一卡世界观）、`character_case`（人物案例）、`shuangdian`（爽点技法）；常量 `KNOWN_GLOBAL_CRAFT_DOMAINS`。扩展新品类：**不改 tool 名**，同步更新白名单 + 提取流水线 + 本表；禁止 Agent 臆造 domain。
- **优先级**：`style_reference.txt` 硬参考为生成时**最高优先**；其次五类全局技法为**首要写作参考**（生成侧先 list→get 选型再写，body/drive/polish/outline/character/shuangdian/worldbuild 各按模板引导消费），其余写作技法（项目 crafts_*、库内文风技法、内置默认）一律**辅助**，与参考或五类冲突时以参考为准；浅白/读者解释/硬规则为硬约束、不受此优先级覆盖。
- **一章多场景**：细纲是场景/节拍组合。**强制**：本章首次 `global_crafts_list`（段效用 `paragraph_effect`；章类型用 `chapter_outline`；爽点用 `shuangdian`）**禁止 `q`**、`limit=100` 拉满名称目录；再为各场景从目录挑 2～5 条 → `get` → 选定 1 个 `structure`。全目录 list 一章一次即可。禁止用带 `q` 的 list 代替翻目录；禁止未 list 猜名 get；库空可跳过。`q` 仅目录已见且用户明确要求收窄时可用。
- 挂载：body / drive / polish / outline（`paragraph_effect`+`chapter_outline`+`character_case`+`shuangdian`，各按模板引导）；worldbuild（`worldview`）；character（`character_case`，可参考 `worldview`）；shuangdian（`shuangdian`，与项目级 `craft_lookup type=shuangdian` 并存：项目档案查 `craft_lookup`，跨书通用技法卡查 `global_crafts_*`）。

**章节阅读**：可**整章手改**（未锁时「编辑」→ textarea → 保存，走 `PUT /api/db/chapters/{id}`）；只读态**选中 ≥8 字**弹出改写浮层，提交修改意见后由后端启发式路由 `body`/`polish`，用全新模板 `selection_revise.jinja` 单次流式生成【改后片段】，确认后客户端拼接再白名单写库。不跑 Tool Loop / pending。

**模型对照台**（独立横评，非 Agent）：支持全部域 Agent 提示词对照（body/polish/outline/worldbuild/character/shuangdian/maintain/editor/narrative）+ **free**；复用各 Agent `*_system.jinja` + 库上下文，**全部生成完后一次汇总横评并标最佳**。不写 chapters、不跑 Tool Loop；可选保存到 `outputs`。跑完（Done/Failed）自动把完整结果落盘为项目快照 `.xujing/compare_runs/{run_id}.json`（**不写 world.db**）；左栏「对照」列历史，点开按多窗+横评只读回看。编排在 `xujing-llm::compare` + `xujing-agent::agent_compare`，Web 仅薄 API。模板 `model_compare_body_user.jinja` / `model_compare_agent_user.jinja` / `model_compare_audit_score.jinja`；`[llm.routing] model_compare_audit` 可选默认审计。

### Web API（摘要）

```
GET  /api/meta
GET  /api/lock  ·  WS /ws/lock
GET  /api/outputs  ·  GET /api/outputs/{id}
GET  /api/sessions  ·  GET /api/sessions/{id}
GET  /api/chapters  ·  GET /api/chapters/{id}  ·  GET /api/chapters/export.txt
GET  /api/chapters/{id}/revisions  ·  GET /api/chapters/{id}/revisions/{rev_id}
POST /api/chapters/{id}/revisions/{rev_id}/restore  # 恢复历史为当前正文；CLI 占用 403
POST /api/chapters/{id}/revise-selection  # 选区改写 SSE：meta/delta/done/error；路由 body|polish；写回仍走白名单 PUT
GET  /api/db/tables
GET  /api/db/{table}  ·  GET|PUT|DELETE /api/db/{table}/{id}  ·  POST /api/db/{table}
GET  /api/crafts/export          # 技法包 JSON（xujing.crafts.v1）
POST /api/crafts/import          # 按 source_path UPSERT；CLI 占用时 403
GET  /api/global-crafts/effects  # 列表（q/domain/offset/limit）
POST /api/global-crafts/effects  # 新建效果卡
GET  /api/global-crafts/effects/{id}  # 详情（含 variants）
PUT  /api/global-crafts/effects/{id}  # 更新效果卡
DELETE /api/global-crafts/effects/{id}  # 删除效果卡（级联 variants）
POST /api/global-crafts/effects/{id}/variants  # 新增 variant
PUT  /api/global-crafts/variants/{id}  # 更新 variant
DELETE /api/global-crafts/variants/{id}  # 删除 variant
POST /api/global-crafts/effects/merge-propose  # 智能合并草案 {profile, domain?}
POST /api/global-crafts/effects/merge-apply    # 确认合并 {clusters:[keep_id,merge_ids,...]}
GET  /api/global-crafts/export   # 全局技法包 JSON（xujing.global_crafts.v1）
GET  /api/global-crafts/extractor-novels  # 项目 extractor/ 书目
POST /api/global-crafts/extract  # 启动全局提取 {file,chapters?,chunks?,kind?,character?}  kind=paragraph_effect|chapter_outline|worldview|character_case|shuangdian
GET  /api/global-crafts/extract/{id}  # job 状态/进度/摘要
POST /api/global-crafts/extract/{id}/confirm  # 确认写入全局库
POST /api/global-crafts/extract/{id}/discard  # 丢弃 pending
GET|PUT /api/settings/project
GET|PUT /api/settings/doc/{PROJECT|WORLD|NARRATIVE|AGENTS}
GET  /api/settings/llm          # api_key 仅掩码；含 http_proxy 与 profile temperature/top_p/top_k
PUT  /api/settings/llm          # 可写 http_proxy 和/或 profile 采样（temperature/top_p/top_k；空=清除）；密钥仍不写
GET|PUT /api/settings/agent/{narrative|worldbuild|outline|body|maintain|character|shuangdian|editor|checklist|lore|craft}
GET  /api/compare/profiles          # llm.toml profiles 列表（无密钥）
GET  /api/compare/runs              # 已落盘对照快照列表（.xujing/compare_runs）
POST /api/compare/runs              # {prompt, system?, generators[], auditor, mode?, chapter_no?} → {run_id}
GET  /api/compare/runs/{id}         # 对照运行快照（先内存，未命中读磁盘）
GET  /api/compare/runs/{id}/events   # SSE：snapshot / compare 事件
POST /api/compare/runs/{id}/save    # 候选拼成 narrative 写入 outputs（CLI 占用时 403）
GET  /  → SPA（其余非 /api 回退 index.html）
```

章节阅读：左栏「阅读」按 `chapter_no` 列出「第N章 {短名}」；中间阅读正文（手改 + 选区 AI 改写）；「导出 txt」按顺序拼接整本。`title` 存短名，展示层拼「第N章」。**修改记录**：表 `chapter_body_revisions`（迁移 v15）；CLI `upsert_chapter` 与网页对 `chapters` 的 PUT/INSERT 在正文有变时各落一版（同文跳过）；`source`=`agent`|`web`|`restore`；阅读器下拉预览任意版（历史只读），「恢复为当前正文」写回 `chapters.body` 并再追加一条 restore 修订。Agent/导出仍只认 `chapters.body` SSOT。
### Schema 迁移

| 版本 | 内容 |
|------|------|
| v1 | 核心世界表 |
| v2 | crafts / outputs / usage_logs / sessions 等（v9 起 crafts 分表） |
| v3 | `web_edit_logs(id, table_name, row_id, action, before_json, after_json, created_at)` |
| v4 | `lore_entries`、`worldbuild_state`；`scenes`/`characters`.`is_placeholder` |
| v5 | `outline_docs` / `outline_master` / `outline_volumes` / `outline_chapters` / `outline_beats` / `outline_refs` / `outline_state` |
| v6 | `outline_chapters.title` |
| v7 | `writing_state` / `chapters` / `items` / `item_states` / `faction_states` / `relationships` |
| v8 | 状态/关系/事件追加历史：`seq_no`/`label`/`source_chapter_*`/`appeared_at`；事件 `title`/`event_no`；角色 `sort_order` |
| v9 | 技法分表：`crafts_writing_styles` / `crafts_shuangdian` / `crafts_character` / `crafts_foreshadowing`；废弃 `crafts`/`craft_versions`；文风一源一行 |
| v10 | 大纲三技法：`crafts_outline_master` / `crafts_outline_volume_chapter` / `crafts_outline_beats` |
| v11 | `characters` 完整人物卡加列（role_type、三标签、反差、三维、外貌形象、驱动力等） |
| v12 | 总纲：`conflict_primary`/`conflict_secondary_json`/`development_arc`/`structure_json`（取代固定三幕写入）；卷纲：`theme`/`role_in_book`/`cast_json`/`development_arc`/`structure_json`/`meta_json`；旧 act1–3 一次性迁入 structure |
| v13 | 逆向蓝本：`reverse_runs` + `reverse_payloads`（按 kind 存整包 JSON）；`/extract reverse` **只写**此二表，不写世界 SSOT；Agent **不**被动注入，用户要求参考蓝本时 `db_query scope=reverse` |
| v14 | 正文快照恢复：`.xujing/snapshots/` 全库恢复（保留技法表） |
| v15 | 正文章节修改记录：`chapter_body_revisions`（append-only 全量快照；CLI/Web 写入各落一版） |
| v16 | `outline_chapters.plot_enrichment`（剧情-丰富排布 JSON 字符串；空=用全局兜底规则） |

### 路径

```
项目/.xujing/world.db
项目/.xujing/cli.lock
项目/.xujing/sessions/*.jsonl
项目/.xujing/snapshots/*.db
项目/.xujing/compare_runs/*.json      # Web 模型对照结果快照（不写库）
项目/.xujing/extractor_runs/           # /extract 中间产物
# world.db 内 reverse_runs / reverse_payloads = 逆向蓝本（只读参考）
项目/.xujing/worldbuild_checklist.json   # 可选覆盖
项目/.xujing/lore_entry_types.json       # 可选覆盖
项目/extractor/                          # 参考小说（技法研究）
~/.xujing/credentials.enc
~/.xujing/AGENTS.md
~/.xujing/llm.toml
~/.xujing/global_crafts.db         # 全局技法库（段效/章纲/世界观/人物案例/爽点，跨项目）
config/narrative_agent.json
config/paragraph_effect_factors.json  # 段效因素种子（环/动/话…）
config/worldbuild_agent.json
config/worldbuild_checklist.json
config/outline_agent.json
config/outline_checklist.json
config/outline_audit_checklist.json
config/body_agent.json
config/body_checklist.json
config/body_audit_checklist.json
config/body_deai_rules.json
config/polish_agent.json
config/maintain_agent.json
config/character_agent.json
config/shuangdian_agent.json
config/editor_agent.json
config/maintain_audit_checklist.json
config/worldbuild_audit_checklist.json
config/editor_audit_checklist.json
config/lore_entry_types.json
config/craft_types.json
config/llm.toml.example
config/xujing.toml.example
templates/narrative_system.jinja
templates/worldbuild_system.jinja
templates/audit_strict_preamble.jinja
templates/worldbuild_audit.jinja
templates/outline_system.jinja
templates/outline_extract.jinja
templates/outline_audit.jinja
templates/body_system.jinja
templates/body_extract.jinja
templates/body_audit.jinja
templates/body_deai.jinja
templates/plain_reader_level.jinja
templates/reader_explain.jinja
templates/plot_enrichment.jinja
templates/polish_system.jinja
templates/selection_revise.jinja
templates/maintain_system.jinja
templates/maintain_audit.jinja
templates/character_system.jinja
templates/character_extract.jinja
templates/shuangdian_system.jinja
templates/shuangdian_extract.jinja
templates/editor_system.jinja
templates/editor_audit.jinja
templates/model_compare_generate.jinja
templates/model_compare_body_user.jinja
templates/model_compare_agent_user.jinja
templates/model_compare_audit_score.jinja
templates/goal_plan.jinja
templates/goal_verify.jinja
templates/goal_gate_judge.jinja
templates/goal_item_task.jinja
templates/goal_nudge_worldbuild.jinja
templates/goal_nudge_outline.jinja
templates/goal_nudge_outline_freeze.jinja
templates/goal_nudge_body.jinja
templates/extractor_paragraph_effect_chunk.jinja
templates/extractor_paragraph_effect_merge.jinja
templates/extractor_chapter_outline_chunk.jinja
templates/extractor_chapter_outline_merge.jinja
templates/extractor_worldview_chunk.jinja
templates/extractor_worldview_merge.jinja
templates/extractor_worldview_merge_delta.jinja
templates/extractor_character_case_chunk.jinja
templates/extractor_character_case_merge.jinja
templates/extractor_character_case_merge_delta.jinja
templates/extractor_shuangdian_case_chunk.jinja
templates/extractor_shuangdian_case_merge.jinja
templates/extractor_shuangdian_case_merge_delta.jinja
templates/extractor_writing_style_chunk.jinja
templates/extractor_writing_style_merge.jinja
templates/extractor_writing_style_chapter_outline.jinja
templates/extractor_writing_style_chapter_generate.jinja
templates/extractor_writing_style_audit_score.jinja
templates/extractor_writing_style_revise.jinja
templates/extractor_outline_master_{chunk,merge,sample_generate,audit_score,revise}.jinja
templates/extractor_outline_volume_chapter_*.jinja
templates/extractor_outline_beats_*.jinja
templates/extractor_character_{chunk,merge,sample_generate,audit_score,revise}.jinja
templates/extractor_shuangdian_{chunk,merge,sample_generate,audit_score,revise}.jinja
```

建设定清单默认必做 8 维：`premise` / `power_system` / `world_rules` / `society` / `geography_factions`（geo+faction≥2）/ `conflict_seed` / `core_chars`（≥2 非占位，开书简卡 L1）/ `opening_scene`；可选 `background` / `timeline`。  
**建设定协作**：对话维护**待议清单**（用户「待定/暂定/以后再说」不得默认为已敲定；P4 冻结须附 open 清单）；每维**先铰链后方案**（用户已给具体设计/分镜时禁止先抛 A/B/C）；地理取名前确认命名公约与物质/科技美学；「可以/继续」消歧（待定项单列；继续时按进度推下一维或问冻结/outline）。  
lore `entry_type`：`premise` `power_system` `world_rule` `society` `geography` `faction` `conflict_seed` `background` `timeline`。

**人物深度阶梯**：worldbuild=`core_chars` 简卡（三标签+外貌+创伤/底线/驱动力）；完整卡与关系维护走 `/agent character`；大纲 O2 只定弧光配额；**O3 卷纲起**写 `relationship`（含关系变化）并可补全 `character`；O4/O7 在场与简卡。

**写回契约**：outline **不含** `lore_entry`（设定补丁走 worldbuild）；非白名单 entity 解析进 `StateChanges.warnings`（确认 UI / commit 摘要可见）。人物字段别名：`type`→`role_type`、`core_drive`→`primary_drive`、`trauma*`→`core_trauma`、`ability`→`tag_ability`、`arc*`→`growth_arc`、`memory_anchor`→`voice_catchphrase`。system 注入 `{{schema_card}}`；`db_query` 支持 `schema`/`schema_all`/`reverse`。commit 后先 `wal_checkpoint` 再打快照。

**逆向蓝本**：`/extract reverse` 写入 `reverse_payloads`（按 kind 整包 JSON）；Agent **不**被动注入；用户（或 Goal）要求参考蓝本时再 `db_query scope=reverse`，仿写时以蓝本为参考生成**新**世界内容，`outline_required_complete` 只看世界表。提示词（`extractor_reverse_*`）强调**结构化 JSON**（单对象、字段齐全、数组按编号升序/去重合并）且**只写蓝本表、不写世界 SSOT**。

正文写作配置（项目 `xujing.toml`）：

```toml
[writing]
prev_chapters = 10              # 前文注入章数，1..=50
inject_full_world_delta = true  # 注入人物/势力/物品/关系；写第N章时按 source_chapter_no < N 截断

[extractor]
dir = "extractor"               # 参考小说目录
chunk_tokens = 100000           # 切段 tokens（粗估 chars/4），10000..=500000
overlap_tokens = 2000
prefer_chapter_boundary = true
window_tokens = 80000           # /gc cc|wv 单元内切窗阈值（token，粗估 chars/4）；0=不切窗直接喂；最小 1000
```

正文写第 N 章 / 重写第 N 章时：世界增量、角色状态、关系、事件，以及 body 线程 `db_query` 的 world_delta/characters/relationships/events/chapters，一律按写作指针截断到「第 N 章开写前」，避免已写到更后章时回头写前章把后续更新泄漏给 LLM。

技法研究：`init` 创建 `extractor/` + 项目根 `style_reference.txt`（**不预置示例技法**）；**项目技法** `/extract run [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B]` → 对应 extractor：**章拆+token 装箱** → Profile（去专名）→ 独立抽样审计 → 确认 → **一源一行** UPSERT。**全局技法** `/gc run pe|co|wv|cc|sd`（写 `global_crafts.db`；按章或 token 装箱，单元内一次 LLM）。`--chunks`/`--chapters`：单数=前 N，或 `A-B`/`A..B`/`A-` 范围；参考小说读文件 UTF-8→GBK 回退。文风→`crafts_writing_styles`（提取/汇总/审计/修订硬加载 `style_reference.txt`；偏**氛围/感觉**；须含**读者代入感**、**浅白**与**读者解释**；`prompt_block` 够用可执行即可、不设字数区间；条数不设硬下限；密度配额归 deai）；总纲/卷章/细纲→三大纲表；人物→`crafts_character`；爽点→`crafts_shuangdian`。同源覆盖确认。`/extract resume|back|runs` 断点续跑（项目 kind；全局 run 分流 `/gc`；`custom` 不支持）。**全阶段 LLM 走 stream**（避免整请求 120s 超时；HTTP 仅 `connect_timeout=30s`）；TUI 按阶段分色，每阶段滚动预览最新 10 行；思维链阶段显示【思维链输出中】动效；审计确认摘要人读分节（禁墙式 JSON）。大纲提取审计分「档案完备（只评 Profile）/ 结构落实（只评抽样卡）/ 去专名」；pass 前程序化专名污染拦截；总纲抽样为约 20 章连续窗；卷章抽样为约 10 章连续窗；细纲抽样为连续约 3 章。人物/爽点提取为**纯技法**（禁本书指纹/题材标签冒充）；人物必填含 `support_archetypes` 与 `trait_stability`；爽点必填含 `dimensions`/`density_rules`/`platform_targets` 等；**最终审计去专名只严排 Profile**，确认摘要不展示抽样原作信息。Web 技法包含七表（`xujing.crafts.v1`）。模板：`extractor_writing_style_*`、`extractor_outline_{master,volume_chapter,beats}_*`、`extractor_character_*`、`extractor_shuangdian_*`。`{{shuangdian}}` 一等槽注入 outline/body/narrative/character/shuangdian/outline_audit；大纲线程只保留粗范爽点门闩，细则由 `/agent shuangdian` 控制。

正文流程 B0–B5：**正文主导**（章纲/细纲/总纲只作方向参考，不强制兑现）→ 写作卡（含短名 title）→ 正文（B2：`title` + `---` + 正文；须遵守 `body_deai`）→ **调用 `body_audit`**（含跨章重复性：对照上章全文 + 再前若干章压缩去重，输出【重复定点】）→ 人工审查 → 拟写入 → `commit_body_pending`。入库成功旁白提示：若与纲领偏差可 `/agent outline` 回改（默认不改）。B3 审计正文来自本轮对话；空 title 拒绝。**Goal 写项**（`【编排派发 · 正文】`）：跳过 B3/B4，B2 后同轮拟写入；审计由计划项 `body.audit`→ForceAudit 单独执行。

**Drive（正文驱动闭环）**：`/agent drive` 或 `/drive <章号> [要求]`。流程：生成本章细纲 → 门闩（修改/审计/生成正文）→ 正文 → 门闩（修改/审计/采纳）。草稿仅 SessionMeta.drive；**采纳后**一次入库正文+本章细纲 beats+世界增量（缺章纲则自动 stub）。审计同轮改稿。允许无章纲开写。Goal 可选 `drive.chapter`（默认仍 `body.set_chapter`）。

**大纲（方向级）**：总纲/卷纲/章纲只把握主旨与方向；细纲 O7 可选默认不推。**O5 审计仅用户主动**（`/outline audit`）；不因未发生的后续章洞给红灯或拦冻结。入库字段非空约 ≥15 字。与已入库正文冲突时回改纲领。建设定 open 待议与未定平台/字数标 **TBD**（禁止假填）；阶段完成或用户说「继续」时**单题问下一步**（审计/冻结/开写/补待议），禁止只改 progress 不说人话。

**Polish（润色）P0–P2**：独立线程 `/agent polish`；注入 `style_reference` + 文风+细纲完整 Profile + `body_deai` + 当前章已入库正文；**不**注入 `project_instructions`/设定包；**主旨：抗AI > style_reference > 文风技法 > 细纲及其它**（冲突以 `body_deai` 为准；参考与技法冲突听参考）；`polish_chapter` 可 get 第 N 章全文或 set_current 改写作指针；**P1a 默认微调**；**P1b 结构大改**（对话触发：大改结构/只留关键等）可打散重排，须列关键信息清单并保留专名含义，禁新增设定/情节；**不**走 `body_audit`；改完问是否入库 → 拟写入仅 `chapter_body` → `commit_body_pending`（入库旁白同 body，可提示回改纲领）。

**降 AI**：共享 [`config/body_deai_rules.json`](config/body_deai_rules.json) + [`templates/body_deai.jinja`](templates/body_deai.jinja)（分节：铁律/套话/密度/比喻/对白/信息边界/身体描写/**读者程度**/**读者解释**）。**正文生成侧（body/drive）不再注入完整 body_deai 硬约束**：改为生成后由 `body_audit` 检测（注入 `body_audit` / `polish_system`；body 生成侧为简易十条自检 + **正文前置确定性自检**（输出【正文】前自检：先否后肯=0 / 比喻≤1 / 短独段<3）+ 近端「按 style_reference 写、抗AI由审计把关」提示；**Goal 写项交付门闩**对 `chapter_body` 跑 `scan_iron_violations`，违规打回重试）；**B4 回改轮**注入 [`templates/body_revise_nudge.jinja`](templates/body_revise_nudge.jinja)（先【修改】再【正文】），Goal 修补轮按审计定点回改；文风 Profile 的 `anti_ai_markers` 与 deai 并存不合并（生成侧仅 prompt_block）；**markers 写定性做法，禁止条目内数处数/频次配额**（密度数字由 deai 管）；禁「令人牙酸」评价腔；禁角色无戏内依据的精确「数数」炫技；同类套话一章最多 1 处；`/extract` 禁词种子同源（≥五字）。`body_audit` 另注入【程序化铁律扫描】（先否后肯 / 短独段 / 比喻密度，确定性；minimal 档扫描未通过属可改项、不强行拉红总评，strict 档必须红）；技法「抗AI」有违规时禁止写「已落实」，依据点名类型勿数处数。**读者程度**：共享 [`templates/plain_reader_level.jinja`](templates/plain_reader_level.jinja)（中国小学生也能看得懂；设定可深，表露须浅）；生成/审计/文风 `prompt_block` 同源；body/polish 技法自检含「浅白」。**读者解释**：共享 [`templates/reader_explain.jinja`](templates/reader_explain.jinja)（戏内讲清规则/因果/利害；禁说明书旁白 ≠ 少解释）；生成/审计/文风同源；body/polish/drive 技法自检含「解释」。

**拟写入解析**：字段名须字母或 `_` 开头（拒绝纯数字键）；避免正文倒计时行如 `04:50。` 被误解析为字段而截空 `body`。公共 `split_key_value` 在 `write_block_common`。

**Maintain 流程 M0–M3**：确定性体检 → `maintain_audit` → 拟写入（`update`/`delete`/`merge`）→ 确认 → `commit_maintain_pending`（含 delete/merge 时先打 `.xujing/snapshots/`）。实体白名单：`lore_entry` `character` `scene` `event` `item` `item_state` `faction_state` `relationship` `outline_ref`；不经 maintain 大改大纲卷章/正文章节。

**人物 Agent（C0–C4）**：盘点 → 定类型 → 完整人物卡 → 关系审计 → 自查拟写入；`commit_character_pending`（仅 character + relationship）。

**爽点 Agent（S0–S4）**：盘点平台与已有节点 → 定主辅类型 → 卷节点表 → 章爽点对齐 → 自查拟写入；`commit_shuangdian_pending`（outline_volume/chapter 爽点字段 + 可选 craft_shuangdian）。

**Editor Agent（编辑审定）**：手动 `/agent editor` 或 `/editor`/`/editor audit`；按用户要求 `db_query` 取库 → `editor_audit` →【修复路由】→ **卡片**收集草案 → editor **汇总**（`request_user_input` 卡片拍板，≤8 题）→【最终入库稿】+【入库建议】→ **卡片**确认 → **editor 统一拟写入**（`entity:`/`action:` 硬格式；缺 entity 时确定性启发式补全）→ **卡片** pending → `commit_editor_pending`；入库建议不通过或解析失败保留草案/路由可再复审或「重新统一写库」；任意 editor 轮出现【入库建议】通过都会进写库门闩 / No 合并 brief 重审。审定/汇总/复审轮禁止拟写入；轻派修 ≠ 总调度。阶段 audit（outline/body/worldbuild/maintain）仍负责本阶段交付物。CLI 统一问答 UI：`AwaitingUserInput` 覆盖 editor 门闩与写库/技法/extract/style 确认。

**提取契约（全项目）**：仅完整 `【本轮拟写入】…【拟写入结束】` 可产生 pending；无块不调 Phase2 LLM。一轮内多个完整块按出现顺序全部解析。body/polish/outline/worldbuild/maintain/character/shuangdian/main/editor 均确定性解析（polish 过滤仅 `chapter_body`；editor 用 `parse_editor_write_block` 分域，可启发式补 `entity:`），无 LLM 回退。状态写回 append-only + 与当前快照指纹去重。

**审计 Tool（方案 A）**：`body_audit` / `outline_audit` / `worldbuild_audit` / `maintain_audit` / `editor_audit` — 嵌套 LLM + 各自 checklist，返回 `【审计】…【审计结束】`。公共姿态支持两档（工具 args `mode`：`strict` 缺省 | `minimal`）：严格档 [`templates/audit_strict_preamble.jinja`](templates/audit_strict_preamble.jinja)：**零通融**（疑点从红、禁洗绿）+ 每次审计强制**【自拟五维】**（正交崭新维，任一同红则总评不得为绿）；宽松档 [`templates/audit_minimal_preamble.jinja`](templates/audit_minimal_preamble.jinja)（Goal 推进正文类目标自动带 `mode=minimal`）：**红灯只限三类致命硬伤**（缺开写/推进最小要素、金手指或主线机制被方向性废掉、硬规则自毁），数值不闭环/统计口径/待议留白/喜剧向简化/未发生后续章洞**禁止标红**，无致命伤总评最多黄灯且黄灯即可完成，禁止「疑点从红」。`body_audit` / `editor_audit` 含跨章内容重复专项（【重复定点】；body 另注入再前若干章压缩去重对照）、浅白专项（【浅白定点】）与**读者解释/可读性**专项（【解释定点】；checklist `reader_explain`）。`worldbuild_audit` 含【矛盾定点】；上下文为 lore 全文级摘要（约 14k 字节）+ 角色 L1 行，**禁止**因截断未见后半段判「材料缺失」；助手解读报告须区分误报/真缺口，不得擅自宣布无红灯冻结。`maintain_audit` 体检命中禁改判绿。文末强制 `总评：红灯|黄灯|绿灯`。大纲：已写入字段零通融（`minimal` 档仅致命项必红）；未开写后续章/卷缺口可留白、禁止仅因此总评红。技法/横评 `*_audit_score` 同步零通融 + `novel_dimensions`（JSON 多字段忽略即可）。`/write audit`、`/outline audit`、`/worldbuild audit`、`/maintain audit`、`/editor audit` 直调同 tool。

**展示约定**：世界增量只渲染每实体当前快照（MAX `seq_no`），优先 `label`（如 `第N章后 · 角色 · 摘要`）；关系 join 人名；事件用 `title`/`event_no`。

---

## 4. 代码规范

- **Edition**：2021；workspace 统一依赖。
- **错误**：库 `thiserror`；二进制 `anyhow`。
- **测试**：`cargo test --workspace` 须绿。
- **安装 / 打包**：优先跑仓库根 `install.bat`（`cargo build --release -p xujing-cli` + 复制到 `%USERPROFILE%\.cargo\bin`）。**禁止**默认依赖会强刷 crates.io 的裸 `cargo install`（易因网络超时失败）。若必须用 cargo install：加 `--offline`（依赖已在本地缓存时）。
- **每次功能更新收尾（强制）**：改完代码后必须执行打包验证并保证通过，再汇报：
  1. `cargo test --workspace`（或至少改动相关 crate 的 `--lib` 测试）
  2. 仓库根执行 `install.bat`，或等价：`cargo build --release -p xujing-cli` 后把 `target\release\xujing.exe` 拷到 `%USERPROFILE%\.cargo\bin\xujing.exe`
  3. `xujing --version` 能跑通
  网络拉包失败时改用 `--offline` / `install.bat`，不要只停在 `cargo build` 未安装。
- **大文件拆分约定**（方便读改，对齐 §2 第 1 条否决项）：
  1. **硬顶 1500 行**（不含大块 `#[cfg(test)]`）：超过即评审否决，必须按逻辑域拆目录。**软顶 800 行**：建议单文件 ≤800；800–1500 须尽快拆，禁止在已 ≥800 的文件上继续堆新逻辑（**先拆再加**）。
  2. 形态：`foo.rs` → `foo/mod.rs` + 子文件；**模块路径与 crate 根 `pub use` 不变**（外部仍 `use xujing_db::ProjectRepo` 等）。
  3. 同一类型多文件扩展：`impl Type { … }` 按域分文件（如 `ProjectRepo`）；**禁止**整份拷贝、双重 `impl`、跨文件重复定义同名方法。
  4. 只搬文件、不改行为；勿顺手重命名对外 API。每拆完一个目标：`cargo test -p <crate>`；全量收尾仍走上面「打包验证」。

---

## 5. 目录与 crate 边界（实况）

```text
web/                # Vite + React SPA 源码 → build 到 xujing-web/static
crates/
  xujing-cli/       # TUI、serve/unlock、secrets、llm-check、锁生命周期
    src/tui/        # mod=共享类型+薄 run；generation/gen_pump/frame/input/chat_util
                    # + render/editor/drive/commit；goal/ extract/ status/ 为按域子目录
  xujing-web/       # axum JSON API + SPA 静态托管、锁门闩、设置读写
    src/routes/     # 按 HTTP 域：meta_lock/chapters/db_edit/settings/global_crafts/compare…
  xujing-core/      # ProjectLock、config、CollaborationHub、pending、session
    src/config/     # app sections / llm_types / llm_io / project_io
  xujing-agent/     # Narrative（jinja system）、MCP stub、CraftLookup、Goal
    src/tool/       # trait+Registry；db_query/db_write/craft/global_crafts/progress…
    src/audit_tool/ # 嵌套审计 common + 各域 *AuditTool
    src/goal/       # planner/（snapshot/chapter_parse/execute…）+ nudge/parse/runtime
    src/narrative/  # run_turn + prompt 组装
  xujing-context/   # SqlTemplate + AiAutoExtract stub
  xujing-craft/     # WritingStyle / Outline* Extractor（/extract）
    src/writing_style/ outline/  # 提取管道按 types/pipeline/profile… 再拆
  xujing-db/        # migrate、repo、web_edit（浏览/白名单写）
    src/repo/       # project_scene/character/lore/crafts/outputs/commit
    src/body_repo/ outline_repo/ global_crafts/  # 按 CRUD/render/commit 再拆
  xujing-commands/  # slash + completions()
  xujing-llm/       # Stub + OpenAI 兼容 HTTP
  xujing-templates/
```

### 常用命令

```bash
cargo test --workspace
cd web && npm install && npm run build   # 构建 Web SPA（改了前端时）
install.bat                              # 推荐：release 编译并安装到 ~/.cargo/bin
# 或（依赖已缓存时）：
# cargo install --path crates/xujing-cli --force --offline
xujing init --name 试作 --path ./my-novel
xujing run --project ./my-novel
xujing serve --project ./my-novel
xujing unlock --project ./my-novel
xujing secrets set
xujing llm-check --project ./my-novel
```

**注意**：裸 `cargo install --path ... --force`（无 `--offline`）会刷新 crates.io，在弱网环境下常因 `transfer too slow` 失败；日常请用 `install.bat`。

---

## 6. 里程碑与明确不做

| 里程碑 | 状态 | 说明 |
|--------|------|------|
| M1 核心骨架 | **完成** | |
| M2 闭环写回 | **完成** | |
| M3 会话 Codex 化 | **完成** | |
| M4 叙事技法 | **完成** | |
| M5 Web 与预留 | **完成** | 锁、用量、扩展点 stub |
| 1A 缺口补齐 | **完成** | 模板/Agent 配置/领域 slash/Shift+Enter/Tab 补全/Token 栏/outputs 筛选 |
| Web 空闲编辑 + 全库浏览 | **完成** | `/db`、白名单写、`web_edit_logs`、锁门闩 |
| OpenAI 兼容 + 加密凭证 | **完成** | `credentials.enc`（可选）、`llm-check` |
| toml 多模型 + `/model` | **完成** | 全局 `~/.xujing/llm.toml`；`[llm.profiles.*]` 明文 key；会话内切换 |
| 建设定 Worldbuild Agent | **完成** | init 后自动进 `worldbuild`；开书最小集 8 必做 + 可选维；五阶段对话；`lore_entries` 类型含 premise/power_system/society/timeline |
| Outline Agent | **完成** | `/agent outline`；O0–O7；迁移 v5；`commit_outline_pending`；`/outline` `/outline audit`；见 `待深化项.md` |
| Maintain Agent | **完成** | `/agent maintain`；M0–M3；体检+`maintain_audit`；`update`/`delete`/`merge`；`commit_maintain_pending`（删前快照） |

**相对 PRD 仍明确不做**：真实 MCP、评估集、`ai_auto_extract` 真实现、PostgreSQL、实体级语法高亮、自动 compact、完整撤销栈、Web 配密钥、Web 建设定向导、大纲 Skill 重写、逆向提取、Maintain Autopilot 免确认/后台扫（见 `待深化项.md`）。

**已做（不再列「不做」）**：模型驱动 Tool Loop（只读自动执行；写库仍 Phase2）；**Goal 计划→派发域 Agent（无总目标/空 transcript）→LLM 项完成裁判打勾→主模型验收闭环**（`/goal` 用户确认 / `/goal-auto` LLM 代确认；LLM checklist；动作发生后 LLM 对照项标题打勾，黄灯可完成；验收重计划）。

---

## 7. 工作方式

1. 读本文件 → 做一小步 → 验证 → **打包安装通过** → 必要时更新本文件 → 汇报剩余与下一步。
2. 不确定先问；解释与文档遵守 §2 第 10 条（通俗易懂）。
3. 一步一验；功能更新结束前必须按 §4「每次功能更新收尾」跑通 `install.bat`（或等价 release 安装），不得只编译不安装。

---

## 8. 变更日志

| 日期 | 变更 |
|------|------|
| 2026-08-04 | **大文件硬顶 1500 + TUI 再拆 + Goal 审计全文落盘**：§2/§4 明确单文件硬顶 1500（否决项）、软顶 800、先拆再加；`tui/goal|extract|status` 改子目录、`mod` 抽 types；修 `goal_last_audit_report` 写入 `ThreadGoalRuntime`（resume 后文风红仍可 style-only 采纳） |
| 2026-08-04 | **大文件按逻辑拆分**：§4 增拆分约定（≤800/硬顶1200、目录模块、多文件 `impl`、禁整份拷贝）；§5 补子模块树。修复 `repo/` 半拆损坏并按域剪切；`tui/` 主循环再拆 `generation/gen_pump/frame/input/chat_util`；拆 `routes/`/`body_repo`/`outline_repo`/`global_crafts`/`tool`/`audit_tool`/`goal/planner`/`writing_style`/`outline`/`config`/`narrative`（只搬文件、crate 根 re-export 不变）；`cargo test --workspace` 全绿 |
| 2026-08-04 | **Goal 审计死锁全面修复**（修 Session 8e25a46e「重写1-3章」反复红灯暂停）：① `infer_audit_mode` 兜底重写正文归 minimal（重写/修改/改写/回改/重编第 等正文修订词归 MINIMAL，大纲/梳理/规划/设定/整理/编排/审计词仍 strict，判定顺序先 strict 后 minimal）；② 生成侧铁律前置自检（`body_system` 简易十条升级为正文前确定性自检：先否后肯=0/比喻≤1/短独段<3，Goal 写项交付门闩对 `chapter_body` 跑 `scan_iron_violations`，违规打回并注入违规摘录，复用 2 次重试上限）；③ 修补轮定点改句（`render_audit_fix_nudge` 注入当前章旧稿，只改审计点名处、禁止整章换皮；`goal_nudge_audit_fix` 要求先【修改】清单再出正文）；④ 只红文风类时仅 patch chapter_body（不连带改写状态实体）；⑤ 事实锁对齐（正文/`chapter_body`/状态实体三处一致）；⑥ 开篇章验收定位（禁因收益未兑现/爽点未达峰判红）；⑦ `auto_accept` 分级（新增 `audit_red_is_style_only`：Unattended 且红灯仅文风类时用尽采纳，事实类红仍暂停；`goal_last_audit_report` 存报告全文）；⑧ 总评行强约束（缺行判审计无效自动重审）；⑨ `db_query chapters` 按章号查询（`parse_chapter_nos_from_text` + 标题回退，修「第1章 规则已加载」标题串无匹配；删 `parse_chapter_range`）；⑩ 正文体积控制（开篇章 2500-3500 字；拟写入条目 ≤6）；`body_audit`/`render_iron_scan_block` 铁律强制红加 minimal 条件 |
| 2026-08-03 | 文风/抗AI逻辑调整：**正文生成侧（body/drive）移除完整 body_deai 硬约束**，改为简易十条自检（尽力即可）+ 审计侧 `body_audit` 检测（【AI味定点】+程序化铁律扫描）与 B4/Goal 定点修正把关；polish 保留抗AI兜底。**文风优先级改为 style_reference.txt（最高）> 全局技法五类 > 库内技法 > 默认中国网文**：`style_ref.rs` 的 `render_style_guidance_block` 增加 `deai_highest` 参数（仅 polish 传 true）；body/drive/polish 模板、`craft_self_check`、`agent_compare` 同步；`narrative.rs` 近端铁律改写作提示、deai_block 仅 polish 渲染 |
| 2026-08-03 | 全局技法（/gc 五类：段效/章纲/世界观/人物案例/爽点）升为**生成时首要写作参考**：body/drive/polish/outline/shuangdian/worldbuild 模板加「写作参考优先级（全局技法优先）」段与跨 domain 强制引导（pe/co/cc/sd 各一次无 q list→get 选型）；`craft_self_check` 增「全局技法」自检键；`tools_guidance` 的 `global_crafts_list` 声明五类 domain 与优先语义；`character_agent.json` 挂 `global_crafts_list`/`global_crafts_get`（此前缺失）；其余写作技法（项目 crafts_* / 文风 / style_reference）降为辅助 |
| 2026-08-03 | `/gc` 新增爽点技法 domain（`shuangdian`）：仿人物案例 cc 的按类型归并去专名爽点卡（每卡带 when_to_use/prompt_block/variants + profile_json 十二维参数摘录）；新增 `ShuangdianGcExtractor`（run 前缀 `sdc_`，chunk→增量 merge_delta→全书 merge 去专名成卡，失败确定性降级按 `_key` 归并）+ `extractor_shuangdian_case_{chunk,merge_delta,merge}.jinja` 三模板；CLI `/gc run sd|爽点|sdc|shuangdian_case`（`sd`/`爽点` 仅 /gc 语境映射，项目级 `/extract run shuangdian` 不变）与 `/gc resume`；Web 左栏第五入口 + `POST /api/global-crafts/extract` kind 分发；`config/shuangdian_agent.json` 挂 `global_crafts_list/get`（domain 白名单自动生效） |
| 2026-08-02 | Goal 意图感知审计：主模型在计划 JSON 顶层按用户输入意图给出 `audit_mode`（`strict`=大纲/修订着重审计 / `minimal`=推进正文最低书写要求，仅致命项必红、黄灯即放行）；新增 `audit_minimal_preamble.jinja` 宽松姿态并让 `worldbuild/outline/body_audit` 按 `mode` 条件 include（`goal_nudge_audit_fix.jinja` minimal 分支只修致命红）；`ThreadGoal.audit_mode` 贯通 parse→planner(`infer_audit_mode` 兜底)→TUI→审计工具 args；非 Goal 手动审计缺省 strict 行为不变 |
| 2026-08-02 | PE/CO 提取合并目录全量覆盖：`effects_catalog_summary` 上限 500→`GLOBAL_CATALOG_FULL_LIMIT`(5000)、`when_to_use` 截断 60→40 字，五处调用点（CLI `/gc run`/`resume`、Web 全局提取、PE/CO 每章写库后 reload）80→全量；合并提示词改适度偏粗归纳（同族并卡、表达差异挂 variant），收敛效果卡数量 |
| 2026-08-01 | 修复 Goal 会话五个系统短板：`outline_beat` schema 卡片注明定位键（`chapter_id` 可省略，按 `doc_id+chapter_no` 兜底）；`db_query outline_chapters` 输出 `id` 并按章号/区间过滤；大纲审计按 `scope_note` 章号 focus 优先渲染（新增 `render_outline_full_block_scoped`）且模板禁编造截断引用；Goal nudge 的 commit skip 提示按域（大纲/正文）过滤；`ai_smell` 段红升级 body 审计总评红灯并触发修补轮；审计黄灯改向建议摘录注入下一项 nudge 一次 |
| 2026-08-01 | `/gc cc|wv` 单元内切窗阈值可配置：硬编码 `WINDOW_CHARS` 改读 `[extractor].window_tokens`（token，内部×4 估字符；**0=不切窗整个单元直接喂**；默认 80000≈32 万字符，减少细拆）；`EvolutionInput.window_tokens` 贯通 CLI/Web，`GcRunMeta` 存该值随断点续跑恢复；新增 `ExtractorSection::clamped_window_tokens`（0 透传、其余≥1000）与 `derive_window_chars` |
| 2026-08-01 | cc/wv 增量合并重构：`character_case`/`worldview` 由「末尾一次性合并全部 delta」改为「每单元完成后 LLM 增量合并进累积池（`character_case_pool.json`/`worldview_pool.json`），失败确定性降级 merge_window_delta；中间池保留 `_key` 真名，仅最终 merge_book 去专名成卡；新增 `extractor_character_case_merge_delta.jinja`/`extractor_worldview_merge_delta.jinja`；resume 兼容旧 deltas 目录（确定性折叠成 pool） |
| 2026-08-01 | 修 `/gc resume`（无参）跳错 run：`list_extractor_runs` 改按 `updated_at` 时间降序（checkpoint 优先，目录 mtime 回退）；无参 resume 分域过滤（`/gc` 只选全局 pe/co/wv，`/extract` 只选项目 run），带 run_id 仍走精确/前缀匹配 |
| 2026-08-01 | 剧情-丰富比例改为**按章分析制**：移除全局预设区间（6:4~7:3、丰富不过半、高潮≤10%、过渡30-50%、日常40-50%、2-3段插1-2段）；章纲 `plot_enrichment` 由 O4 按本章需要自拟占比（区间或定性）+依据；正文/审计无章纲时只守定性底线（剧情主干可辨、丰富有锚点、避免连段失调、伏笔可回收） |
| 2026-07-31 | 剧情-丰富维度：段效 chunk 增 `driven`/`enrich_subtype`/`anchor`（删除测试+状态变化判定；六类丰富子类型）；merge 按五大法则归类、丰富卡带密度提示；章类型/细纲提取补 `enrichment_ratio`/`lead_enrich_types`/`rhythm` |
| 2026-07-31 | 章纲 `plot_enrichment`（迁移 v16）：O4 拟写入块与 schema_card 增字段；章纲渲染注入正文/审计；新增 `plot_enrichment.jinja` 全局硬约束（黄金比例 6:4~7:3、密度曲线、交替节律、锚定规则）include 进 body/polish/drive system；`body_audit` 增 `plot_enrichment` 检查项与【剧情丰富定点】专项 |
| 2026-07-31 | 世界观合并强制单条「骨架摘要」；写库对该卡替换全部 variants |
| 2026-07-31 | `/gc` pe/co/wv：去掉单元内 soft_windows；按章或装箱段各一次 LLM（对齐 extract chunk） |
| 2026-07-31 | `/gc` 切分进度：按章显示「已按章拆分 N 章」，按 token 才显示「装箱」 |
| 2026-07-31 | `/gc resume` 支持 pe/co/wv；run_meta 存 extract_unit；世界观增量落盘 deltas |
| 2026-07-31 | `/gc` 切分：`--chapter` 按章、`--chunk` 按 token 装箱（互斥；`=` 后读范围）；Web chapters/chunks 同语义 |
| 2026-07-31 | 全局技法独立入口：CLI `/gc`/`/global-crafts`；`/extract run` 拒绝 pe/co/wv；Web 文案对齐；`/extract resume` 遇全局 run 自动分流 |
| 2026-07-31 | 全局技法扩展：`chapter_outline`/`worldview` domain；Web 左栏三入口；extract kind 分发；世界观一书一卡不智能合并 |
| 2026-07-31 | 全局技法 Web 智能合并：选模型分析相似效果卡 → 确认后 merge（迁 variants、删并入卡） |
| 2026-07-31 | 段效边读边标：模型自行切段+分析（失败回退程序切）；单元内不再 12k 分窗 |
| 2026-07-31 | 正文章节修改记录：`chapter_body_revisions`；CLI/Web 写入落版；Web 预览任意版 + 恢复为当前 |
| 2026-07-31 | 全局技法：强制本章首次 list 禁止 q、limit=100 全目录，再点名 get；禁止用 q 当主检索 |
| 2026-07-31 | 全局技法 tool：`global_crafts_list`/`global_crafts_get` 替换 `global_craft_lookup`；domain 白名单可扩展；一章多场景各自 list→get→选定；规范写入 agent.md |
| 2026-07-30 | 段效：每章 merge 后自动写入全局库，CLI/Web 不再整次确认 |
| 2026-07-30 | 段效提取提示词：chunk 强调尽量多提、效果/手法写细；merge 强调归类宜细、多挂差异 variant |
| 2026-07-30 | 段效 `/extract resume`：识别 `pe_*`；checkpoint+run_meta 落盘；按章跳过已完成 merge 续跑并恢复全局确认卡（custom 仍不支持） |
| 2026-07-30 | 全局技法库二期：单条 CRUD + variant 原地 upsert；Web 编辑/删除；Web 选书跑 paragraph_effect（确认后写入） |
| 2026-07-30 | `/extract`：`--chapters`/`--chunks` 支持范围 `A-B`/`A..B`/`A-`（保留单数=前 N）；段效 `chapter_no` 用绝对序号便于接跑 |
| 2026-07-30 | 全局段落效果技法库一期：`~/.xujing/global_crafts.db`；`/extract run paragraph_effect` 逐章切段+按效果 merge；`global_craft_lookup`；Web 只读浏览/导出 |
| 2026-07-30 | 建设定/大纲协作：待议清单+铰链确认+「可以/继续」消歧；outline 完成后单题问下一步；`worldbuild_audit` lore 上下文由 60 字节改为约 14k 并含角色 L1，防截断误报 |
| 2026-07-29 | 文风：`style_reference.txt` 硬加载优先；无技法默认中国网文；提取偏氛围、去字数/条数硬限；注入 body/polish/drive/narrative/editor/audit/extract |
| 2026-07-29 | TUI 多行粘贴：`【已粘贴 N 行】` 折叠 + Enter 展开发送；`EnableBracketedPaste` + PasteBurst（防 Windows 换行误发） |
| 2026-07-28 | 读者解释技法 + 可读性审计：共享 `reader_explain.jinja`；文风/生成自检增「解释」；`body_audit`/`editor_audit` 增【解释定点】与 checklist `reader_explain`；禁说明书旁白 ≠ 少解释 |
| 2026-07-28 | Goal 审计修补：仍仅总评红灯触发闭环；修补轮内红灯+黄灯同修（无红灯时黄灯可直接打勾） |
| 2026-07-28 | 对照台：跑完自动落盘 `.xujing/compare_runs/` JSON 快照（不写库）；左栏历史列表 + 只读回看；`GET /api/compare/runs` |
| 2026-07-27 | Goal：`xujing.toml` 启动时 toml_edit 补缺 `[goal]` 新键（`max_audit_fix_rounds` / `auto_accept_audit_exhaust`），不覆盖已有值 |
| 2026-07-28 | Drive Agent：正文驱动闭环（细纲门闩→正文门闩→采纳写库）；草稿会话内；允许无章纲；审计同轮改稿；Goal `drive.chapter` 可选 |
| 2026-07-27 | Goal：`[goal] auto_accept_audit_exhaust`；修补轮次用尽仍红时可选默认采纳打勾（默认 false=暂停） |
| 2026-07-27 | 写作成品读者程度：共享 `plain_reader_level.jinja`（小学生可读、深设定浅表露）；注入 body/polish/narrative/outline/worldbuild/character/shuangdian/editor、deai、审计与文风提取；技法自检增「浅白」 |
| 2026-07-27 | 地球人名工具 id 改为 ASCII `generate_earth_names`（兼容旧中文名）；修部分 API 拒收中文 tool name 的 400 |
| 2026-07-27 | `/goal resume` 重置修补/交付/裁判等继续配额并保留审计红旗；`PlanStep::Halt` 改为真正 pause |
| 2026-07-27 | 审计提示词零通融 + 自拟五维：`audit_strict_preamble`；域审计/技法横评收紧；大纲未开写仍可留白；修补须消五维红灯证据 |
| 2026-07-27 | 正文写章按目标章截断世界状态：重写前章时不注入本章及后续的人物/势力/物品/关系/事件更新；body `db_query` 同步截断 |
| 2026-07-27 | 对照台：支持全部域 Agent 提示词模式（+ free）；`agent_compare` 通用组装 |
| 2026-07-27 | 对照台：全部生成完后一次汇总横评选最佳（best_index/ranking/verdict）；UI 标最佳 |
| 2026-07-27 | 对照台默认 Body 模式：按章号复用 body 上下文生成；自由模式保留；`AssembleRequest.chapter_no` 覆盖 |
| 2026-07-27 | Web 模型对照台：同提示词并行多 profile 生成 + 指定审计定量横评 + 多窗；`/api/compare/*`；`build_llm_provider` 抽至 xujing-llm |
| 2026-07-26 | `/goal resume 继续` 等：子命令改词边界前缀匹配，暂停文案改为「请输入 /goal resume」，避免误开新目标 |
| 2026-07-25 | Goal `body.audit` 按章就绪：只认 `body_audited_chapters`+按章 lights；禁指针+全局 done 假完成；验收/计划禁泄漏内部旗标名 |
| 2026-07-25 | Goal 空转/审计闭环：拟写入未闭合与空响应限次重试(2)后暂停；正文/建设定审计钉死`总评：X灯`；无总评限次重审；裁判红灯/none硬覆盖；写审交错计划；扩纲禁拉 chapters 全文 |
| 2026-07-25 | 工具「生成地球人物姓名」：本地按语种生成地球人名，外语音译中文；挂 narrative/worldbuild/outline/character |
| 2026-07-22 | Goal `body.audit`：标题支持第4-6章/列举/中文数字；计划落地按章展开；ForceAudit 显式章号不注入会话草稿 |
| 2026-07-22 | Web 设置 LLM：可写各 profile 的 temperature / top_p / top_k（toml_edit；top_* 进 extra_body） |
| 2026-07-21 | body/editor 审计增跨章重复性：清单 +【重复定点】；body 注入再前3章压缩去重对照 |
| 2026-07-21 | Goal 验收：收紧 `new_items` schema 提示；解析容忍数字 `id`、拒绝纯字符串项 |
| 2026-07-21 | 文风：提取/汇总/审计/修订/仿写与 body 自检增「读者代入感」可执行要求 |
| 2026-07-21 | Goal 派发隔离：域 Agent 无总目标/空 transcript；get_goal/update_goal 仅 narrative |
| 2026-07-21 | Goal 正文审计章号：入库指针+1后审项回落到最近有正文的章，禁止跟空指针 |
| 2026-07-21 | Goal 重写/重编：计划禁先审旧稿；扩关键词；正文修订须 nudge∧commit；审计禁「无需重写」越权 |
| 2026-07-21 | 降AI：禁「令人牙酸」评价腔；禁角色无依据精确「数数」炫技 |
| 2026-07-21 | TUI 输入框按显示宽度逐字折行（修 `/goal` 后中文被 WordWrapper 整词挤下行） |
| 2026-07-21 | `anti_ai_markers`/技法「抗AI」依据：定性做法，禁止数处数/频次配额（密度仍由 body_deai） |
| 2026-07-21 | 可选 `[llm].http_proxy`：LLM API 代理；Web 设置可写；schema 3 |
| 2026-07-21 | Goal 修订项：就绪须 nudge∧commit；写库证据注入裁判；禁止讨论稿空谈轮 |
| 2026-07-21 | Goal 派发注入本项提示词：nudge 带 item_task；ForceAudit 填 scope_note/focus；body_audit 支持 focus |
| 2026-07-21 | Goal 禁 extract/reverse 调度；custom 提取两阶段（先 schema 再切段）；`--custom=` 为 `--brief` 别名 |
| 2026-07-21 | Goal 计划项打勾改由 LLM 对照项标题判断；废除硬绑总评绿灯；黄灯可完成；禁止已有正文秒勾；同一项裁判重试上限 2 |
| 2026-07-20 | 按章截取+自定义提取贯通：CLI `--chapters`/`--brief`/custom；Goal intent/PlanStep；db_query crafts_custom/reverse_custom |
| 2026-07-20 | 正文主导：纲领只定方向；O5 仅用户触发；不审未发生后续洞；入库后旁白可回改纲领；MIN_OUTLINE_BODY=15 |
| 2026-07-20 | polish：对话触发「结构大改」模式（打散重排、只留关键信息清单；默认仍微调） |
| 2026-07-20 | character_state 拟写入强制 `name`；schema 卡片对齐；写库兼容 `character_id`/`id` 别名 |
| 2026-07-20 | Goal-auto：门闩改为 LLM 代确认（非静默 Auto）；审计仅认总评绿灯；commit 跳过警告落盘；卷纲 target；禁假确认复述 |
| 2026-07-20 | Goal 双入口：`/goal`=Assist 全部门闩三选一+其它；`/goal-auto`=Unattended；确认档写入 ThreadGoal |
| 2026-07-20 | 爽点逆向：overview+catalog 先归纳类型再按类计数/列举/频率评价；禁止只抽几条 |
| 2026-07-20 | 降AI借入预设「活人感」：完整口语对白/残句禁令/句子像河；审计类型补对白书面礼貌腔与残缺冷淡 |
| 2026-07-20 | Goal：取消 `default_body_chapters`；未写明章数→跟计划（-1）并回填；识别「前N章」；句长口径改为均匀中等可读 |
| 2026-07-20 | 逆向蓝本改为按需查阅：取消 `{{reverse_block}}` 被动注入；用户/Goal 要求参考蓝本时 `db_query scope=reverse` |
| 2026-07-20 | 逆向提示词对齐蓝本表：12 个 extractor_reverse_* + Rust fallback 强调「只写 reverse、结构化 JSON、排序/去重」；`db_query` guidance 补 reverse |
| 2026-07-20 | Reverse 蓝本独立表 v13：`reverse_runs`/`reverse_payloads`；reverse 只写蓝本不写世界；按需 `db_query reverse` |
| 2026-07-20 | Goal：修红灯漏检；修订/仿写禁止交付线秒勾；无路径仍保留 imitate_mode；验收要求实质改写 |
| 2026-07-20 | TUI：主窗下方固定 Goal 进度坞（进度条/分项勾选/当前项帧动画） |
| 2026-07-20 | Goal：计划→打勾→主模型验收闭环；每次 `/goal` 新建；修第二次秒完成；相对章数当前章有正文则从下一章起算 |
| 2026-07-20 | 人物逆向：JSON 修复/失败跳过；digest 注入；深卡 schema；字段映射；拒角色N占位 |
| 2026-07-20 | 卷纲逆向：先 snapshot 再 extract；跨段续未完卷；complete 入 meta；merge 按 title；vc overlap≥8000 |
| 2026-07-19 | 总纲/卷纲扩展：v12 `structure_json` 取代固定三幕；总纲补主要/次要矛盾与脉络；卷纲补主旨/全文作用/角色/脉络；逆向 vc 只写卷+boundary_notes |
| 2026-07-19 | 逆向写库：每段 extract → LLM 合并（snapshot+delta）→ apply；不再仅靠 Rust 字段累加 |
| 2026-07-19 | `/extract reverse [kind]` + Goal `RunReverse`：按段合并写世界；技法提取与逆向分动词 |
| 2026-07-19 | Goal 二期：默认 Unattended 自动写库；仿写 extract→reverse→技法门闩→wb/outline/body |
| 2026-07-19 | Goal 跨域编排一期：`/goal` + Capability 目录 + 确定性 planner（wb→outline→body）+ Assist 写库卡片 + `get_goal`/`update_goal` + GoalNudge |
| 2026-07-19 | chapter_body 缺 outline_chapter_id 时按章号从写作指针/大纲/已写章补全（修 polish 入库跳过） |
| 2026-07-19 | polish 主旨：抗AI > 文风 > 细纲及其它；冲突以 body_deai 为准 |
| 2026-07-19 | polish 模板去掉项目指令/设定包注入（类型·卖点·主旨等不进润色上下文） |
| 2026-07-19 | polish_chapter：get 第N章全文 / set_current 改写作指针；polish 工具 craft_lookup+polish_chapter |
| 2026-07-19 | Polish Agent：独立润色线程（技法+抗AI+当前章正文；无世界观；不审计；确认后 `commit_body_pending`） |
| 2026-07-19 | 拟写入字段名禁数字开头（修倒计时截空 body）；body_audit 程序化铁律扫描（先否后肯/短独段/比喻） |
| 2026-07-19 | body：生成只注技法 prompt_block；body_audit 注完整文风/细纲/爽点；B4【修改】+ revise nudge；扩充 extract prompt_block |
| 2026-07-19 | 降AI全量：分节规则（铁律/比喻/对白/全知/皮肤层）+ body 近端铁律注入 + 审计/写作卡/技法自检同步 |
| 2026-07-19 | 降AI禁词加「嗓子发干/喉咙发干」 |
| 2026-07-19 | 降AI成句：单字与单纯动宾不单独成句/成段；审计同步 |
| 2026-07-19 | 降AI去强制短句：删「每段十字短句/单字成段」；改为段落成句、单字不单独成段；审计同步 |
| 2026-07-19 | 抗AI模板正面化：`body_deai` 规则去「禁止/不是」改正面陈述；禁词种子去掉不足五字短句 |
| 2026-07-19 | 【技法】自检块：消费技法 Agent 可见输出须先自检；TUI Magenta 分色；`craft_self_check.jinja` |
| 2026-07-19 | Agent 流式分色对齐 Extract：Tool Loop/嵌套审计走 `ExtractProgress` 尾窗；阶段分色；`UiProgressBridge` |
| 2026-07-19 | Body 注入完整文风+爽点 Profile；`body_deai` 抗AI并存；optional_slots 的 style_profile 改真实简述 |
| 2026-07-19 | Editor 汇总卡片：`request_user_input`（≤8题）+ 统一 CLI 问答 Overlay；草案→汇总拍板→最终入库稿→卡片写库；替换全部 Yes/No 打字门闩 |
| 2026-07-19 | outline_ref：`action: update` 等价 upsert，避免统一写库「未知动作」整批跳过 |
| 2026-07-19 | 统一写库硬格式：editor 强制 entity/action；缺 entity 启发式补全；解析失败保留草案可「重新统一写库」 |
| 2026-07-19 | 入库建议门闩：Idle 也认【入库建议】；不通过保留草案；Yes 统一写库文案；drafts 空可用 routes 兜底 |
| 2026-07-19 | Editor Agent：审定 + 两段式轻派修（草案→入库建议 Y/N→**editor 统一拟写入一次确认** `commit_editor_pending`）；`db_query` 扩 chapters/shuangdian/world_delta/relationships；蒸馏 novel-editor-reviewer |
| 2026-07-19 | DB tool 统一：`schema_card` 注入 + `db_query` schema/schema_all；outline 禁 lore_entry 并警告；人物字段别名；resume/session 不覆盖 world.db；commit 后 checkpoint 再快照 |
| 2026-07-18 | 技法注入：归属 Agent 完整 `profile_json`，跨线程/optional_slots 仅 `prompt_block` |
| 2026-07-18 | 爽点体系：`/extract run shuangdian`→`crafts_shuangdian`；`/agent shuangdian`；`{{shuangdian}}` 注入；大纲粗范门闩 |
| 2026-07-18 | Extract：`--chunks=N` 只分析前 N 段（Tab 补全）；读文件 UTF-8 失败回退 GBK |
| 2026-07-18 | 人物最终审计：去专名只严排 Profile；确认摘要不展示抽样原作信息 |
| 2026-07-18 | 审计确认人读摘要（禁墙式 JSON）+ 流式【思维链输出中】动效 |
| 2026-07-18 | Extract 全阶段 stream + 取消整请求 120s 超时；TUI 阶段分色与尾 10 行预览 |
| 2026-07-18 | llm.toml 启动补缺改 toml_edit DocumentMut（对齐 Codex），不再 serde 整文件重写，保留注释 |
| 2026-07-18 | llm.toml：`schema_version`+`[llm.routing]`（Agent/Audit/Extract）；profile `temperature`/`extra_body`；启动只补缺；`/model` 只改 default |
| 2026-07-18 | 人物提取：纯技法提示词；必填 `support_archetypes` + `trait_stability` |
| 2026-07-18 | 人物体系：v11 人物卡加列；`/agent character`；O3 起写关系；`/extract run character`；character_bible 注入 |
| 2026-07-18 | 总纲/细纲提示词对齐纯方法技巧；细纲抽样改为连续约3章 |
| 2026-07-18 | 卷章提取：纯方法技巧提示词；抽样改为约10章连续窗；plot_type_targets 键统一 |
| 2026-07-18 | 大纲提取 chunk 不再二次截断（对齐文风完整段）；`chunk_tokens` 上限 50 万 |
| 2026-07-18 | 总纲抽样改为约 20 章连续窗（复用 pick_chapter_window_sample） |
| 2026-07-18 | 大纲提取审计分轨（档案/结构/去专名）+ 专名污染门闩；总纲抽样改为首中末 |
| 2026-07-18 | 大纲三技法 v10：master/volume_chapter/beats 独立 extract+审计+表；`/extract run [kind]`；outline/body 注入 prompt_block |
| 2026-07-18 | 技法分表 v9：`crafts_writing_styles` 等四表；废弃 crafts/versions；文风一源一行 UPSERT；提取前覆盖确认；Web 技法包导入导出 |
| 2026-07-18 | 降AI：`body_deai_rules`+`body_deai.jinja` 注入正文生成/审计；`ai_smell`+【AI味定点】；`/extract` 增 human_signatures/anti_ai_markers/详细禁词 |
| 2026-07-17 | init 不预置示例技法；启动/restore 清理示例标题；世界快照恢复保留技法表 |
| 2026-07-17 | `/extract resume|back|runs` 断点续跑与退回阶段；Tab 补全 extract 参数；checkpoint/ui_pending 落盘 |
| 2026-07-17 | 文风审计只审写法（不因专名/情节扣分）；审计/技法人库摘要分段可读；进度前缀 `提取 ·`/`审计 ·` |
| 2026-07-17 | `/extract`：章优先拆分再 token 装箱；后台提取+进度+Esc 取消（修复 TUI 假死） |
| 2026-07-17 | 技法研究首期：`/extract` 取代 `/import novel`；`extractor/` + `[extractor] chunk_tokens`（默认100k）；`extractor_writing_style` 切段文风汇总入库 |
| 2026-07-17 | 正文 title 强制：B2 输出 title；入库剥「第N章」前缀、空 title 拒绝；Web「阅读」目录+导出 txt |
| 2026-07-17 | Maintain Agent：整库体检+审计+update/delete/merge 写回；`/maintain`；删前快照 |
| 2026-07-17 | 大纲：章 `title` 列（迁移 v6）；写回去重/挂卷/去引号；人眼「第N卷/章」；Web 无 `id` 表用 `project_id` 浏览；同步 `.xujing/project_id` |
| 2026-07-17 | Tool Loop 改为流式+续轮（对齐 Codex 节奏）：带 tools stream，有工具再续轮，有正文定稿；空包仅在已查库时不带 tools 补一轮 |
| 2026-07-17 | Tool Loop：带着工具列表回空包时不炸；已查库则不带工具再要一轮正文 |
| 2026-07-16 | Tool Loop：模型说完直接用正文，不再扔掉重问；agent.md 硬约束「说明要通俗易懂」 |
| 2026-07-16 | 取消 init 预置「开场/主角」占位；启动/resume 自动 `purge_placeholders` |
| 2026-07-16 | 系统提示补 tool-calling 指引（`tools_guidance` + 三份 jinja） |
| 2026-07-16 | Tool Loop 一期：只读 tool 循环、`max_tool_rounds`、强化 `db_query`；Codex 优先查阅；Autopilot 入待深化 |
| 2026-07-16 | Outline Agent：迁移 v5、`outline_*` 表、O0–O7、`/outline`/`/outline audit`、设计定稿与 `待深化项.md` |
| 2026-07-16 | 打包：`install.bat` 改为 release 编译+拷贝（避免 `cargo install` 刷 crates.io 超时）；agent.md 强制更新后打包验证 |
| 2026-07-15 | Phase 0 / M1 / M2 |
| 2026-07-15 | M3：会话 Codex 化 |
| 2026-07-15 | M4：叙事技法进化 |
| 2026-07-15 | M5：`xujing-web`、cli.lock、serve/unlock、`/usage`、预留 stub；主里程碑完成 |
| 2026-07-15 | 1A 缺口：叙事 jinja + `narrative_agent.json`；领域 slash；Shift+Enter / Tab 补全；Token 栏；`/outputs` 筛选；`/db` 全表浏览；空闲 Web 编辑 + 迁移 v3 |
| 2026-07-15 | OpenAI 兼容：`secrets set/clear`、`llm-check`、`credentials.enc`（Argon2id+AES-GCM）；尊重 `[llm].provider`；SSE 行缓冲 |
| 2026-07-15 | toml 多模型 profiles + `/model` 切换；key 主路径改为项目 toml 明文 |
| 2026-07-15 | TUI：闪烁光标、补全预览栏、ghost 虚字符；指令名与 model/scene/character/mode/agent 参数补全 |
| 2026-07-15 | 建设定 Worldbuild Agent：迁移 v4、`lore_entries`、清单配置、`/skip`/`/worldbuild`、init 后自动进线程 |
| 2026-07-15 | 建设定 v1：五阶段 Prompt；checklist 8 必做（premise/power/society 等）；lore 类型扩展；WORLD.md 同步白名单；`docs/.../novel-worldbuild` skill |
| 2026-07-15 | 对话区 Markdown 渲染；`/resume` 时间序选择器（↑↓/Enter）；SessionMeta `created_at`/`updated_at` |
| 2026-07-15 | 空会话不落盘；resume/sessions 显示用户输入摘要 + 本地时间；`last_user_preview` |
| 2026-07-15 | Web React 三栏 SPA：JSON API、会话 transcript、设置中心（无密钥写）；配置 IO 抽至 `xujing-core` |
| 2026-07-15 | Session 记住 agent：`SessionMeta.agent_thread`；`/agent`/`/skip`/`/worldbuild` 写入；`--session` 与 `/resume` 恢复 |
| 2026-07-15 | 输入栏 ↑↓ 翻历史提交（`InputHistory`）；取消 ↑↓ 滚聊天；编辑退出浏览；User transcript seed |
| 2026-07-15 | 容忍 SSE 收尾 `error decoding response body` 伪错误（流层 EOF + narrative 已有正文兜底） |

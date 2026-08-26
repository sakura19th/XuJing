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
- **全局技法库** = 本机 `~/.xujing/global_crafts.db`（跨项目；不进 world.db）：`paragraph_effect` / `chapter_outline` / `worldview` / `character_case` / `shuangdian` / `volume_outline` / `writing_style` / `foreshadowing` / `plot_loop`。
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
9. **借鉴 Codex**：新交互/Agent/Tool 可参考本地 `docs/codex-main`（研究目录，不入库、非必读）；协议可缩到 Chat Completions；写库仍守 pending。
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
| 可写表白名单 | `scenes` `characters` `character_states` `events` `crafts_writing_styles` `crafts_shuangdian` `crafts_character` `crafts_foreshadowing` `crafts_outline_master` `crafts_outline_volume_chapter` `crafts_outline_beats` `crafts_custom` `outputs` `lore_entries` `chapters` `items` `item_states` `faction_states` `relationships` `reverse_custom`（禁改 migrations / `*_state` 手改 / sessions 元数据；**`reverse_runs`/`reverse_payloads` 只读**；**`outline_*` 结构表只读浏览**，改动走 CLI `/outline` 拟写入） |
| Web 编辑 | 单行 CRUD + 二次确认；审计 `web_edit_logs`；无通用 undo。正文例外：`chapter_body_revisions` 可预览/恢复 |
| 大纲标题 | 卷/章人眼「第N卷/章 {短名}」；`title` 存短名 |
| Tool Loop | 流式+续轮；有正文定稿禁扔掉重问；写库仍 Phase2 |
| LLM | `stub` / `openai_compatible`；profiles 在 `~/.xujing/llm.toml`；Key：环境变量 → profile `api_key` →（可选）`credentials.enc`；无 key 报错不静默 stub；示例见 [`config/llm.toml.example`](config/llm.toml.example) |
| `/model` | 只切 **default** profile；routing 钉死的用途不受影响；`drive_prose` 空时先跟 `drive` 再 default |
| `drive_prose` | Drive **正文 gen/revise（含按审计改稿）** 专用 routing；细纲 gen/改/审计编排与采纳用 `drive`；嵌套 audit 用 `body_audit`/`drive_beats_audit` |
| Schema | 迁移权威见 [`crates/xujing-db/src/migrate.rs`](crates/xujing-db/src/migrate.rs)（当前至 **v20**：v16 `plot_enrichment`、v17 `project_goal`、v18 技法样本/人物声音/场景氛围时间、v19 `character_states(character_id, seq_no)`、v20 热表 `project_id` / `(project_id, name)` 索引） |
| 预留 stub | `AiAutoExtractAssembler`、`NoopMcpBridge`、`NoopCollaborationHub`、`NoopEvaluator` |

### Agent tools（`db_write` 注册但不暴露给模型）

| Agent | tools |
|-------|--------|
| narrative (main) | `db_query` `craft_lookup` `generate_earth_names` `reference_read` `get_goal` `update_goal` `request_user_input` `spawn_agent` `wait_agent` `list_agents` |
| worldbuild | `db_query` `worldbuild_progress` `worldbuild_audit` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| outline | `db_query` `outline_progress` `outline_audit` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| body | `db_query` `writing_progress` `craft_lookup` `reference_read` `global_crafts_list` `global_crafts_get` `body_audit`（**无** goal 工具；自由写） |
| drive | 配置同 body + `drive_beats_audit`；**运行时按 `DriveRuntime.allowed_tools` 求交**：Clarify=`db_query`+`reference_read`+`writing_progress`（**禁技法**）；细纲 gen=`global_crafts_*`+lookup+`reference_read`+query+progress；细纲 revise=仅 `db_query`+`reference_read`（**禁技法选型**）；细纲 audit=`drive_beats_audit`(+query)；**正文 gen/revise=`db_query`+`reference_read`（查设定核对硬锁，禁技法选型）**；章级正文 audit=`body_audit`(full)；采纳=空。系统提示 `tools_guidance` 与本轮有效 tool 同步。**审计与改稿分轮**：审计只出建议；改稿另轮（正文用 `drive_prose`） |
| maintain | `db_query` `maintain_audit` |
| character | `db_query` `craft_lookup` `generate_earth_names` `reference_read` `global_crafts_list` `global_crafts_get` |
| shuangdian | `db_query` `craft_lookup` `reference_read` `global_crafts_list` `global_crafts_get` |
| editor | `db_query` `editor_audit` `request_user_input` |
| polish | `craft_lookup` `global_crafts_list` `global_crafts_get` `polish_chapter` |

#### Agent → 全局技法 domain（生成侧 list→get）

| Agent | 点名 domain |
|-------|-------------|
| worldbuild | `worldview` |
| outline | `chapter_outline` / `worldview` / `shuangdian` / `volume_outline` / `foreshadowing` / `plot_loop` |
| body | `paragraph_effect` / `chapter_outline` / `character_case` / `shuangdian` / `writing_style`（`foreshadowing` 按需） |
| drive | **仅细纲 gen**：`paragraph_effect` / `chapter_outline` / `character_case` / `shuangdian` / `foreshadowing` / `plot_loop`（`worldview` 按需）；**不**消费全局 `writing_style`（靠 style_reference）；正文/改稿/澄清禁选型 |
| character | `character_case`（`worldview` 按需） |
| shuangdian | `shuangdian`；S2 加 `volume_outline` |
| polish | 重排时 `paragraph_effect`（可辅 `chapter_outline`/`character_case`/`writing_style`） |
| narrative / editor / maintain | 不选型 |
### Main 协作委派（非 Goal）

- **定位**：`/agent main`（narrative）结对导演：会话/澄清/编排/汇报；**禁止亲自写正文或【本轮拟写入】**；一切创作/写库 → `spawn_agent` → `wait_agent`/`list_agents`。**不**替代 `/goal` 长链路 checklist。
- **实现**：`xujing-core::CollabRuntime`（SessionMeta.collab 摘要）+ `xujing-agent` collab 工具（Tool Loop 回调，禁直接 invoke）+ CLI `tui/collab.rs`（mailbox、流式前缀 `〔agent/task〕`、pending 门闩、Esc 连带取消）。
- **task**：由 main 根据用户要求自行组织完整指令（目标/章号/方向/硬约束/交付）；系统仅加一句极简纪律前缀，不机械拼装模板。
- **写章选域**：协作单轮写章/改章 → **`body`**（task 须要求正文+【本轮拟写入】；单轮可落库）；**`drive` 闭环**（细纲→正文→采纳）仅 Goal/`/write` 多轮编排，单轮 spawn 不落库，协作下勿用 drive 写章。
- **落库判断**：`wait_agent`/`list_agents` 的 `has_pending=true` 即写库块已进卡片门闩；勿再反复 `db_query` 复查是否入库。
- **硬规则**：白名单 `worldbuild|outline|body|drive|character|shuangdian|polish|maintain|editor`；禁 main/递归；子轮深度锁 1（无 collab/goal/request_user_input）；默认 `fork_turns=none`；并发默认 3；Goal `executing|verifying` 时 spawn 拒绝；写库仍 pending 卡片；`[agent].max_tool_rounds` 默认 12（main 编排回合余量）。

### Goal（不可破）

- 入口：`/goal` = Assist（全部门闩用户卡片）；`/goal-auto` = Unattended（LLM 代确认，非静默 Auto）。确认档写入 `ThreadGoal.confirm`。
- 流程：`planning` → `executing`（派发域 Agent）→ 全勾后 `verifying` → complete / 重计划。**每次设目标新建 Goal**（清计划/运行时，不清世界库）。
- **派发隔离**：域 Agent 无总目标、空 transcript；指令仅本项 title/brief/章号。`get_goal`/`update_goal` **仅 narrative**。
- **打勾**：动作发生后对照项标题判断；黄灯可完成；禁仅凭绿灯/已有正文秒勾；not_done+retry ≤2；审计红灯/无总评硬覆盖 `done=false`。
- **写章默认 `drive.chapter`**（`/write <章号> [要求]` 同）：人手先效果澄清 → 细纲 → 审细纲（只建议，仅红改 ≤2）→ **整章一次正文**（`drive_prose`）→ 铁律预检 → `body_audit`(full) → 红则改正文（≤2）→ 采纳。`/goal-auto` **跳过澄清**。fallback 每章只排 `drive.chapter`（闭环已含审+采纳），不再强制 `body.audit`。`body.set_chapter` 仅用户明确自由写。
- **交付门闩**：拟写入未闭合/空响应/无拟写入/铁律自检失败，同项最多重试 2 次后暂停。拟写入含 `chapter_body` 但写库失败 → 禁止 `DriveStage::Done`。
- **审计红灯**：须文末 `总评：红灯|黄灯|绿灯`；红灯修补再审（默认 ≤2）；`minimal` 只修致命红、`strict` 红+黄同修；同一红项跨轮重复判 stalled 转用户；修补 **title/name 沿用原名**（禁「审计修补版」后缀）。Drive：**仅红灯**自动改稿，黄灯进采纳门闩；无人值守且仅文风红（`ai_smell`/`style_taboo`）用尽可默认采纳；`roster_cadence` 非文风、用尽不默认采纳。灯色解析失败视为未通过。
- **修订/仿写**：须 nudge∧commit 才就绪。Goal **不**排 extract/reverse。maintain delete/merge **不**经 Goal。`/resume` 恢复编排、**不覆盖 world.db**。
- 配置：`[goal]`；模板 `goal_*.jinja`；实现 `xujing-agent/src/goal/` + `xujing-core/src/goal.rs`。

### `/extract` 与 `/gc`（互斥边界）

| | `/extract` | `/gc` / `/global-crafts` |
|--|------------|--------------------------|
| 写哪 | 项目 `world.db`（crafts_* / reverse_*） | 本机 `global_crafts.db` |
| kind / domain | `writing_style`（默认）、`outline_master`/`vc`/`beats`、`character`、`shuangdian`、`custom` | `pe`/`co`/`wv`/`cc`/`sd`/`vo`/`ws`/`fh`/`pl`/`all` |
| 拒绝 | pe/co/wv/cc/sd/vo/fh/pl → 请改 `/gc`；`ws` 仍是项目文风 | — |
| reverse | 人手；既有 kind → `reverse_runs`/`reverse_payloads`（只读蓝本）；`custom` → `reverse_custom`；**不**写世界表 | — |
| resume | 无参只选**项目**最新未完成；全局 run 自动分流 `/gc` | 无参只选**全局**最新未完成 |
| 消费 | `craft_lookup` / 归属槽注入 | `global_crafts_list` / `global_crafts_get` |

切分：`--chapters` / `--chunks`（范围 N 或 A-B）；`/gc` 另有 `--chapter`/`--chunk` 互斥；`[extractor].window_tokens`（0=不切窗）；`[extractor].max_parallel`（默认 4，`/gc run all` 同箱并行域数上限）。`[extractor].dir` 须为项目内相对路径。UTF-8 失败回退 GBK。细则：`xujing-craft` + `templates/extractor_*`。**文风 `style_path`**：五选一主型（修辞密集/克制留白/节奏驱动/中国网文/混合）；`混合型` 仅无主型时用；合并后非法或全「混合」时按分段众数与 one_liner 回退纠正。

`/gc run all`：九类 pe→co→wv→cc→sd→vo→ws→fh→pl；默认 chunk、点名主角+4、强制不切窗、按箱对齐并行（`--sequential` 串行）；父 run 前缀 `all_`；失败保留 `run_id`；`/gc resume` 对未完成域走 `resume_run`，禁止整域 `run_full` 开新目录。旧八域 `all_` 完成账在列表/无参 resume 视为未完成（stage 显示 `incomplete`），续跑会补 `plot_loop` 槽并收口。单窗 LLM 失败记 `*_failed_units.json`。`wv|cc` 全书 merge 失败用累积 pool 确定性入库（不写空壳卡）；`fh|pl` 全书零信号跳过入库（不写空壳卡）。

### 写作与技法优先级

1. 项目根 `style_reference.txt`（硬加载·最高）
2. 项目 `reference/` 参考文档（世界观/设定/时间线等，支持 txt/md/html；仅注入目录清单，**按需 `reference_read` 读全文**；涉设定核对时硬约束，不凭空猜测）
3. 全局技法九类（生成侧优先 list→get 选型；本章首次 list **禁 `q`**、`limit=200`；get 单次可点名 1～8 张卡，选 **1 张主卡**定主 structure + 1~3 张辅卡取局部手法组合，禁机械拼装多套 structure；返回含各卡 `profile_json` 结构化参考，仅作结构/节奏参考，禁止照搬专名或原文）
   - **文风**：`style_reference.txt` > 全局 `writing_style` > 项目 `crafts_writing_styles`；body 自由写强制 list/get 主文风卡；**Drive 不消费全局 writing_style 卡**（靠 style_reference 注入），正文仍禁技法选型
   - **伏笔**：全局 `foreshadowing` 为可换皮节奏卡；outline 起草 `foreshadow_json` 前与 Drive 细纲强制；不落地项目 `/extract`
   - **剧情循环**：全局 `plot_loop` 为可换皮循环结构卡；outline 起草卷/章纲前与 Drive 细纲按需；不落地项目 `/extract`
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
| outline | 方向级纲领；O1 写开场 scene（地点/时间/初始处境/激励事件），第1章须落地该开场；O2/O3/O4 含剧情循环（螺旋上升）要素；O5 审计**仅用户主动**；不审未发生后续洞 |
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
/sessions /new /resume [id前缀] /fork [turn] /rewind /compact
/agent [main|worldbuild|outline|body|drive|maintain|character|shuangdian|editor|polish|lore]
/skip /worldbuild /outline [audit] /write [<章号> [要求]=Drive闭环|status|audit] /drive /maintain [audit] /editor [audit]
/goal|/goal-auto [<目标>|pause|resume|clear|status]
/extract [run|reverse|resume|back|runs]  /gc|/global-crafts [run|resume|runs]
/style-sample [期望|gen|save] /craft /usage /scene /character /model /history /save
```

- `/resume`：恢复 transcript + agent_thread + goal runtime；**不覆盖 world.db**（库回退用 `/rewind`）。若 drive 停在细纲/正文门闩态，resume 后自动重挂对应门闩卡（不自动续跑 Goal LLM）。
- Tab 补全来自 `CommandRegistry`（禁 TUI 硬编码指令名列表）。
- 确认 UI：统一可点击问答卡片（非打字 Yes/No）。

### CLI / 路径 / Web

```
xujing init | run | serve [--host|--port] | launcher | unlock | secrets set|clear | llm-check | exec [--gate auto|dsh] …
```

启动器关窗口会停网页服务（PID：`~/.xujing/serve.pid`）；「停止网页」可关后台。

```
项目/.xujing/{world.db,cli.lock,sessions/,snapshots/,compare_runs/,extractor_runs/}
项目/{extractor/,reference/,style_reference.txt}
~/.xujing/{llm.toml,global_crafts.db,credentials.enc,AGENTS.md,serve.pid}
仓库/{config/*_agent.json,templates/,web/,typecho/XujingCompare/}
```

Web API 权威：[`crates/xujing-web/src/routes/`](crates/xujing-web/src/routes/)。全局技法提取与 CLI `/gc` 同语义。模型对照台：独立横评、不写 chapters、快照在 `.xujing/compare_runs/`；生成侧可开只读 Tool Loop（`db_query` / `global_crafts_list` / `global_crafts_get`），审计路仍无工具。

正文配置（项目 `xujing.toml`）：`[writing] prev_chapters` / `inject_full_world_delta`；`[extractor] chunk_tokens` / `window_tokens` 等。写第 N 章时世界增量按章截断到开写前。

里程碑 M1–M5 及主 Agent 已完成；未实现能力以代码为准，不另维护仓外清单。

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
| craft 同构提取 | `paragraph_effect/`（已拆 tests）、`volume_outline`、`worldview`/`character_case`/`shuangdian`/`foreshadowing`/`plot_loop`/`reverse` |
| db | `repo/mod`、`migrate`、`body_repo`/`maintain_repo`/`outline_repo`/`global_crafts`/`crafts` |
| cli / agent / core | `complete`、`tui/editor`、`goal.rs`、`tool_loop`、`continue_loop`、`generation`、`launcher/` |
| web | `web/src/styles/app.css`、`GlobalCraftsPane.tsx` |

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
# 用户向命令见 README.md
```

---

## 6. 工作方式

1. 读本文件 → 做一小步 → 验证 → **打包安装通过** → 必要时更新本文件（行为变更另在 changelog 顶部加一行）→ 汇报。
2. 不确定先问；解释遵守 §2.10。
3. 一步一验；结束前必须按 §4 收尾，不得只编译不安装。

### 变更记录

行为变更只在 [docs/agent-changelog.md](docs/agent-changelog.md) **顶部加一行**；本文件只改被触及的不变量句，不在此维护长表。

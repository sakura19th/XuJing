# 虚静（xujing）— Agent 开发约束

> 每次改动前必读本文件；改动完成后检查是否需要同步更新。
> 本文件是**编码 Agent / 开发者**的约束文档，≠ 产品功能里的 `~/.xujing/AGENTS.md`。
> 细则以代码 / 模板 / 配置为 SSOT；历史流水见 [docs/agent-changelog.md](docs/agent-changelog.md)（非必读）。

| 字段 | 内容 |
|------|------|
| 产品名称 | 虚静 |
| 包名 / CLI | `xujing` |
| 依据 | [prd.md](prd.md) v0.4 |
| 当前阶段 | Worldbuild + Outline + Body + Drive + Polish + Character + Shuangdian + Maintain + Editor + Tool Loop + Goal + 全局技法库（只读 tool 可循环；写库仍 Phase2） |

---

## 1. 产品与命名

- 产品：CLI 优先的 AI 交互式小说引擎。
- 世界状态 **SSOT** = 项目 `world.db`（`.xujing/world.db`）。
- **全局技法库** = 本机 `~/.xujing/global_crafts.db`（跨项目；不进 world.db）：`paragraph_effect` / `chapter_outline` / `worldview` / `character_case` / `shuangdian` / `volume_outline`。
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
| `/model` | 只切 **default** profile；routing 钉死的用途不受影响 |
| Schema | 迁移权威见 [`crates/xujing-db/src/migrate.rs`](crates/xujing-db/src/migrate.rs)（当前至 v16，含 reverse 蓝本、章节修订、`plot_enrichment` 等） |
| 预留 stub | `AiAutoExtractAssembler`、`NoopMcpBridge`、`NoopCollaborationHub`、`NoopEvaluator` |

### Agent tools（`db_write` 注册但不暴露给模型）

| Agent | tools |
|-------|--------|
| narrative | `db_query` `craft_lookup` `generate_earth_names` `get_goal` `update_goal` |
| worldbuild | `db_query` `worldbuild_progress` `worldbuild_audit` `generate_earth_names` `global_crafts_list` `global_crafts_get` |
| outline | `db_query` `outline_progress` `outline_audit` `generate_earth_names` `global_crafts_list` `global_crafts_get` |
| body | `db_query` `writing_progress` `craft_lookup` `global_crafts_list` `global_crafts_get` `body_audit`（**无** goal 工具） |
| drive | 同 body + `drive_beats_audit` |
| maintain | `db_query` `maintain_audit` |
| character | `db_query` `craft_lookup` `generate_earth_names` `global_crafts_list` `global_crafts_get` |
| shuangdian | `db_query` `craft_lookup` `global_crafts_list` `global_crafts_get` |
| editor | `db_query` `editor_audit` `request_user_input` |
| polish | `craft_lookup` `global_crafts_list` `global_crafts_get` `polish_chapter` |

### Goal（不可破）

- 入口：`/goal` = Assist（全部门闩用户卡片）；`/goal-auto` = Unattended（LLM 代确认，非静默 Auto）。确认档写入 `ThreadGoal.confirm`。
- 流程：`planning`（主模型 checklist）→ `executing`（派发域 Agent）→ 全勾后 `verifying` → complete / 重计划。**每次设目标新建 Goal**（清计划/运行时，不清世界库）。
- **派发隔离**：域 Agent 无总目标、空 transcript；指令仅本项 title/brief/章号。`get_goal`/`update_goal` **仅 narrative**。
- **打勾**：动作发生后 Goal LLM 对照项标题判断；黄灯可完成；禁仅凭绿灯/已有正文秒勾；not_done+retry ≤2；审计红灯/无总评硬覆盖 `done=false`。
- **正文写项**：同轮不审计；写出即拟写入。`body.audit` **按章**就绪（`body_audited_chapters` + 按章 lights）。
- **交付门闩**：拟写入未闭合/空响应/无拟写入/铁律自检失败，同项最多重试 2 次后暂停。
- **审计红灯闭环**：ForceAudit 须文末 `总评：红灯|黄灯|绿灯`；红灯 → 域 Agent 修补写库 → 再 ForceAudit（`max_audit_fix_rounds`，默认 2）。`audit_mode`：`minimal` 只修致命红；`strict` 红+黄同修。修补轮定点改句、禁整章换皮。Unattended 修补写回直接入库再复审。用尽仍红默认暂停；`auto_accept_audit_exhaust` 或 Unattended+仅文风红可采纳。
- **修订/仿写**：须 nudge∧commit 才就绪；禁交付线/已有正文秒勾；重写计划禁先审旧稿。Goal **不**排 extract/reverse。
- maintain delete/merge **不**经 Goal。落盘：`ThreadGoal` + `runtime` 进 SessionMeta；`/resume` 恢复编排、**不覆盖 world.db**。
- 配置：`[goal]`；模板 `goal_*.jinja`；细节在 `xujing-agent/src/goal/` + `xujing-core/src/goal.rs`。

### `/extract` 与 `/gc`（互斥边界）

| | `/extract` | `/gc` / `/global-crafts` |
|--|------------|--------------------------|
| 写哪 | 项目 `world.db`（crafts_* / reverse_*） | 本机 `global_crafts.db` |
| kind / domain | `writing_style`（默认）、`outline_master`/`vc`/`beats`、`character`、`shuangdian`、`custom` | `pe`/`co`/`wv`/`cc`/`sd`/`vo` |
| 拒绝 | pe/co/wv/cc/sd/vo → 请改 `/gc` | — |
| reverse | 人手；既有 kind → `reverse_runs`/`reverse_payloads`（只读蓝本）；`custom` → `reverse_custom`；**不**写世界表 | — |
| resume | 无参只选**项目**最新未完成；全局 run 自动分流 `/gc` | 无参只选**全局**最新未完成 |
| 消费 | `craft_lookup` / 归属槽注入 | `global_crafts_list` / `global_crafts_get` |

切分：`--chapters` / `--chunks`（范围 N 或 A-B）；`/gc` 另有 `--chapter`/`--chunk` 互斥；`[extractor].window_tokens`（0=不切窗）。UTF-8 失败回退 GBK。细则：`xujing-craft` + `templates/extractor_*`。

### 写作与技法优先级

1. 项目根 `style_reference.txt`（硬加载·最高）
2. 全局技法五类（生成侧优先 list→get 选型；本章首次 list **禁 `q`**、`limit=100`）
3. 项目 `crafts_*`（辅助）
4. 内置中国网文默认（`config/default_cn_web_novel_style.txt`）

- **抗 AI**：body/drive **不**注入完整 `body_deai`；靠 `body_audit` + B4/Goal 定点修；polish 保留兜底。规则：`config/body_deai_rules.json` + `templates/body_deai.jinja`。
- 浅白 / 读者解释：`plain_reader_level.jinja` / `reader_explain.jinja`（独立硬约束）。
- 技法自检：消费技法 Agent 可见旁白须以 `【技法】…【技法结束】` 开头（`craft_self_check.jinja`）。
- 归属 Agent 注入完整 `profile_json`；跨线程仅 `prompt_block`。逆向蓝本**不**被动注入，按需 `db_query scope=reverse`。
- **拟写入**：仅完整 `【本轮拟写入】…【拟写入结束】` 产生 pending；字段名须字母/`_` 开头。

### 各 Agent 一句话

| 线程 | 要点 |
|------|------|
| worldbuild | 开书 8 必做维；简卡；清单见 `worldbuild_checklist.json` |
| outline | 方向级纲领；O5 审计**仅用户主动**；不审未发生后续洞 |
| body | 正文主导；B2 title+正文 → audit → 拟写入；Goal 写项跳过同轮 audit |
| drive | 细纲门闩→正文门闩→采纳；草稿在 SessionMeta |
| polish | 抗AI > style_ref > 技法；默认真微调；可结构大改；仅 `chapter_body` |
| character | 完整卡+关系；worldbuild 仅 L1 简卡 |
| shuangdian | 卷/章爽点节点 S0–S4 |
| maintain | 体检+audit+update/delete/merge；删前快照 |
| editor | 手动审定→草案→汇总卡片→统一拟写入；≠ Goal |

审计 tool：`*_audit` 嵌套 LLM；`strict`（零通融+自拟五维）/ `minimal`（仅致命红）；文末强制总评灯色。直调：`/write|outline|worldbuild|maintain|editor audit`。

### Slash 索引

```
/help /status /mode
/sessions /resume [id前缀] /fork [turn] /rewind /compact
/agent [main|worldbuild|outline|body|drive|maintain|character|shuangdian|editor|polish|lore]
/skip /worldbuild /outline [audit] /write [章号|audit] /drive /maintain [audit] /editor [audit]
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
项目/{extractor/,style_reference.txt}
~/.xujing/{llm.toml,global_crafts.db,credentials.enc,AGENTS.md}
仓库/{config/*_agent.json,templates/,web/}
```

Web API 权威：[`crates/xujing-web/src/routes/`](crates/xujing-web/src/routes/)。全局技法提取与 CLI `/gc` 同语义。模型对照台：独立横评、不写 chapters、快照在 `.xujing/compare_runs/`。

正文配置（项目 `xujing.toml`）：`[writing] prev_chapters` / `inject_full_world_delta`；`[extractor] chunk_tokens` / `window_tokens` 等。写第 N 章时世界增量按章截断到开写前。

里程碑 M1–M5 及主 Agent 已完成；明确不做见 [`待深化项.md`](待深化项.md)。

---

## 4. 代码规范

- Edition 2021；库 `thiserror`、二进制 `anyhow`；`cargo test --workspace` 须绿。
- **安装**：优先仓库根 `install.bat`。禁止默认裸 `cargo install`（易刷 crates.io 超时）；必要时加 `--offline`。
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
| cli / core | `complete` ~1080、`tui/editor` ~1069、`goal.rs` ~1057、`main`/`tool_loop`/`render` 等 |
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
| 2026-08-06 | **`/gc vo` 卷纲全局技法**：domain=volume_outline 六类卡；仿 shuangdian 管线（装箱/切窗/pool 增量归并/分批同族并卡 6-10 张）；profile 采情绪模块卡字段；同步卷纲相关提示词（outline_system/shuangdian_system/goal_nudge_outline/extractor_outline_volume_chapter） |
| 2026-08-05 | **精简 agent.md**：否决项+不变量+权威源指针；§8 历史流水迁至 `docs/agent-changelog.md`；补 ≥800 热点指针 |
| 2026-08-04 | 大文件硬顶 1500 + TUI/Goal 再拆；Goal 审计全文落盘 |
| 2026-08-04 | 大文件按逻辑拆分（repo/tui/routes/craft/goal…）；workspace 测试全绿 |
| 2026-08-04 | Goal 审计死锁全面修复（minimal/铁律自检/定点修补/style-only 采纳等） |
| 2026-08-03 | 文风优先级与抗AI：生成侧去完整 deai；全局技法升为首要写作参考 |

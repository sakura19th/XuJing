# agent.md 变更日志（历史流水）

> **非每次必读。** 编码约束以仓库根 [agent.md](../agent.md) 为准；本文件只保留演进记录，避免拖慢 Agent 上下文。
>
> 新行为变更：先改 `agent.md` 不变量，再在本表顶部追加一行。


| 日期 | 变更 |
|------|------|
| 2026-09-04 | **TypeScript 主路径**：Node 22 + pnpm monorepo（`packages/*`）；Web 为主要 UI；Agent 5（director/setting/outline/writer/curator）；拟写入改 tool call；单进程 WriteQueue；secrets（credentials.enc 兼容）+ `/api/secrets`；approve→`commitProposal`；compare stub；DSH 改 HTTP；`crates/` 标注 legacy 不删 |
| 2026-08-26 | **审查修补（未提交集·二）**：交互 `/resume` 与无头 DSH 共用 `maybe_restore_drive_gate` 重挂 Drive 门闩；手动 `/drive` 同章门闩态且 brief 变化弹「继续门闩/重开闭环」；Goal 重派文案区分重挂 vs 新开；`drive_beats_gen` 改 `plot_loop` 按需 list；merge 模板 variant 对齐解析器 + `source_refs` 数组兼容；`fh|pl` 空池跳过入库；确定性 merge 字符串取更长；`/gc runs` 待补域显示 `incomplete`；无头超时文案用实际墙钟秒数 |
| 2026-08-24 | **编译警告清理**：去掉未用 `persist_pending` / 技法流式拆分包装 / `CollabSpawnContext.project_root`；粘贴爆发 flush 超时与 `recommended_*_flush_delay` 对齐；`unused_mut` 两处 |
| 2026-08-24 | **审查修补（未提交集）**：旧八域 `all_` 完成账在列表/无参 `/gc resume` 视为未完成（generic `Done` 不再挡住补跑 `plot_loop`）；`plot_loop` merge 截流对平铺 delta 生效、空 `source_refs` 补注入、`notes` 字符串/数组按行并集（含 profile 来源行与跨书 commit）；无头循环对 AuditBeats/AuditProse **无论是否已审计**都重挂门闩；DSH 单卡超时文案 600s→3600s；outline 必检补剧情循环按需 |
| 2026-08-24 | **DSH 门闩断点恢复加固**：单卡等待超时 600s→3600s（DSH 轮询间隔 ≥1 分钟+人工确认常挤爆 600s，导致「卡已落盘未及作答」暂停 Goal）；`gate_id` 加进程 PID（同 session 被 exec 进程先后 resume 时防 seq 撞 id 串答案）；无头循环对 stage 停在 AuditBeats/AuditProse 的 drive 重挂对应门闩卡（含尚未审计的「稿已就绪」），`begin_drive_chapter` 对「等门闩」态 drive 保留草稿重挂卡而非重置重跑。审查修复：重挂须章号一致才挂回（旧章残留 runtime 不得吞掉新章计划项，防错章采纳入库）；`drive_system.jinja` 自检行点名域补 `pl` |
| 2026-08-23 | **全局技法第 9 域 `plot_loop`（剧情循环技法）**：新增 `CraftExtractKind::PlotLoop` + `DOMAIN_PLOT_LOOP` + `PlotLoopExtractor`（镜像 foreshadowing：task→chunk→merge→merge_delta + convert）+ 4 个 `extractor_plot_loop_*.jinja`；`/gc run all` 变九域（`…→fh→pl`）、单域 `/gc run pl`、Web 提取/浏览、CLI 补全与断点续跑全链路接通；outline/drive 细纲 gen 增消费 `plot_loop`。旧八域 `all_` checkpoint 续跑会补 `plot_loop` 槽并收口；跨书提交 notes 按行并集。workspace 版本 0.1.2→0.1.3 |
| 2026-08-23 | **init 幂等防数据破坏**：对已含 `.xujing/world.db` 的目录重复 `xujing init` 幂等短路。原行为会无条件用默认配置覆盖 `xujing.toml`、`projects` 表新插一行并改写 `.xujing/project_id`，首个项目名下数据全部孤立——dsh 插件 `xujing_init` 把该路径暴露给模型后风险放大（误判「无项目」即在活项目上触发）。补防回归单测（toml 不重置、projects 不新增） |
| 2026-08-23 | **dsh 插件冷启动引导工具**：新增 `xujing_init`（新建项目目录 + `.xujing/world.db` + `xujing.toml` + 占位文件，幂等）/ `xujing_llm_check`（用全局 `~/.xujing/llm.toml` default profile 验证端点连通，发真实网络请求）/ `xujing_unlock`（崩溃残留锁卡死 `xujing_exec` 时强制清除 `.xujing/cli.lock`）；系统提示词同步「无项目先 init → 长跑前 llm-check → 锁卡死 unlock」引导；README 工具表/注释头补全。审查修复：新工具 workdir 在目标目录不存在时省略（防 shell 在 CLI 建目录前拒绝执行）；llm_check 描述改指全局 llm.toml（项目内 [llm] 已迁移） |
| 2026-08-22 | **剧情循环要素（螺旋上升）**：新增 `templates/plot_loop.jinja`（循环单元「抛噱头→蓄势→破局→兑现→抛下一噱头」+ 螺旋上升禁原地打转 + 噱头翻新 + 看点翻新 + 失得配平 + 收口续接），`outline_system.jinja`（include + O2 总纲循环链条 / O3 卷纲按循环单元分阶段 / O4 章纲标循环位置）与 `shuangdian_system.jinja`（include + S2 节点按循环单元落位、禁同类型连刷）接入；`outline_audit_checklist.json` 补一条黄灯项识别「原地打转」。workspace 版本 0.1.1→0.1.2 触发资源重解压 |
| 2026-08-22 | **TUI 生成单行状态**：`UiMode::Generating`/`Auditing` 下阶段/工具/思维链动效合并为一条 `Thinking` 状态行原地刷新（不进主聊 `ExtractPreview` 墙）；`CollabPhase`/`ToolSummary` 生成中不叠行；正文按本轮 `User` 后单块 `Narrative` 流式拼接；审计等待与进度流协调；`/extract` 多行预览不变。审查修复：回合边界兼容 Goal 续跑轮（无 User 行，以「Goal · 」标记行兜底，防旧叙事被吞/误拼）；正文流式开始后 tick 不再重建状态行（防插到正文下方闪烁）；紧凑单行仅限 TUI——无头 exec 按行增量打印，保持 `Tool` 摘要行与多行预览不被原地刷新吞掉 |
| 2026-08-22 | **TUI 回合列表命中对齐**：预览按显示列宽截断（禁 CJK 折行错位）；绘制时写 `visible_hits` 映射屏幕行→回合，悬停/点击与视觉一致；审查修复：宽屏侧栏强制收起浮层防键盘劫持、浮层仅 Idle 抢键（生成中 Esc/Enter 与选择器语义不受影响）、终态清理 Thinking 动效行（含 Esc 中断路径）、动效帧交由 100ms tick 推进、清死代码 |
| 2026-08-22 | **TUI 回合跳转与三分色**：左侧「回合」列表悬停缩略（你/虚静）、点击滚到该轮；主聊块级 `▌ 你`/`▌ 虚静` 分色；思维链正文只在右侧栏（主聊仅 `Thinking` 状态行）；PgUp/PgDn 还给主聊 |
| 2026-08-20 | **文风 `style_path` 纠偏**：提取模板禁止管道枚举串、收紧「混合型」；合并后按分段众数/`one_liner` 回退，避免全局文风卡全标混合型 |
| 2026-08-20 | **对照台只读 tool**：网页模型对照生成侧可调用 `db_query` / `global_crafts_list` / `global_crafts_get` 查阅世界库与全局技法（域 Agent 默认开、自由模式默认关）；仍不写库、不拟写入、不跑审计 tool；横评审计路无工具 |
| 2026-08-18 | **启动器网页启停**：`launcher/` 拆出 `serve.rs`；PID 落 `~/.xujing/serve.pid`；「网页查看」先停旧再开；独立「停止网页」；关窗口走 `on_exit`/`Drop` 停服务 |
| 2026-08-18 | **审阅修补**：Web `outline_*` 只读（删/改走 CLI）；启动器 port 仅 u16；`extractor.dir` 项目内相对路径；`/gc run all` 复用正文 excerpt+catalog/checkpoint 缓存；migrate v20 热表索引；物品状态一次 JOIN；拆 `paragraph_effect/`；删死代码 extract_legacy outline/body、`NovelImport`、`api.lock`；精简 agent.md || 2026-08-17 | **Agent↔全局技法对齐**：`run_turn` 用有效 tool 渲染 `tools_guidance`+`enabled_tools`；Drive 非 GenBeats 禁强制 list；改稿/正文 nudge 与白名单同步；必检 domain 收窄；fallback tools 与 JSON 对齐；agent.md 补 Clarify 与 domain 消费表 |
| 2026-08-17 | **`/gc all` run_meta 防污染**：按箱 ephemeral `unit_indices` 不落盘；`gc_all_prefix_cache` 时 `apply_to_input` 不恢复；有 `*_failed_units` 时 `record_ok` 不标 Done |
| 2026-08-17 | **`/gc run all` 前缀缓存 + 按箱对齐**：分析轮三 message（共享正文前缀+域任务后缀）；强制不切窗；外层按装箱循环、同箱最多 `max_parallel` 路；单域提示词顺序不变；`unit_indices`/`gc_all_defer_finalize`/`merge_failed_unit_labels` 支撑调度 |
| 2026-08-17 | **`/gc` 八域对齐 worldview**：`unit_indices` 过滤；`gc_all_prefix_cache` 分析轮三 message；`gc_all_defer_finalize` 跳过全书 merge/入库（`GcRunMeta` 不加这两字段） |
| 2026-08-17 | **`/gc resume` 补跑解析失败单元**：八域 `*_failed_units.json` 非空时，即便域已 Done 仍 `resume_run` 整单元重跑；空名单才跳过；wsg 先清对应 partials |
| 2026-08-17 | **`/gc run all` 打包落盘 + 单元级续跑**：八域产物嵌套 `all_*/pe|co|wv|…/`；失败保留 `run_id`；`/gc resume` 对未完成域调 `resume_run`（不整域 `run_full` 开新目录）；兼容旧平级 `wv_*`；`/gc runs` 对 `all_*` 显示各域状态 |
| 2026-08-17 | **全库审阅修补**：Web/CLI 提取路径纯文件名防穿越；Markdown DOMPurify；session/compare id 校验；非 loopback serve 警告；成组删除按拍死代码（`drive_shot_audit`/shot 模板/`scope=stitch`）；Jinja 进程缓存、角色状态一次查+v19 索引、`global_crafts_get` cache-first、lore 标题不读 content、`/gc` commit 串行、Web 技法列表 catalog+debounce；README/agent.md 精简（Schema v19） |
| 2026-08-17 | **`/gc` 并行预览与切窗韧性**：TUI 思维链按域分侧栏（`extract_progress_domain_key` 跳过「思维链」前缀、他域 ReasoningDelta 不抢 focus）；pe/co/ws 单窗 LLM 失败记 `pe_/co_/wsg_failed_units.json` 保留已成功窗；pe/co 续跑仍过滤 `unit_indices`；Web 全量 `chapters_analyzed` 取域 `units` 最大值；提取进度拆到 `tui/extract_preview.rs` |
| 2026-08-17 | **发布 CI**：`.github/workflows/package.yml` 打 Windows exe zip + macOS arm64/x64；手动或 `v*` 标签发 Release；`package-mac.sh` 支持 `TARGET=` |
| 2026-08-17 | **`/gc` 统一世界观切窗 + all 真并行**：`analysis_windows` 为 pe/co/ws 与 wv 族共用；去掉 pe/co 优例 scout；`/gc run all` 默认并行（`--sequential` 顺序），permit 进 spawn 内，进度按域分路不打断 |
| 2026-08-16 | **`/gc run all` 全量提取**：八类；默认 chunk；点名主角+4；父 run `all_` 在原目录续跑；部分失败不标 done；Web「提取全部」 |
| 2026-08-16 | **`/gc` 八类**：新增 `writing_style`（`wsg_`）与 `foreshadowing`（`fh_`）；`/extract ws` 仍项目文风，`/extract fh` 导向 `/gc` |
| 2026-08-16 | **喜剧基调防压迫**：题材 `xiju` 种子；技法 list `tone_fit`+沉底 mismatch、零 match 可跳过；大纲/Drive/Goal/conflict_seed 喜剧分叉 |
| 2026-08-16 | **Drive 回归整章一次生成（取消按拍）**：删 `tui/drive/shot.rs` 拍循环编排（GenShot/镜级 `drive_shot_audit`/拼接/`body_audit scope=stitch`）；正文改为整章一次生成（新增 `render_drive_prose_gen` + `drive_prose_gen.jinja`）→ 铁律预检 → `body_audit`(full) 整章审 → 正文门闩；`prose.rs` 增 `start_drive_prose_gen`/`start_drive_prose_audit`，`DriveRuntime.allowed_tools` 去掉拍循环分支。**dsh 门闩卡注入审计灯色**：`headless.rs` 在卡片 `context.summary` 追加 `drive_gate_context_summary`（stage/字数/审计总评/定点）；插件 skill/index/README 同步「红改黄收、不追黄灯」 |
| 2026-08-16 | **无头门闩 dsh 模式（DSH 代替人类点卡片）**：`xujing exec` 新增 `--gate auto|dsh`；dsh 下 `/goal` 保持 Assist，写库/计划/验收/Drive 每张门闩卡片落盘 `.xujing/gate.json` 并轮询 `.xujing/gate.answer.json`（新增 `crates/xujing-cli/src/gate_sink.rs`：`GateMode`/`GateSink::await_answer`/`response_from_answers`），DSH 经 dsh-plugin `xujing_gate_read/answer/wait` 逐张作答后继续，杜绝 `/goal-auto` 内部 LLM 代确认；`auto` 保留原无人值守行为。`UserInputPurpose::kind_label` 映射 15 类门闩；`headless::run` 循环解析 `AwaitingUserInput`，`gen_pump::NeedUserInput` 在 dsh 下走邮箱。dsh-plugin 增后台 `ctx.shell.start` 进程（`activeJobs` 注册表）+ `xujing_exec.gate` 参数 + 三工具，skill/index/README 同步 |
| 2026-08-14 | **开场归大纲**：建设定清单删 `opening_scene`、worldbuild 禁写 scene；outline 可写 scene；O1 定开场（地点/时间/初始处境/激励事件）并入库，第1章须落地；大纲清单/审计补 `opening_scene` |
| 2026-08-14 | **压清单腔 + 锁字脏项**：细纲 `beat_temperature`（半数拍无对照/内心/反常则红）；拍 gen 禁报号连排、禁逐字复贴上拍末句；镜级 `shot_list_cadence` + stitch `roster_cadence` 红灯（非文风、用尽不默认采纳）；`extract_lock_terms` 遇【细纲结束】停块 |
| 2026-08-14 | **未发生腔 + 镜级降误红 + 严贴文风**：禁填充式「谁没有做什么」；拍 gen 近端注入 style_reference 摘录；`shot_ai_smell` 改黄灯；`shot_style_taboo` 正向贴合；铁律扫描跳过「是不是」/金句；拼接 title 只取细纲 |
| 2026-08-14 | **Drive 一拍一镜**：按拍 gen + drive_shot_audit + stitch body_audit；DriveRuntime shot_*；拆分 tui/drive/ 与 agent/drive/ |
| 2026-08-13 | **协作写章落库修复**：协作单轮写章默认 `body`（可出拟写入）；`drive` 闭环仅 Goal 多轮；main 靠 `has_pending` 判落库勿复查库；`max_tool_rounds` 默认 8→12 |
| 2026-08-13 | **Main 强制委派**：narrative 禁止亲自写正文/【本轮拟写入】；创作一律 spawn；task 由 main 自行组织完整指令，系统仅极简纪律前缀（去 goal_item_task 拼装）；`narrative_agent.json` 去失效 `output_handler` |
| 2026-08-12 | **Main 协作委派（Codex spawn+wait）**：`CollabRuntime`/`CollabTask` 入 SessionMeta；narrative 工具 `spawn_agent`/`wait_agent`/`list_agents`+`request_user_input`；Tool Loop collab 回调；CLI `tui/collab.rs` 异步子轮+mailbox+流式前缀+pending 门闩；Goal executing 互斥；子线程深度锁 1 |
| 2026-08-11 | **世界观 vs 大纲切分**：建设定只限定设定、不产出剧情。`opening_scene` 从必做 8 维降为可选（`config/worldbuild_checklist.json` + `checklist.rs` 内置默认 `required:false`，progress 动态显示 7 必做）；`worldbuild_system` 新增切分硬约束、P1/P2/铰链/合格卡收紧（激励事件/分章/视角禁忌/对手误读/节奏/案件顺序归 outline 域）、必做数措辞去写死；`worldbuild_audit` 加「剧情不属建设定审计范围」；`outline_system` O0 交接去「开场」并注明开场场景由大纲自建；`goal_nudge_worldbuild` 补切分说明；checklist 测试 (8,8)→(7,7)；agent.md 同步 |
| 2026-08-10 | **大纲提示词·网文读者服务**：对照台 `model_compare_agent_user` 新增「网文读者服务」条件块（仅创作域 outline/drive/narrative/shuangdian/character/worldbuild：失得配平、爽点≥5且类型多元、每章情绪弧≥2次升降、反派输得起）+10 项必填输出结构清单（基本信息/主旨/冲突/阶段目标/结构骨架/爽点布局/每章情绪弧/伏笔/人物/硬锁自检）+禁降级措辞；`outline_system` 工作方式增网文读者服务硬约束、O3 卷纲「爽点布局+失得配平」必做、O4 章纲 `emotion_arc`/`ending_hook`/`shuangdian` 由可选改必填（情绪弧≥2次升降、钩子须具体可感知）、硬规则 13 由「爽点可选」改「爽点必含」；`goal_nudge_outline` 明确五要素（title/core_event/emotion_arc/shuangdian/ending_hook）+失得配平一句；`agent_compare.rs` 增条件注入单测（outline 注入/ maintain 不注入） |
| 2026-08-10 | **全局技法多卡组合**：drive 细纲/正文与 outline 章纲/卷纲技法选型由「每场景选定 1 个 structure」放开为「**1 张主卡** structure 作主骨架 + 1~3 张辅卡取局部手法（开场/收尾/某 beat/节奏密度）」；工具描述与工具指引同步（`global_crafts_get` 一次点名 1~8 张、禁机械拼装多套 structure 成四不像）；【技法】自检块区分主卡/辅卡并给一句组合依据；改 `drive_system`/`drive_beats_gen`/`outline_system`/`goal_nudge_outline`/`craft_self_check` 模板与 `agent.md` 优先级条目 |
| 2026-08-09 | **XujingCompare 后台删除单个候选**：编辑面板每个候选标题右侧新增「删除候选」（候选数 >1 才显示），`do=delete_candidate&cand=index` 立即从快照移除并同步剔除 `ranking`、被删最佳时清空 `best_index`、清理该候选读者投票（`Votes::deleteCandidate` 从汇总与各 ballot scores 移除），完成后重定向回编辑页 |
| 2026-08-09 | **XujingCompare 投票文件打开失败**：`Votes::openVoteFile` 强化 `data/votes` 建目录(775/777)、先 `file_put_contents` 再 `fopen c+/r+/a+`、flock 不可用时降级；错误提示含权限指引；启用插件时写 `.htaccess` 禁直链 |
| 2026-08-09 | **XujingCompare 投票 200 非 JSON 修复**：根因是 Typecho `Security::protect()` 校验失败会 `goBack()` 跳回文章 HTML（HTTP 200），且错误 `_` 会覆盖 URL token；公开投票改插件 HMAC `token`（`Votes::makeVoteToken/verifyVoteToken`，日滚+secret），不再调用 protect；`jsonOut` 清输出缓冲；前端容错抠 JSON |
| 2026-08-09 | **XujingCompare 吸顶条对齐默认头**：stickbar 复用 `pane-head` 结构（左序号+模型名+最佳，右读者均分/AI 分+收起），token/暗色与卡片一致；投票后同步刷新吸顶均分 |
| 2026-08-09 | **XujingCompare 吸顶+投票修复**：展开正文改 JS `position:fixed` 共享 stickbar（对齐卡片宽，头滚出后显示序号+模型名+收起；同时仅一 pane 阅读态）；去掉 CSS sticky 与阅读态藏分/硬编码背景，折叠/展开头样式统一；投票 CSRF 失败 `protectJson` 返 JSON、POST body 附 `_` token、前端 `text→JSON` 容错（403/404 明确提示，不再笼统「网络错误」） |
| 2026-08-09 | **XujingCompare 读者投票**：匿名 Cookie+IP 指纹对候选打 0.0–10.0 总分；`data/votes/{id}.json` 与快照分离；前台大号读者均分+票数辅文+滑条投票/改分；工具栏「原文序/读者均分」排序；公开 `do=vote|votes`（CSRF）；管理员 `clear_votes`、删快照同步清票；短代码 `vote="0"` / 全局 `enable_vote` |
| 2026-08-09 | **XujingCompare 体验增强**：前台展示完整 system+user 发送内容；默认按候选 index 排序（不按 AI ranking/score）；卡片主标题用真实 model（profile 副标签）；默认单列竖排+紧凑间距；工具栏 A±/明暗（localStorage）；后台导入支持「增量合并到已有」追加 candidates（`Plugin::mergeSnapshots`） |
| 2026-08-09 | **XujingCompare 前台现代审美重做**：重写 `assets/compare.css`（暗/亮 token、圆角阴影、最佳琥珀金高亮、维度进度条、优缺点绿/橙标签、正文 max-height+渐隐）；`Plugin.php` renderRun 结构调整为名次圆标+overall 大分+维度条+标签+正文拆段，长文用 CSS checkbox「展开全文」无 JS；桌面最多 3 列优先可读；CSS 带 mtime 缓存戳 |
| 2026-08-09 | **XujingCompare 列表重复与 id 可见性修复**：后台列表曾把导入自动生成的原始备份 `data/{id}.original.json` 也当作快照列出（glob `*.json` 匹配到备份，出现「两个一模一样的表」）；`listRuns()` 现跳过 `.original` 结尾文件；列表新增「快照 id」列（等宽小字 + 正文短代码提示），供复制 id 写入 `[xujing-compare id=…]` |
| 2026-08-09 | **XujingCompare 正文短代码不渲染修复**：根因是 `contentEx` 钩子 handle 名不匹配——注册端 `factory('Widget_Base_Contents')` 未经 `__TYPECHO_CLASS_ALIASES__` 反向映射，而触发端 `Contents::pluginHandle()`（`factory(static::class)` = `'\Widget\Base\Contents'`）经反向映射成 `Widget_Abstract_Contents`，两个 key 不同 → 钩子静默失效、短代码原样输出；改为注册 `factory('\Widget\Base\Contents')`（与触发端字符串完全一致，1.2.0/1.3.0 的 ALIASES 均含 `'Widget_Abstract_Contents' => '\Widget\Base\Contents'`，两代都命中；无 ALIASES 时两端 `nativeClassName` 也一致）。Typecho 将插件回调序列化存库，故覆盖文件后须**停用再启用**插件才能让新 handle 生效 |
| 2026-08-09 | **XujingCompare 导入 404 修复**：后台 action 从已移除的 `admin/action.php?action=…` 改为 Typecho 1.2+ 路由 `index.php/action/xujing-compare-action`（`Router::url('do')` + `Widget\Security::getTokenUrl` 附 CSRF token；`Action::action()` 补 `protect()` 校验），`Panel.php` / `EditPanel.php` 保存表单与还原链接同步更新；正文渲染经 `Widget_Base_Contents::contentEx` 钩子，短代码 `[xujing-compare id="…"]` 可直接写入文章正文 |
| 2026-08-09 | **Drive 写章闭环五类问题修复**：①锁字契约——细纲模板加 `lock_terms:` 块约定，`DriveRuntime.lock_terms` 运行时抽取（`extract_lock_terms`，无块回退抓「」短语），正文 gen/revise/audit_revise 模板注入【锁字】块（`render_drive_prose_*` 增 lock_terms 参数）；②`body_audit` 增 `beats_ref` 参数（细纲原文截断 4000 并入 ctx，模板增对照块，第 17 条以 beats_ref 为准逐条核锁字原字兑现、近义改写红灯），drive 正文审计轮 nudge 传细纲原文；③已写章幂等——planner `execute_item` DriveChapter 分支：章已有正文且非修订/非强执行 → `MarkItemDone` 跳过，手动 `/drive` 对已有正文章弹 `WaitingRewriteConfirm` 重写确认门闩（`yes_no_request` + `DriveRewriteConfirm` purpose）；④细纲结构门闩——`validate_beats_draft`（【细纲】块+编号 beats+`ending_hook` 行），GenBeats/ReviseBeats 输出无效直接另开改稿轮（`start_drive_beats_audit_revise` 增 hint 参数），AuditBeats 审计非红但结构无效也强制改稿，`drive_beats_audit_revise.jinja` 补「输出非完整【细纲】块将判无效重试」；⑤`ReviseBeats.allowed_tools` 收敛为仅 `db_query`（禁技法选型）+ 测试 `revise_beats_no_global_crafts`；agent.md Drive 段同步 |
| 2026-08-06 | **`/gc vo` 卷纲全局技法**：domain=volume_outline（全局六类）；仿爽点管线——token 装箱 3-6 万、`soft_windows` 切窗、增量 LLM 归并入 pool（失败确定性按 `_key` 合并）、全书分批同族并卡 6-10 张；chunk 模板先判框架（升级流/复仇线/日常单元/多线/蜕变成长）+ 卷首钩/卷尾埋线/卷末兑现功能位链；merge 模板写死 8 家族收敛方向，`profile_json` 采情绪模块卡字段（family/reader_need/trigger/setup/delay/release/aftermath/replacable/uncopyable/genres/risk/do/dont/taboos）；新增 `VolumeOutlineExtractor`（run 前缀 `vo_`、pool 落盘 `volume_outline_pool.json`）+ 三模板 + CLI `/gc run vo|卷纲|卷纲技法` 与 resume；生成侧同步：`global_crafts_list/get` 声明六类、outline_system 技法选型加卷结构→volume_outline、O3 卷纲补卷首钩/卷尾埋线/卷末兑现落点、shuangdian_system S2 参考 `shuangdian_placement`、goal_nudge_outline 起草前先 list volume_outline、extractor_outline_volume_chapter chunk/merge 补框架识别与钩线维度 |
| 2026-08-06 | **人物案例合并失败不再空壳入库**：`merge_book`/`merge_into_pool` 改 `stream_json_object_with_retry`+effects/characters 非空校验（对齐 sd）；失败时用 `character_case_pool` 确定性写 profile/variant（`character_case_effect_from_pool`，注入「全书 LLM 合并失败」降级 notes）；example `gc_cc_pool_commit`（`--purge` 可清旧空壳）从 pool 修库；TUI/Web 收尾检测降级卡并追加警告 |
| 2026-08-05 | **Drive 审计与改稿分轮**：审计轮只调 audit tool 出建议（禁同轮改稿、不覆盖草稿）；红/黄后另开改稿轮（细纲=`drive`，正文=`drive_prose`+`drive_prose_audit_revise`）；每域最多 2 轮自动改 |
| 2026-08-05 | **Drive 正文模型可独立**：routing 增 `drive_prose`（空=跟 drive 再 default）；`GenProse`/`ReviseProse` 用该 provider+采样覆盖；细纲/审计/采纳仍 `drive` |
| 2026-08-05 | **世界观合并失败不再空壳入库**：`merge_book` 改 `stream_json_object_with_retry`+effects 校验；失败时用 `worldview_pool` 确定性写 profile/variant（`worldview_effect_from_pool`）；example `gc_wv_pool_commit` 可从 pool 修库 |
| 2026-08-05 | **抗AI审计与灯色解析修复**：checklist 章首裸时间/章末升华从 `chapter_continuity` 挪到 `ai_smell`；`light.rs` 去裸「红灯」匹配、段边界截断总评、`audit_report_light` 取最后总评；`scan_iron_violations` 比喻改五段窗口；polish/`NarrativeAgent` 读项目 `body_deai` |
| 2026-08-05 | 写作规范并入 OpenFic：章首/章末/标题/节拍短规则进 body/drive；deslop 禁词与正向原则扩 `body_deai_rules`；audit checklist 对齐；polish「改最少」；仍无 Skill 子系统 |
| 2026-08-05 | **精简 agent.md**：从全量手册+历史流水收成「否决项+不变量+权威源指针」；§8 全文迁至本文件；补 ≥800 大文件热点指针；目标约 220–280 行 |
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

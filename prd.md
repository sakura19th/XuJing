# 虚静 PRD

> 「陶钧文思，贵在虚静。」—— 刘勰《文心雕龙·神思》
>
> **本文是 2026-07-15 产品愿景稿，不是实现 SSOT。** 当前行为以 [README.md](README.md) 与 [agent.md](agent.md) 为准。历史上的 `/import` / `NovelImport` 已落地为 `/extract`（项目库）与 `/gc`（全局技法库）。

| 字段 | 内容 |
|------|------|
| 文档类型 | Product Requirements Document |
| 产品名称 | **虚静** |
| 英文/包名 | `xujing`（crate / CLI 二进制 / 配置目录） |
| 产品定位 | CLI 优先的 AI 交互式小说引擎 |
| 版本 | v0.4 |
| 日期 | 2026-07-15 |
| 状态 | 评审中 |
| 前序版本 | v0.3（产品暂名「AI 交互式小说引擎」）；v0.2（HTML 评审稿） |
| 技术路线 | Rust；CLI UX 借鉴 OpenAI Codex，不复用其代码 |
| 复杂度 | 重量级 |

---

## 1. Summary

**虚静**是一款 **CLI 优先** 的 AI 小说生成软件：以 SQL 数据库为世界状态唯一真相来源，通过类 Codex 的全屏 TUI 驱动叙事推进；支持从零协助创作一本小说，并支持导入文本做 **叙事技法** 分析与升级。Web 端仅作查看与空闲时手动编辑的辅助入口。

命名取自《文心雕龙·神思》——创作之始，心境空明、不执成见，方能陶铸文思。产品以此为 UX 与架构隐喻：状态落库、技法可进化、能力可插拔，不把一时实现写死进主干。

成功标准：功能可正常使用——能从零协助创建一本小说；技法分析与升级可用；CLI 为主要工作面。

---

## 2. Contacts

| 角色 | 说明 |
|------|------|
| 产品负责人 | 待填 |
| 工程负责人 | 待填 |
| 评审基准 | 本文档 + 决策记录；待决问题单独跟踪 |

---

## 3. Background

当前 AI 叙事产品存在核心矛盾：模型创作能力强，但缺少持久世界状态与结构化上下文管道，长篇中易出现角色记忆断裂、时间线混乱、世界观漂移。

- Twine / Ren'Py 等：有状态管理，无 AI 生成闭环。
- ChatGPT / Claude 等：有生成能力，无持久世界库与可编程上下文。

**虚静**填补空白：**CLI 主入口 + SQL 唯一状态源 + Agent 工具化写回 + 叙事技法进化**。

### 设计理念

SQL 数据库是唯一真相来源（single source of truth）。用户输入、AI 输出、导入小说等外部信息，均须分析后融入 SQL 结构，不以游离文件或临时变量作为权威状态。保证可查询、可追溯、可回滚（回滚粒度见待决问题）。

产品气质对齐「虚静」：心不执一术、一模型、一写法——能力以 **trait + 注册表 + 配置** 接入，便于换实现、加策略、扩指令，而不改动业务主干。

### 与 Codex 的关系

| 项 | 决策 |
|----|------|
| 关系 | **借鉴 UX / 交互范式**，使用 **Rust** 自研；不 fork Codex 代码 |
| CLI | **能仿则仿**（布局、快捷键习惯、审批二维模型、会话 resume/fork/compact、steer/queue、subagent 等） |
| MCP | **本期不做**，仅预留扩展接口 |
| Skills 概念 | 产品内 **叙事技法** ≠ Codex Skills；工作流级 Skill（若有）后续再议 |

---

## 4. Objective

### 4.1 目标

1. **CLI 优先交互**：类 Codex 全屏 TUI——流式叙事、工具调用摘要、快捷键、状态栏、会话恢复、steer/queue、compact。
2. **SQL 驱动状态**：角色、场景、时间线、事件等存于 SQL，作为上下文组装唯一数据来源。
3. **叙事技法进化**：导入自定义小说，分析并升级当前项目技法库，形成「学习 → 创作」闭环。
4. **可创作完整小说**：从空项目到可持续连载的正常使用路径打通。

### 4.2 成功标准（本期验收）

| 标准 | 说明 |
|------|------|
| 正常可用 | 安装/配置后，核心路径无阻塞性缺陷 |
| 从零创作 | 可新建项目 → 建设定 → 多回合推进叙事 → 状态一致写回 |
| 技法升级 | 可导入小说 → 分析提取技法 → 确认入库 → 后续生成可注入技法 |
| CLI 优先 | 创作主流程在 CLI 完成；Web 不承担主创作 |

> 量化指标（一致性事故率、盲测等）见 **待决问题**，后续补充。

### 4.3 范围界定

| 维度 | 本期（v0.4） | 后续 |
|------|-------------|------|
| 交互 | CLI 全屏 TUI（能仿 Codex 则仿）；Web 仅查看 + 空闲编辑 | Web 编辑增强 |
| 上下文 | 简易 SQL 查询模板；预留 `ai_auto_extract` | AI 自动提取组装 |
| 技法 | 小说导入 + 技法提取（首类进化） | 评估反馈进化、交叉融合等 |
| 评估 | 预留接口 | 评估集、打分、通过线 |
| 用量 | 可选记录 | 计费与分析面板 |
| MCP | 仅预留 | 按需接入 |
| 多人协作 | 预留，不实现 | 待定 |
| Subagent | **需要**，纳入本期能力设计 | 角色细化与并行策略优化 |

---

## 5. Market Segment(s)

| 用户角色 | 画像 / 约束 | 核心诉求 |
|----------|-------------|---------|
| 叙事创作者 | 接受 CLI；以本软件作为小说生成主工具 | 从零推进剧情、管理状态、迭代修改 |
| 世界观构建者 | 重视设定一致性 | SQL 可查询状态，减少矛盾 |
| 技法训练者 | 希望从优秀文本学习 | 导入 → 分析 → 升级技法库 |
| 审阅者 | 可不碰 CLI | Web 看日志与成果；空闲时可改库 |

约束：主路径面向「CLI 优先的小说生成」，不追求大众消费级 GUI 创作器。

---

## 6. Value Proposition(s)

| Jobs / 痛点 | 本产品提供 | 相对替代 |
|-------------|-----------|---------|
| 长篇状态漂移 | SQL SSOT + 回合写回与确认 | 纯聊天无结构状态 |
| 创作无闭环 | Agent + 工具写库 + 会话 fork/compact | 引擎无 AI / AI 无引擎 |
| 文风难迁移 | 叙事技法导入与注入 | 仅靠口头「学某某风格」 |
| 半成品污染世界 | 草稿区 + 审批后再 commit | 流式一出就落库 |

---

## 7. Solution

### 7.1 UX / 交互原则（对齐 Codex，能仿则仿）

#### CLI 布局

- 全屏 TUI：主对话区、输入区、底部状态栏。
- 状态栏：模型、审批/沙箱模式、DB 连接、任务状态、Token/上下文余量等。

#### 流式与工具展示（已拍板）

| 内容类型 | 展示方式 |
|----------|----------|
| 叙事正文 | **仅流式展示叙事文本**（用户可见的小说内容） |
| 工具调用 | **不展示代码/SQL/原始 payload**；仅显示摘要，例如：`调用了 db_query · 查询当前场景在场角色` / `调用了 db_write · 更新角色「艾伦」所在场景 → 酒馆`（可展示「发送了什么」的**自然语言摘要**，禁止展示可执行代码块） |
| 系统状态 | 灰色系统行（组装中、写入待确认、compact 中等） |

#### 运行中交互（对齐 Codex）

| 操作 | 行为 |
|------|------|
| Esc | 中断当前生成/工具调用/提取；**已生成内容进入草稿/pending，默认不自动 commit 到世界状态** |
| Enter（主输出中） | **Steer**：纠偏当前回合（取消本轮并重跑） |
| Enter（工具调用中） | **Queue**：排队下一条（不可纠偏） |
| Enter（状态提取中） | **Queue**：排队下一条，等提取与写回流程结束后按 FIFO 执行（不可纠偏） |
| Tab（运行中） | **Queue**：排队下一条，等当前回合结束后执行 |
| 写库确认 | 依 `approval_policy`；半自动/只读等模式下展示 diff 摘要供确认 |

#### 会话生命周期（完全按 Codex 能力对齐）

必须支持：

- **自动持久化**会话 transcript（类 rollout/JSONL 思路，实现细节自研）
- **`resume`**：恢复原会话继续
- **`fork`**：从某历史点分叉新会话，原会话不变
- **`compact`**：压缩/摘要较早回合，释放上下文；可与自动 compact 策略并存
- 与世界状态结合：会话恢复时同时恢复对应 **世界状态快照点**（快照粒度见待决）

#### 指令系统（slash）

能仿 Codex 的予以对齐（如 `/status`、`/compact`、`/resume`、`/fork`、审批相关）；领域指令示例：

- `/scene` `/character` `/craft`（叙事技法）`/extract` `/gc` `/model` `/save` `/history` `/mode` 等
- 支持自定义指令库扩展

#### Web

- CLI 运行中：强制仅查看 + 写接口拒绝。
- CLI 空闲：可查看日志/成果，并允许手动编辑库（P2）。
- 实时状态：WebSocket 同步 CLI 任务锁。

---

### 7.2 Key Features

#### 7.2.1 CLI 交互界面（P0）

| 功能点 | 优先级 | 说明 |
|--------|--------|------|
| 全屏 TUI | P0 | 主对话 / 输入 / 状态栏 |
| 叙事流式输出 | P0 | 仅叙事；Esc 中断进草稿 |
| 工具调用摘要 | P0 | 只显示「调用了何工具 + 发送内容摘要」，不显示代码 |
| 语法高亮 | P0 | 角色名/场景/系统/错误区分（具体色值可配置） |
| 快捷键 | P0 | Enter 发送；Shift+Enter 换行；Esc 中断；Steer/Queue；`/` 指令；Tab 补全 |
| 指令系统 | P0 | 系统指令 + 可扩展 |
| 审批与沙箱切换 | P0 | `/mode` 或类 `/approvals`；二维模型见下 |
| 会话 resume/fork/compact | P0 | 对齐 Codex 能力 |
| 任务状态可视化 | P1 | 多步骤进度 |
| Subagent 线程切换 | P1 | 类 `/agent` 查看与切换子代理线程 |

#### 7.2.2 安全模型：沙箱 × 审批（P0，纠正原「三级审批」）

对齐 Codex：**两套正交旋钮**，禁止再表述为单一三级枚举。

**A. `db_sandbox`（能力边界）**

| 值 | 含义 |
|----|------|
| `read-only` | 仅允许读库/只读工具；写世界状态需升级边界 |
| `workspace-write`（推荐日常） | 允许在项目库内按 schema 写世界状态与 outputs |
| `danger-full-access` | 允许更危险操作（如任意 SQL）；仅明确信任时使用 |

**B. `approval_policy`（何时询问）**

| 值 | 含义 |
|----|------|
| `untrusted` | 除白名单只读外，动作均需确认 |
| `on-request`（推荐日常） | 边界内自动；越界或危险工具请求确认 |
| `never` | 不询问（自动化/信任环境；风险自负） |

**写回事务（已拍板方向）**

```
生成叙事（可见流）→ 解析 state_changes（内部）→ 进入 pending 草稿
→ 按 approval_policy 确认（或自动）→ BEGIN → 校验 → 写 outputs + 状态 → COMMIT
失败：回滚，保留 raw；中断：默认不 COMMIT
```

#### 7.2.3 项目指令层（P0）

对齐 Codex `AGENTS.md` 思路，分层为：

| 层级 | 名称（建议） | 作用 |
|------|-------------|------|
| 默认全局 | 用户目录下全局指令（如 `~/.xujing/AGENTS.md`） | 跨项目的个人写作偏好、禁忌、默认文风 |
| 产品/项目设定 | 项目内指令（如 `PROJECT.md` / `WORLD.md` / `NARRATIVE.md`） | 本书世界观硬约束、人物底线、输出格式、禁止事项 |

规则：

- 启动会话时自动加载；近路径覆盖远路径（全局 → 项目）。
- 设 Token/字节上限，超限截断并提示（具体数值待决）。
- 与「叙事技法库」分离：指令 = 硬约束/偏好；技法 = 可进化的写作方法片段。

#### 7.2.4 Web 查看界面（P1）

| 功能点 | 优先级 | 说明 |
|--------|--------|------|
| 输出日志 | P1 | 时间倒序；场景/时间筛选 |
| 成果阅读 | P1 | 章节/场景导航、搜索 |
| 运行锁定 | P0 | CLI 运行中仅查看 |
| 手动编辑 | P2 | 空闲时可改；记操作日志；无通用 undo（章节 revision 可恢复） |
| DB 浏览器 | P2 | 只读查询，行数限制 |

#### 7.2.5 Agent 系统与组装规范（P0）

Agent 负责：收指令 → 装上下文 → 调模型 → 工具调用 → 处理输出 → pending 写回。

组装结构（示意；**配置驱动，非源码写死**）：

```json
{
  "agent_id": "narrative",
  "role_definition": "虚静叙事引擎……",
  "system_prompt_template": "templates/narrative_system.jinja",
  "project_instructions": {
    "global": true,
    "project": true
  },
  "context_assembly": {
    "strategy": "sql_template",
    "query_templates": ["…"],
    "reserved": { "ai_auto_extract": "…" }
  },
  "tools": [
    { "name": "db_query", "type": "sql_read" },
    { "name": "db_write", "type": "sql_write", "approval": "policy_driven" },
    { "name": "craft_lookup", "type": "craft_read" }
  ],
  "output_handler": {
    "user_visible": "narrative_text_only",
    "parse_strategy": "structured_sidechannel_or_trailer",
    "writeback": "pending_then_commit"
  },
  "model_config": {
    "provider": "openai_compatible",
    "model": "…",
    "streaming": true
  }
}
```

> `agent_id` / `strategy` / `tools[].name` / `provider` 均为 **注册表键**；新增 Agent、组装策略或工具时：实现对应 trait → 注册 → 在配置中引用，无需改调度主干。

| 功能点 | 优先级 | 说明 |
|--------|--------|------|
| 生命周期 | P0 | 创建→执行→销毁；超时重试；写回失败回滚 |
| 配置驱动组装 | P0 | JSON/TOML 声明 Agent；经 `AgentRegistry` 加载；首批内置 `narrative`，不排斥后续多 Agent |
| 工具调用 | P0 | 经 `ToolRegistry`；读/写库、技法查询；写操作走审批策略 |
| Subagent | P0/P1 | **需要**：如技法提取、一致性检查等可委派；主线程可切换查看；继承父级沙箱与审批策略（对齐 Codex）；子 Agent 同样配置注册，禁止主 Agent 内嵌死逻辑 |
| 错误重试 | P1 | 指数退避；限流单独处理 |

> 流式仅叙事时，结构化 `state_changes` 的携带方式（尾部 JSON / 并行 tool / 二次调用）见 **待决问题**。

#### 7.2.6 上下文组装（P0）

- **当前**：`SqlTemplateAssembler`——SQL 查询模板 + minijinja 拼接（场景 → 角色 → 近事件 → 时间 → 技法）；模板与查询列表来自配置/文件，不在 Rust 中写死表名拼接逻辑。
- **预留**：`AiAutoExtractAssembler`（`ai_auto_extract`；须配合沙箱，防任意 SQL）。
- Token 预算：上下文不超过窗口约定比例；超限裁剪；并支持 **compact** 摘要旧回合。
- 策略切换只改配置中的 `context_assembly.strategy`，不改 Agent 主循环。

#### 7.2.7 叙事技法进化系统（P1）

原「技能」一律改称 **叙事技法（Craft）**。

| 功能点 | 优先级 | 说明 |
|--------|--------|------|
| 小说导入 | P1 | **历史名 `/import` / `NovelImport`**；现为 `/extract`（项目库）与 `/gc`（全局技法库）；`.txt/.md`；大小与编码限制 |
| 技法提取 | P1 | 维度以 **种子数据/配置** 维护（如角色塑造、场景描写、对话节奏、转折、氛围等），允许用户扩展类型，禁止仅靠 Rust 穷举枚举封死 |
| 技法库更新 | P1 | 同类型版本升级；用户确认后再写入（推荐） |
| 技法应用 | P1 | 组装时注入；Token 上限裁剪；宜元数据常驻、正文按需（渐进披露思路） |
| 进化扩展 | 预留 | `EvolutionStrategy` trait：`WritingStyleExtractor` 为首实现；后续评估反馈等只加实现 |

#### 7.2.8 模板系统（P0）

- 引擎：**minijinja**
- 用途：System Prompt、SQL 参数模板、输出解析模板
- SQL 参数禁止任意拼接；只允许安全绑定
- 支持 `templates/custom/` 扩展；同名覆盖内置模板，避免改源码换文案

#### 7.2.9 评估系统（预留）

接口预留：`Evaluator` / `EvaluationResult`；具体评估集与通过线后续研究。作为未来 `EvaluationFeedbackEvolution` 输入。

#### 7.2.10 用量记录（P2）

可选开关；记录 token/模型/场景；`/usage` 统计；计费接口预留。

#### 7.2.11 MCP（预留）

本期不实现；挂入与内置工具相同的 `ToolRegistry`，避免日后旁路一套工具协议。

---

### 7.3 Technology

| 项 | 选择 |
|----|------|
| 语言 | **Rust** |
| 包名 / CLI | `xujing` |
| TUI | 类 Codex 体验（如 Ratatui 等，选型实现时定） |
| 模板 | minijinja（文件模板，禁大段硬编码） |
| DB | SQLite（单机默认）/ PostgreSQL（多端，待决默认）；访问经 `xujing-db` 仓库接口 |
| 实时 | WebSocket（Web ↔ 后端状态锁） |
| LLM | `LlmProvider` 多实现可切换（首批 OpenAI 兼容） |

---

### 7.4 系统架构

分层：交互层（CLI TUI / Web）→ Agent 层（引擎、组装、工具、Subagent）→ 服务层（上下文、技法进化、模板、会话/compact、用量、评估预留）→ 数据层（SQL SSOT、模板文件、会话 transcript + 世界快照）。

CLI 与 Web 共享后端与库；**CLI 运行时 Web 只读锁**。多 CLI 同项目并发见待决。

#### 7.4.1 模块化与可拓展性（硬约束）

实现必须 **模块化、可插拔、配置驱动**；禁止把业务能力写死在单一巨型文件或 `match` 穷举里。验收时以「新增一种能力是否只需新增一处实现并注册」为准。

**A. 推荐 crate / 目录边界（易读易写易改）**

| 模块 | 职责 | 禁止 |
|------|------|------|
| `xujing-cli` | TUI、快捷键、slash 分发、状态栏展示 | 直接写 SQL / 拼 Prompt |
| `xujing-web`（后期） | 查看、锁定、空闲编辑 | 复制一套 Agent 逻辑 |
| `xujing-core` | 会话、审批/沙箱、写回事务、世界快照编排 | 绑定具体 LLM SDK 细节 |
| `xujing-agent` | Agent 生命周期、工具调度、Subagent | 硬编码单一 Agent 实现 |
| `xujing-context` | 上下文组装策略 | 在 Agent 内手写长 SQL |
| `xujing-craft` | 技法库、进化策略 | 把「小说导入」写进核心引擎 |
| `xujing-db` | schema、迁移、仓库接口 | UI 或 Prompt 字符串 |
| `xujing-llm` | Provider 抽象与流式适配 | 业务层直连某一厂商 API |
| `xujing-templates` | minijinja 加载与安全渲染 | 在 Rust 源码里硬拼大段 Prompt |
| `xujing-commands` | slash 指令注册与执行 | 在 TUI 事件循环里 `if cmd == ...` 堆逻辑 |

允许初期 monorepo 单 crate 多 `mod`，但 **目录与公开 trait 边界必须按上表切开**；不得以「先写通再拆」为借口把读写库、Prompt、TUI 揉进一个文件。

**B. 扩展点（一律 trait + Registry，配置声明启用）**

| 扩展点 | Trait / 接口（示意） | 首批实现 | 扩展方式 |
|--------|---------------------|----------|----------|
| LLM Provider | `LlmProvider` | OpenAI 兼容 | 新 crate/mod 实现 + 配置 `provider=` |
| Agent | `AgentDefinition` + 工厂 | `narrative` | JSON/TOML 声明 + 注册表，禁止只认 `narrative_agent_v1` 字符串分支 |
| 工具 Tool | `Tool`（name/schema/invoke） | `db_query` / `db_write` / `craft_lookup` | 注册进 `ToolRegistry`；MCP 日后挂同一注册表 |
| 上下文组装 | `ContextAssembler` | `SqlTemplateAssembler` | 预留 `AiAutoExtractAssembler`；策略名来自配置 |
| 技法进化 | `EvolutionStrategy` | `WritingStyleExtractor` | 新增策略实现并注册，不改组装主路径 |
| 评估 | `Evaluator` | noop / stub | 后续评估集实现替换 stub |
| Slash 指令 | `SlashCommand` | `/status` `/compact` `/extract` `/gc` … | 指令表注册；支持用户自定义指令库目录加载 |
| 输出解析 | `OutputHandler` | 叙事可见 + sidechannel 状态 | 可替换解析策略，不绑死「尾部 JSON」一种 |
| 会话存储 | `SessionStore` | JSONL/transcript 文件 | 可换存储后端而不改 resume/fork API |

注册表规则：

1. **启动时注册，运行时按名查找**；业务代码只依赖 trait，不 `match` 具体类型名列表（测试与诊断除外）。
2. **配置声明启用集**（如 `config.toml` 的 `tools = [...]`、`assembler = "sql_template"`）；缺省提供推荐组合，但推荐组合本身也是配置，不是编译期写死。
3. **禁止**在核心路径用字符串魔法值驱动业务（示例 Agent id、技法 type、provider 名可作为 *配置键*，不得作为 *唯一分支条件* 散落源码）。
4. 领域枚举（如技法维度）以 **DB / 配置种子数据** 为权威；Rust 侧用开放字符串或可扩展枚举 + 未知值透传，避免「改枚举就要改全仓」。

**C. 反模式清单（评审否决项）**

- 单个 `main.rs` / `app.rs` 超过合理行数且混杂 TUI、SQL、HTTP、Prompt。
- `match provider { "openai" => …, "anthropic" => … }` 散落多处——应收敛到 `LlmProvider` 实现。
- 工具名、slash 命令、进化策略用大型 `if/else` 写在交互层。
- Prompt / SQL 大段内嵌在 Rust 字符串；应落在 `templates/`，代码只传上下文变量。
- Web 与 CLI 各写一套写回/审批逻辑——必须共用 `xujing-core`。
- 为「赶 M1」把扩展点做成注释「以后再拆」而不留 trait 与空注册位。

**D. 配置与路径约定（品牌一致、可覆盖）**

| 项 | 约定 |
|----|------|
| CLI 二进制 | `xujing` |
| 全局配置目录 | `~/.xujing/`（Windows：`%USERPROFILE%\.xujing\`） |
| 全局指令 | `~/.xujing/AGENTS.md` |
| 项目配置 | 项目根 `xujing.toml` / `.xujing/`（具体文件名实现时定，须可覆盖） |
| 模板 | 内置 `templates/` + 用户/项目 `templates/custom/` 覆盖同名模板 |

---

### 7.5 数据模型（核心表）

沿用 v0.2 核心实体，命名调整：

- `projects` / `scenes` / `characters` / `events` / `character_states`
- `crafts` / `craft_versions`（原 skills → **叙事技法**）
- `outputs` / `usage_logs`
- 新增需求（实现层）：**session transcripts**、**world snapshots**（与 resume/fork/compact 配套）——表结构细节待决

> chapters / items / relationships 等是否一期补齐：见待决问题。

---

### 7.6 Assumptions（假设，待验证）

1. 目标用户接受 CLI 作为小说生成主界面。
2. 结构化写回 + 人工确认可显著降低世界污染。
3. 技法导入在无完整评估系统时，靠「用户确认」仍可提升体感质量。
4. Rust + minijinja + TUI 栈可在合理工期内交付 M1–M2。
5. 「能仿 Codex」在快捷键与会话模型上可行，无需二进制兼容。

---

## 8. Release

### 8.1 里程碑（调整后）

| 里程碑 | 目标 | 交付物 |
|--------|------|--------|
| **M1** 核心骨架 | CLI + SQL + 基础 Agent | TUI 骨架、建表、minijinja、流式叙事、工具摘要展示、基础指令、全局/项目指令加载；**扩展点 trait/Registry 骨架就位**（即使只有一种实现） |
| **M2** 闭环 + 安全写回 | 可从零推进小说 | SQL 上下文组装、pending 写回、沙箱×审批、事务、Token 预算 |
| **M3** 会话 Codex 化 | resume/fork/compact | transcript 持久化、世界快照、steer/queue、Subagent 基础 |
| **M4** 叙事技法进化 | 导入与升级 | 导入、提取、版本、注入；可选 Subagent 做提取 |
| **M5** Web 与完善 | 辅助与预留 | Web 日志/锁定、用量、评估/MCP/协作预留、`ai_auto_extract` 接口 |

相对时间：按里程碑串行；具体人周后续排期。

### 8.2 风险与缓解

| 风险 | 概率 | 影响 | 缓解 |
|------|------|------|------|
| 叙事流与结构化状态不同步 | 高 | 高 | 明确 sidechannel；解析失败保留 raw + 人工确认 |
| 中断/半成品污染 DB | 中 | 高 | 默认 pending，确认后 commit |
| 上下文爆窗 | 高 | 中 | 预算裁剪 + compact |
| 技法提取无效 | 中 | 中 | 用户确认入库；评估后续补 |
| API 限流不可用 | 中 | 高 | 重试 + 多模型；保留未完成任务 |
| 「仿 Codex」范围蔓延 | 中 | 中 | 对照表约束：必仿 / 选仿 / 不仿 |

### 8.3 技术依赖

- LLM API、SQL、minijinja、TUI 框架、WebSocket（Web 阶段）

---

## 9. 决策记录

### 9.1 已决（含本轮）

1. CLI 主、Web 辅；CLI 运行时 Web 仅查看并锁定。
2. SQL 为唯一权威世界状态源。
3. CLI UX **借鉴 Codex**，技术栈 **Rust**，不复用 Codex 代码。
4. 审批改为 **`db_sandbox` × `approval_policy` 二维模型**。
5. 产品内「技能」改称 **叙事技法**；与 Codex Skills 概念分离。
6. 增加项目指令层：**默认全局 + 产品/项目设定** 分层。
7. 会话能力 **按 Codex：resume / fork / compact**（含与世界快照协同）。
8. 中断与写回：**草稿/pending**；默认不自动 commit；支持 steer/queue。
9. **需要 Subagent**；MCP 本期不做，仅预留。
10. 流式 **只展示叙事**；工具只展示「调用了何工具 + 发送内容摘要」，不展示代码。
11. 成功标准：正常可用；从零协助创作一本小说；技法分析升级可用；CLI 优先的小说生成软件。
12. CLI **能仿则仿**。
13. 模板引擎 minijinja；简易 Agent 先行；评估/多人协作预留。
14. 用量可选；计费预留。
15. 里程碑按 M1→M5（会话与审批前移，Web 后置）执行。
16. **产品正式命名为「虚静」**（`xujing`）；题记取自《文心雕龙·神思》。
17. **架构硬约束**：模块按职责分界；LLM / Agent / Tool / 上下文组装 / 技法进化 / Slash / 评估一律 trait + Registry + 配置启用；禁止巨型单文件与散落魔法字符串分支（详见 §7.4.1）。

### 9.2 待决 / 仍存疑问（保留，后续优化）

以下不阻塞 v0.4 文档定稿，但实现前应收敛：

1. **量化成功指标**：一致性事故率、单章人工干预次数、技法前后对比等是否要定数字？
2. **结构化状态如何随「仅叙事流」产出**：尾部隐藏 JSON、并行 tool 写状态、还是第二阶段专用调用？
3. **世界快照粒度**：每回合 / 每场景 / 每次成功 commit？fork 时拷贝整库还是增量？
4. **回滚模型**：按 output 回合、按场景，还是类 git 的世界版本？
5. **多 CLI 同项目**：拒绝第二实例、文件锁、还是只读附属？
6. **数据模型是否一期补**：正文章节表 `chapters`、items、locations、relationships、悬念/承诺表？**说明**：大纲章级 SSOT 已由 `outline_chapters`（及卷/细纲表）承担；与未来正文章节表可后续关联。
7. **叙事时间 vs 现实时间**：`events.timestamp` 类型与日历模型。
8. **默认 DB**：SQLite only 还是一开始就 PostgreSQL？Web 与 CLI 同机进程模型？
9. **项目指令文件名与上限**：具体文件名、字节/Token 上限数值。
10. **技法 type 与合并策略**：种子数据默认集合定哪些？跨书冲突如何合并？版本上限 5 是否保留？（类型本身不以 Rust 穷举封死，已决）
11. **导入大文本**：分片、摘要、费用与失败策略。
12. **危险 SQL / ai_auto_extract**：白名单表、只读角色、还是禁止模型生成 SQL？
13. **Subagent 首批角色**：技法提取、一致性审计、设定检索——本期最小集合？
14. **快捷键与 slash 最终表**：与 Codex 冲突时以谁为准（尤其 Windows）。
15. **Web 手动编辑的校验与撤销**深度。
16. **色盲友好与主题**：高亮色是否可配置（对齐 Codex `/theme` 思路）。

---

## 10. Codex 对照表（约束「能仿则仿」）

| 能力 | Codex | 本产品 | 本期 |
|------|-------|--------|------|
| 全屏 TUI + 状态栏 | 有 | 仿 | 必仿 |
| 流式输出 | 代码/推理流 | **仅叙事流** | 差异保留 |
| 工具展示 | 较完整 | **摘要 only，无代码** | 差异保留 |
| sandbox × approval | 有 | `db_sandbox` × `approval_policy` | 必仿（映射到 DB） |
| resume / fork / compact | 有 | 有 + 世界快照 | 必仿 |
| steer / queue | 有 | 有 | 必仿 |
| AGENTS.md 分层 | 有 | 全局 + 项目设定 | 必仿 |
| Skills（SKILL.md） | 有 | **叙事技法**（DB） | 不混名；工作流 Skill 可选后续 |
| Subagent | 有 | 需要 | 必做最小集 |
| MCP | 有 | 预留 | 不做 |
| 配置 profiles | config.toml | 自研配置 | 选仿 |

---

## 11. 附录：System Prompt 模板示意

```jinja
{# templates/narrative_system.jinja #}
你是虚静的叙事引擎：陶钧文思，贵在虚静。只依据所给世界状态与技法推进叙事。

== 项目指令（摘要注入） ==
{{ project_instructions }}

== 当前场景 ==
{{ scene_description }}

== 在场角色 ==
{% for char in characters %}
- {{ char.name }}（{{ char.role }}）: {{ char.current_state }}
{% endfor %}

== 最近事件 ==
{% for event in recent_events %}
- [{{ event.timestamp }}] {{ event.description }}
{% endfor %}

== 叙事技法参考 ==
{% for craft in crafts %}
[{{ craft.type }}] {{ craft.content }}
{% endfor %}

== 对用户可见输出 ==
只输出叙事正文。状态变更通过工具完成，不要在正文中输出 JSON 或 SQL。
```

---

*虚静 PRD v0.4 | 2026-07-15 | 更名「虚静」；补强模块化与可拓展性硬约束；承继 v0.3 Codex 对照结论*

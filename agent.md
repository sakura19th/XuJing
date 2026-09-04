# 虚静（xujing）— Agent 开发约束

> 每次改动前必读本文件；改动完成后检查是否需要同步更新。
> 本文件是**编码 Agent / 开发者**的约束文档，≠ 产品功能里的 `~/.xujing/AGENTS.md`。
> 细则以代码 / 模板 / 配置为 SSOT；历史流水见 [docs/agent-changelog.md](docs/agent-changelog.md)（非必读）。

| 字段 | 内容 |
|------|------|
| 产品名称 | 虚静 |
| 包名 / CLI | `xujing`（`@xujing/cli`） |
| 依据 | [prd.md](prd.md) v0.4 |
| 用户文档 | 仓库根 [README.md](README.md) |
| 当前阶段 | **TypeScript 主路径重写中**；Rust `crates/` 冻结为 legacy（见 [crates/DEPRECATION.md](crates/DEPRECATION.md)） |

---

## 1. 产品与命名

- 产品：AI 交互式小说引擎；**Web 写作台 + 管理台为主要 UI**（不要求 TUI）。
- 世界状态 **SSOT** = 项目 `world.db`（`.xujing/world.db`）。
- **全局技法库** = 本机 `~/.xujing/global_crafts.db`（跨项目）。
- 「叙事技法（Craft）」≠ Codex Skills；勿混名。

---

## 2. 硬约束（评审否决项）

1. **模块化**：按 package 职责分界；禁止巨型单文件混杂 UI / SQL / Prompt / HTTP。**单文件实现 ≤1500 行**（不含大块测试）；超过 = 否决。建议 ≤800；已 ≥800 须**先拆再加**。
2. **扩展点**：LLM / Agent / Tool / 上下文 / 技法 / 评估 / Session / Goal → Registry + 配置启用；禁止散落 `if provider == "openai"` 巨型分支。
3. **禁止**在源码硬拼大段 Prompt / SQL；模板在仓库根 `templates/`（及 `packages/templates` 加载），SQL 经迁移或安全绑定。
4. **流式展示**：用户可见定稿**仅** Narrative 正文；工具/审计禁止把可执行 SQL / 原始 payload 当终叙事。思维链可上屏，**不**写入 transcript / DB / 章节。
5. **写回**：生成 → `propose_*` **工具调用**提出变更（**不是**正文里的文本标记）→ pending proposal → 审批 → 事务 commit。Esc/失败默认不 commit。
6. **CLI / Web 不直接拼 Prompt**；写库统一走 `@xujing/proposal` + 项目 **单进程 WriteQueue**（**无** `cli.lock` / Web 403「CLI 占用」）。
7. 领域枚举以 **DB / 配置种子** 为权威。
8. **说明要通俗易懂**：文档与用户可见说明用通俗中文。

---

## 3. 已拍板技术决策（TS 重写）

| 项 | 决定 |
|----|------|
| 语言 | **TypeScript（Node 22）为主**；Rust crates **冻结 / legacy**，暂不删除 |
| 包管理 | pnpm workspace：`packages/*` |
| DB | 本期仅 SQLite（`better-sqlite3`）；迁移权威逐步迁到 `@xujing/db` |
| Agent 配置 | `config/*_agent.json`；system 模板在 `templates/`；`~/.xujing/llm.toml` |
| Web | Vite+React `web/`；由 `@xujing/server`（Hono）同进程托管；默认 `127.0.0.1:7878` |
| 写门闩 | **单进程 `WriteQueue`**（`packages/server/src/queue.ts`）；多客户端共用同一 server |
| LLM | `stub` / `openai_compatible`；Key：环境变量 → `llm.toml` profile →（可选）`credentials.enc`（Argon2id + AES-256-GCM，与 Rust 格式兼容） |
| 拟写入 | 经 **tool call**（`@xujing/proposal`）而非文本 `【本轮拟写入】` 标记（legacy 标记仅兼容解析） |
| 对照台 | stub `/api/compare*`，快照 `.xujing/compare_runs/*.json` |

### Agent 5（导演体系）

| Agent | 职责 |
|-------|------|
| `director` | 澄清、编排、委派；不亲自写正文/写库 |
| `setting` | 世界观 / 设定建设 |
| `outline` | 大纲 |
| `writer` | 正文（含原 drive/body 写章闭环能力的 TS 收敛目标） |
| `curator` | 技法 / 库维护 / 审阅类 |

配置见 `config/director_agent.json` 等；Goal 能力表在 `@xujing/orchestrator`。

### Packages（替代 crates）

```text
packages/
  core/           # 共享类型、writer-loop、goal 纯逻辑、llm-config
  db/             # SQLite open / migrate / global_crafts
  llm/            # Stub + OpenAI 兼容
  templates/      # Jinja/模板加载
  proposal/       # propose → approve → commit
  agent/          # Agent 配置、tools、tool-loop
  craft/          # 技法提取（迁入中）
  orchestrator/   # Goal / writer loop / SSE 事件
  server/         # Hono HTTP API + secrets + WriteQueue
  cli/            # xujing bin：init / serve / exec / unlock
web/              # 写作台 + 管理台（主 UI）
dsh-plugin/       # DSH：默认 HTTP（XUJING_URL），提案 approve/reject
crates/           # LEGACY — 见 DEPRECATION.md
templates/ config/  # 提示词与 Agent JSON（SSOT，勿硬编码进源码）
```

### 路径

```
项目/.xujing/{world.db,sessions/,snapshots/,compare_runs/,serve.pid}
项目/{extractor/,reference/,style_reference.txt}
~/.xujing/{llm.toml,global_crafts.db,credentials.enc,AGENTS.md}
```

### Goal / 写章精神（沿用）

- `/goal` Assist、`/goal-auto` Unattended；写章默认细纲→正文→审计→采纳；红灯改稿上限等产品不变量仍有效。
- 实现以 TS orchestrator/agent 为准；细节冲突时以代码 + 本文件 TS 决策为准。

---

## 4. 代码规范

- Node 22；`pnpm -r run build` / `pnpm -r run test` / `pnpm -r run typecheck` 须绿（相关包）。
- **安装**：`./install.sh`（Unix）或 `pnpm build` 后 `node packages/cli/dist/bin.js`。
- **打包**：`./scripts/package-node.sh`（可选 `BUNDLE=1` esbuild）。
- **功能更新收尾**：相关 package 测试通过；改了行为则更新本文件 + changelog 顶部一行。
- 大文件：硬顶 1500 / 软顶 800；≥800 先拆再加。

---

## 5. 常用命令

```bash
pnpm install
pnpm -r run build
pnpm -r run test
pnpm serve -- --project ./my-novel          # → xujing serve :7878
pnpm dev:web                                 # 前端热更
./install.sh                                 # 链接 ~/.local/bin/xujing
./scripts/package-node.sh
```

用户向说明见 [README.md](README.md)。

---

## 6. 工作方式

1. 读本文件 → 做一小步 → 验证 → 必要时更新本文件与 changelog → 汇报。
2. 不确定先问；解释遵守通俗中文。
3. **不要删除 `crates/`**（本阶段只标注废弃）；**不要改计划文件**（若任务禁止）。

### 变更记录

行为变更只在 [docs/agent-changelog.md](docs/agent-changelog.md) **顶部加一行**；本文件只改被触及的不变量句。

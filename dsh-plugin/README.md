# dsh-xujing

DeepSeek Harness（DSH）插件：在 DSH 网页端指挥「虚静（xujing）」AI 小说引擎。

**默认走 HTTP API**（`XUJING_URL`，默认 `http://127.0.0.1:7878`），由本机先启动：

```sh
pnpm --filter @xujing/cli exec xujing serve --project <小说目录>
# 或：xujing serve --project <小说目录>
```

门闩优先用 `/api/proposals` 的 approve/reject（不再依赖 spawn TUI）。旧版 `gate.json` 邮箱仅作 CLI 回退。

## 依赖

- Node ≥ 22；本仓库 TypeScript monorepo 已 `pnpm install && pnpm build`
- 运行中的 `xujing serve`（或设置 `preferCli: true` / `XUJING_PREFER_CLI=1` 回退到 CLI）
- `node:sqlite` 用于只读直连 `world.db`

## 安装到 DSH web profile

```sh
dsh plugin --profile web add <本目录绝对路径>
# 重启 dsh web 使 host 插件加载
```

## 配置

| 项 | 说明 |
|----|------|
| `baseUrl` / 环境变量 `XUJING_URL` | HTTP 根地址，默认 `http://127.0.0.1:7878` |
| `token` / `XUJING_TOKEN` | 非 loopback 时的 Bearer |
| `projectDir` | 默认项目目录 |
| `preferCli` | 强制走 CLI（legacy Rust 或 `packages/cli`） |
| `httpOnly` | HTTP 失败时不回退 CLI |

## 提供的工具

| 工具 | 作用 |
|------|------|
| `xujing_status` | HTTP `/api/health` + `/api/meta` + `/api/settings/llm` |
| `xujing_exec` | `POST /api/chat`；`gate:"dsh"` 返回 jobId；`gate:"auto"` 等待并尝试自动批准 pending 提案 |
| `xujing_gate_read` | 读 pending `/api/proposals`（映射为门闩卡片）；CLI job 仍读 `gate.json` |
| `xujing_gate_answer` | `a` → `POST .../approve`（approve+commit）；`b` → reject |
| `xujing_gate_wait` | 等待 HTTP chat / CLI 进程结束 |
| `xujing_db_query` | 只读 `world.db` |
| `xujing_init` | `xujing init`（CLI） |
| `xujing_unlock` | 清除 `serve.pid` / 旧 `cli.lock` |
| `xujing_llm_check` | 读 `/api/settings/llm` |
| `xujing_build` | `pnpm -r run build`（无 workspace 时回退 `cargo build`） |

## 两种门闩模式

- **`gate:"dsh"`（推荐）**：后台跑 `/api/chat`，有 pending 提案时用 `xujing_gate_*` 审批入库。
- **`gate:"auto"`**：等 chat 结束后自动尝试 approve 剩余提案。

## 开发

```sh
node test/xujing.test.js
node --check lib/*.js
```

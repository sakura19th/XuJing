# 虚静（xujing）

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Node](https://img.shields.io/badge/Node-22-green.svg)](https://nodejs.org/)
[![pnpm](https://img.shields.io/badge/pnpm-workspace-F69220.svg)](https://pnpm.io/)

> 「陶钧文思，贵在虚静。」—— 刘勰《文心雕龙·神思》

**虚静**是一款 AI 交互式小说引擎：角色、场景、大纲和章节落在 SQLite 里，创作在浏览器**写作台**里推进。聊天窗口能写出一段好文字，却记不住「三个月前谁受了伤」——虚静把世界状态当成唯一真相，模型只负责写，入库必须你点头。

> **当前主路径为 TypeScript（Node 22）**。仓库里的 Rust `crates/` 仍保留作 **legacy** 参考，新功能请走 `packages/*`。

## 能做什么

- **从零开书**：新建项目 → 设定 → 大纲 → 按章写正文，状态可查询。
- **导演五 Agent**：`director` / `setting` / `outline` / `writer` / `curator` 分工协作。
- **拟写入审批**：变更经工具提案，你在 Web / API 上批准后才写入 `world.db`。
- **全局技法库**：参考小说提取手法，跨项目复用。
- **Web 主界面**：写作台 + 管理台（浏览库表、LLM 设置、对照台 stub）。

```mermaid
flowchart LR
  A[浏览器写作台] --> B[xujing serve]
  B --> C[专责 Agent]
  C --> D[大模型]
  D --> E[proposal 待批]
  E -->|批准| F[(world.db)]
  E -->|拒绝| G[不入库]
```

## 环境要求

| 项 | 说明 |
|----|------|
| 系统 | Windows / macOS / Linux |
| 运行时 | [Node.js](https://nodejs.org/) **≥ 22** |
| 包管理 | [pnpm](https://pnpm.io/) 10 |
| 模型 | 任意 **OpenAI 兼容** Chat Completions |
| 数据库 | SQLite（随项目生成，无需另装服务） |

本软件 **不附带模型、不代扣费**。请自备 API Key。

## 安装（推荐：pnpm）

```bash
git clone https://github.com/xujing/xujing.git
cd xujing
pnpm install
pnpm build
# Unix：编译并链接到 ~/.local/bin/xujing
./install.sh
```

也可直接：

```bash
node packages/cli/dist/bin.js --help
# 或打包脚本生成的启动器
./scripts/package-node.sh
node dist/xujing.mjs --help
```

### 旧版 Rust 二进制（legacy）

仓库仍含 `crates/` 与 `install.bat` / `cargo build` 路径，供对照与过渡。日常请用 TypeScript CLI。

## 配置模型

全局配置：`~/.xujing/llm.toml`（Windows：`%USERPROFILE%\.xujing\llm.toml`）。样例见 [`config/llm.toml.example`](config/llm.toml.example)。

1. 把 `[llm].default` 改成你的 profile 名。
2. 填写 `model`、`base_url`（需含 `/v1`）、`api_key`。
3. 或用环境变量 `XUJING_API_KEY` / `OPENAI_API_KEY`。
4. 可选加密凭证：`credentials.enc`（与旧版兼容），也可通过 Web / `PUT /api/secrets` 写入。

```toml
[llm]
default = "compat"

[llm.profiles.compat]
provider = "openai_compatible"
model = "your-model-id"
base_url = "https://your-openai-compatible-endpoint/v1"
api_key = "sk-..."
```

## 五分钟上手

```bash
# 1. 建项目
xujing init --name 试作 --path ./my-novel

# 2. 启动服务（写作台）
xujing serve --project ./my-novel
# 或：pnpm serve -- --project ./my-novel

# 3. 浏览器打开
# http://127.0.0.1:7878
```

在写作台里对话、审阅拟写入、编辑白名单表。管理台可改 LLM 配置、浏览全局技法、使用对照台（当前为 stub）。

前端独立热更：`pnpm dev:web`（需同时有 serve 或代理）。

## 常用命令

| 命令 | 作用 |
|------|------|
| `xujing init` | 初始化项目目录与 `world.db` |
| `xujing serve` | 启动 HTTP API + 静态写作台（默认 `:7878`） |
| `xujing exec --message …` | 无头跑一轮（供脚本 / DSH） |
| `xujing unlock` | 清理残留 `serve.pid` |

DSH 插件默认请求 `XUJING_URL`（`http://127.0.0.1:7878`），用 `/api/chat` 与 `/api/proposals` 审批，见 [`dsh-plugin/README.md`](dsh-plugin/README.md)。

## 项目里有什么

```
my-novel/
  xujing.toml
  style_reference.txt
  extractor/  reference/
  .xujing/
    world.db
    compare_runs/     # 对照台快照
    sessions/
```

本机全局：

```
~/.xujing/
  llm.toml
  global_crafts.db
  credentials.enc     # 可选加密 API Key
```

## 从源码开发

```bash
pnpm install
pnpm -r run build
pnpm -r run test
pnpm --filter @xujing/server test   # 含 secrets 加解密
```

包边界与编码约定见 [`agent.md`](agent.md)。

## 许可与说明

- 源码：[MIT](LICENSE)。
- 生成正文由你接入的模型决定，请自行审阅后再发表。
- 不要把 `llm.toml`、密钥、数据库和会话目录提交到公开仓库。

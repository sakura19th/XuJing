# 虚静（xujing）

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![CLI](https://img.shields.io/badge/CLI-TUI-0ea5e9.svg)](#安装)

> 「陶钧文思，贵在虚静。」—— 刘勰《文心雕龙·神思》

**虚静**是一款 **CLI 优先** 的 AI 交互式小说引擎：角色、场景、时间线、大纲和章节都落在 SQLite 里，创作在全屏终端里推进。适合愿意用命令行、又希望长篇设定不跑偏的作者。

聊天窗口能写出一段好文字，却记不住「三个月前谁受了伤、灵根怎么算」。虚静把世界状态当成唯一真相来源，模型只负责写，入库必须你点头。

## 能做什么

- **从零开书**：新建项目 → 建设定 → 大纲 → 按章写正文，状态可查询、可追溯。
- **默认写章闭环（Drive）**：效果确认 → 细纲 → 审细纲 → **整章一次写正文** → 铁律预检 → **`body_audit`(full) 整章审** → 你确认后才入库。
- **目标编排（Goal）**：说一句「写完前三章」，主线程拆任务、派给各专责 Agent，关键步骤用卡片请你确认；也可用 `/goal-auto` 让模型代确认（不是静默全自动）。
- **结对导演**：主线程负责澄清和委派，不亲自写正文；建设定、大纲、人物、爽点、润色、库维护各有专责。
- **学别人怎么写**：把参考小说放进 `extractor/`，提取文风/大纲/人物手法等到项目库或本机全局技法库，之后生成会按需选用。
- **Web 辅助**：本机浏览器浏览世界库、空闲时改白名单表；CLI 正在跑时 Web 自动只读。另有模型对照台（横评不写章节）。

创作主流程在终端完成。Web 不是另一套写作器。

```mermaid
flowchart LR
  A[你在 TUI 里说话] --> B[专责 Agent]
  B --> C[大模型]
  C --> D[拟写入卡片]
  D -->|你确认| E[(world.db)]
  D -->|Esc / 拒绝| F[不入库]
```

## 环境要求

| 项 | 说明 |
|----|------|
| 系统 | Windows / macOS / Linux |
| 语言 | [Rust](https://rustup.rs/) stable（edition 2021） |
| 编译 | `rusqlite` 会捆绑编译 SQLite，需要本机 C 编译器（Windows 建议 [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/)） |
| 模型 | 任意 **OpenAI 兼容** Chat Completions 接口（OpenAI、各类中转、本地网关均可） |
| 数据库 | 本期仅 SQLite，无需另装服务 |

本软件 **不附带模型、不代扣费**。请自备 API Key 或本地推理服务。

## 安装

### 免编译安装（Windows，推荐给普通用户）

从发布页下载 `xujing-v<版本>-windows-x64.zip`，解压即得单个 `xujing.exe`。**无需安装 Rust / Node / Visual Studio / VC++ 运行库**，解压即用。

不熟悉终端的用户直接**双击 `xujing.exe`**，会打开图形启动器：在里面选/新建小说目录、配模型、一键开写作或网页，全程不用敲命令。

命令行用户：

```bat
:: 建项目（就地初始化当前目录，或用 --path 指定）
cd /d D:\我的小说
xujing init --name 试作

:: TUI 写作
xujing run --project D:\我的小说

:: Web 查看（默认 http://127.0.0.1:7878）
xujing serve --project D:\我的小说

:: 图形启动器
xujing launcher
```

模板、配置与 Web 前端均已内嵌进 `xujing.exe`；首次运行会自动解压到 `%USERPROFILE%\.xujing\assets\`，不依赖源码目录。详见压缩包内 `安装说明.txt`。

### 从源码编译（开发者）

仓库同时保留源码编译方式。Windows 推荐用根目录的 `install.bat`（先 `cargo build --release`，再拷到 `%USERPROFILE%\.cargo\bin`，避免裸 `cargo install` 反复拉 crates.io 超时）。发布打包：Windows 用 `package.bat`；macOS 在 Mac 上跑 `./package-mac.sh`（Windows 上的 `package-mac.bat` 仅提示）。也可在 GitHub Actions「Package」工作流手动跑，或推送 `v*` 标签自动发 Release（Windows x64 + macOS arm64/x64 三个 zip）。

> 图形启动器（egui）已并入 `xujing-cli`；首次构建需联网拉取 `eframe` 等依赖，国内可先配 crates.io 镜像（rsproxy/清华/中科大）再 `cargo fetch`。

**Windows**

```bat
git clone https://github.com/xujing/xujing.git
cd xujing
install.bat
xujing --version
```

**macOS / Linux**

```bash
git clone https://github.com/xujing/xujing.git
cd xujing
cargo build --release -p xujing-cli
cp target/release/xujing "$HOME/.cargo/bin/"
xujing --version
```

请保证 `~/.cargo/bin`（Windows 为 `%USERPROFILE%\.cargo\bin`）已在 `PATH` 中。

## 配置模型

全局配置在本机 **`~/.xujing/llm.toml`**（Windows：`%USERPROFILE%\.xujing\llm.toml`）。第一次 `xujing init` 或启动时会写出带注释的默认文件；完整样例见 [`config/llm.toml.example`](config/llm.toml.example)。

1. 把 `[llm].default` 从 `stub` 改成你的 profile 名（如 `compat`）。
2. 填写 `model`、`base_url`（需含 `/v1`）、`api_key`。
3. 也可不写进文件，改用环境变量 `XUJING_API_KEY` 或 `OPENAI_API_KEY`。
4. 可选：`[llm].http_proxy` 只代理 LLM 出网（`http://127.0.0.1:7890` 或 `socks5://127.0.0.1:1080`）。
5. `[llm.routing]` 可按用途钉死模型（正文、审计、提取等）；空字符串表示跟随 `default`。会话里 `/model` 只切换 **default** profile。

```toml
[llm]
default = "compat"

[llm.profiles.compat]
provider = "openai_compatible"
model = "your-model-id"
base_url = "https://your-openai-compatible-endpoint/v1"
api_key = "sk-..."
```

测通接口：

```bash
xujing llm-check --project ./my-novel
```

未配置 Key 时 **不会** 悄悄落到 stub；`stub` 只用于无网冒烟。`xujing secrets set` 可把 Key 写进加密文件，一般不如直接写 profile 或环境变量省事。

## 五分钟上手

```bash
# 1. 建项目（生成 world.db、文风参考、extractor/、reference/ 等）
xujing init --name 试作 --path ./my-novel

# 2. 进入全屏会话（默认当前目录；也可 --project）
xujing run --project ./my-novel

# 3. 本机网页查看世界库（默认 http://127.0.0.1:7878）
xujing serve --project ./my-novel
```

进 TUI 之后，一条常见路径：

1. 把想模仿的范文片段贴进项目根 `style_reference.txt`（最高优先级文风参考，可先空着）。
2. 设定资料（世界观、时间线等）平铺放进 `reference/`（txt / md / html）。
3. `/worldbuild` 开书建设定（只做设定，不含剧情与开场）。
4. `/outline` 写总纲 / 卷章；开场场景由大纲落地，第 1 章须接上它。
5. `/write 1` 或 `/write 1 开场三百字内起冲突`：Drive 先确认效果再写第 1 章；或 `/goal 完成建设定并写完前三章` 让主线程编排。
6. 屏幕上出现 **拟写入卡片** 时再确认。Esc 中断默认 **不** 写入世界库。

生成中：`Esc` 中断，`Enter` 纠偏当前回合，`Tab` 排队下一条。空闲时 `Shift+Enter` 换行，`Tab` 补全指令。

## 会话指令

在输入框输入 `/` 即可。`/help` 列出全部。常用如下：

| 指令 | 作用 |
|------|------|
| `/agent …` | 切换线程：`main` / `worldbuild` / `outline` / `body` / `drive` / `character` / `shuangdian` / `polish` / `maintain` / `editor` / `lore` |
| `/write <章号> [要求]` | **默认写章**：Drive 先确认效果→细纲→整章一次正文→整章审计→待你采纳 |
| `/style-sample` | 开篇锚样定调；满意后 `save` 写入 `style_reference.txt` |
| `/new` | 新开会话 |
| `/goal` `/goal-auto` | 跨域目标；后者由模型代确认卡片 |
| `/extract` | 从项目 `extractor/` 提取 **本项目** 技法或逆向蓝本 |
| `/gc` | 提取到本机 **全局技法库**（跨项目，不进 `world.db`） |
| `/sessions` `/resume` `/fork` `/rewind` | 会话列表、恢复、分叉、改口重发 |
| `/model` `/status` `/usage` `/save` | 切默认模型、看状态、看用量、保存 |
| `/craft` `/scene` `/character` | 查看已入库的技法、场景、人物 |

`/resume` 只恢复对话与编排进度，**不会**用旧会话覆盖 `world.db`。库回退用 `/rewind`。

CLI 异常退出后若提示占用，可 `xujing unlock --project ./my-novel` 清锁。Web 写接口在 CLI 持锁时返回 403。

## 项目里有什么

```
my-novel/
  xujing.toml              # 本项目：审批、前文注入、提取切窗等（不含 API Key）
  style_reference.txt      # 文风硬参考（可空）
  PROJECT.md / WORLD.md    # 给人看的说明，不是世界库本身
  extractor/               # 要学习的参考小说
  reference/               # 设定文档，模型按需通读
  .xujing/
    world.db               # 世界状态唯一真相
    sessions/              # 会话记录
    cli.lock               # CLI 运行锁
```

本机全局（跨项目）：

```
~/.xujing/
  llm.toml                 # 模型 profiles 与按用途路由
  global_crafts.db         # 全局技法库
  AGENTS.md                # 你的跨项目写作禁忌
```

写作参考优先级大致为：项目 `style_reference.txt` → `reference/` → 全局技法库 → 项目内技法 → 内置中国网文默认。

## Web

```bash
xujing serve --project ./my-novel
# 默认 http://127.0.0.1:7878
```

可浏览世界库、全局技法，并在 **CLI 未占用** 时编辑白名单表（单行、二次确认、有审计日志）。改前端请见 [`web/README.md`](web/README.md)。模型对照结果可导出 JSON，用 Typecho 插件展示，见 [`typecho/XujingCompare/README.md`](typecho/XujingCompare/README.md)。

请勿把 Web 直接暴露到公网：默认只绑本机，且配置页能接触模型设置。全局技法提取只读项目 `extractor/` 下的**纯文件名**（禁止绝对路径与 `../`）。

## 无头执行（供 DSH 等外部编排）

```bash
xujing exec --project ./my-novel --message "/goal-auto 完成建设定并写完前三章"
xujing exec --project ./my-novel --message "写第 3 章，都市爽文，主角绝境反击"
```

`exec` 与 `run` 共用同一套 Drive/Goal/审计闭环，但**不进入 TUI**：跑完一条指令/目标后落库 `world.db` 并退出。`--message` 传 `/goal-auto <目标>` 时按无人值守（LLM 代确认）执行；传普通文本则跑单轮。可选 `--session <id>` 恢复会话、`--auto-confirm false`、`--gate auto|dsh`（`dsh` 把门闩写到 `.xujing/gate.json` 供外部编排点选，详见 [`dsh-plugin/README.md`](dsh-plugin/README.md)）、`--max-turns <n>`、`--out <result.json>` 写机器可读结果。退出码 0 表示成功落库；审计红灯循环/卡死会非 0 退出并在报告里说明，绝不静默放行。它是 DSH 插件 `dsh-xujing`（见 `dsh-plugin/`）指挥虚静自动写作的接缝。

## 从源码开发

```bash
cargo test --workspace
cd web && npm install && npm run build   # 改了前端时；产物进 crates/xujing-web/static/
```

工作区 crate：`xujing-cli`（TUI）· `xujing-web` · `xujing-agent` · `xujing-db` · `xujing-craft` · `xujing-llm` 等。编码约定见 [`agent.md`](agent.md)（给开发者，不是终端里的写作偏好）。

## 许可与说明

- 源码：[MIT](LICENSE)。
- 交互范式借鉴 [OpenAI Codex](https://github.com/openai/codex) 一类 CLI，**不复用其代码**。
- 生成正文由你接入的模型决定，请自行审阅后再发表；设定冲突以 `world.db` 为准，不以聊天记录为准。
- 不要把 `llm.toml`、`.env`、数据库和会话目录提交到公开仓库。

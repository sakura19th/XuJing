# dsh-xujing

DeepSeek Harness（DSH）插件：在 DSH 网页端指挥「虚静（xujing）」AI 小说引擎，
实现「生成 → 检查 → 审核 → 判定 → 纠偏/调流程/改代码 → 再生成」的全自动闭环。

## 依赖

- xujing（本仓库）已编译出可执行文件，且支持无头命令 `xujing exec`（见仓库根 `README.md`）。
- 本机 Rust 工具链 + `cargo`（仅 `xujing_build` 需要）。
- Node ≥ 22（`node:sqlite` 用于只读直连 `world.db`）。

## 安装到 DSH web profile

```sh
# 需先 pnpm（dsh plugin 会转发给 pnpm）
dsh plugin --profile web add <本目录绝对路径>
# 然后重启 dsh web 使 host 插件加载
```

`dsh plugin add` 会因本包声明了 `"dsh":{"bundle":{"patch":"./cordis.patch.yml"}}`
而把它写入 `dsh.profile.bundles`，重启后即激活。

## 提供的工具

| 工具 | 作用 |
|------|------|
| `xujing_status` | 引擎版本 / 项目 / CLI 锁 / LLM profile 摘要（key 已掩码），纯本地 |
| `xujing_exec` | 无头跑一条指令/目标（如 `/goal-auto <目标>`），返回章节/灯色/错误 |
| `xujing_db_query` | 只读查询 `world.db`（列出表 / 单条 SELECT，看章节正文与世界状态） |
| `xujing_build` | `cargo build --release -p xujing-cli` 重编译引擎（改代码后） |

另注册运行时 skill `xujing-autopilot`（循环 SOP + 现代网文审核标准，SSOT 指向
`config/*_checklist.json` 与 `templates/*.jinja`）和系统提示词段 `tool:xujing`。

## 自动化门闩

- 生成 + 审计 + 落库（`xujing_exec`）全自动。
- 改 xujing 配置/模板/代码、以及 `xujing_build` 重编译：执行前须用 `ask_user_question` 征得用户同意。

## 开发

```sh
node test/xujing.test.js   # 纯逻辑单测（pwshQuote/解析/DB 只读查询）
node --check lib/*.js      # 语法检查
```

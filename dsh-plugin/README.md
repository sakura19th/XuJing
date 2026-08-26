# dsh-xujing

DeepSeek Harness（DSH）插件：在 DSH 网页端指挥「虚静（xujing）」AI 小说引擎。
默认「DSH 代替人类」逐张点门闩卡片（`--gate dsh`），也保留 `/goal-auto` 无人值守作为回退。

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
| `xujing_exec` | 无头跑一条指令/目标。`gate:"auto"`（默认）＝`/goal-auto` 无人值守并返回最终报告；`gate:"dsh"`＝后台启动 `/goal`，逐张门闩卡片交给 DSH |
| `xujing_gate_read` | 读 dsh 模式下当前待答门闩卡片（header/question/options/context），或返回任务状态 |
| `xujing_gate_answer` | 提交对当前卡片的决定（choice a/b/c 或 0/1/2 + 可选 note；多题用 answers） |
| `xujing_gate_wait` | 等待 dsh 任务收尾并返回最终报告（章节/灯色/错误），清理任务与邮箱文件 |
| `xujing_db_query` | 只读查询 `world.db`（列出表 / 单条 SELECT，看章节正文与世界状态） |
| `xujing_init` | 新建 xujing 项目（目录 + `.xujing/world.db` + `xujing.toml` + 占位文件）；已初始化目录自动跳过（幂等） |
| `xujing_unlock` | 强制清除卡死的 CLI 运行锁 `.xujing/cli.lock` |
| `xujing_llm_check` | 用全局默认 profile（`~/.xujing/llm.toml`）向端点发一条极短 complete 验证连通性（发起真实网络请求） |
| `xujing_build` | `cargo build --release -p xujing-cli` 重编译引擎（改代码后） |

另注册运行时 skill `xujing-autopilot`（循环 SOP + 现代网文审核标准，SSOT 指向
`config/*_checklist.json` 与 `templates/*.jinja`）和系统提示词段 `tool:xujing`。

## 两种门闩模式

- **`gate:"dsh"`（默认推荐）**：`xujing_exec {gate:"dsh", message:"/goal <目标>"}` 后台启动，
  引擎跑到写库/计划/验收/Drive 等每一张门闩卡片就暂停，把卡片写到 `.xujing/gate.json` 并轮询答案；
  DSH 用 `xujing_gate_read` 读卡 → `xujing_db_query` 查上下文 → `xujing_gate_answer` 作答 →
  引擎继续 → 最后 `xujing_gate_wait` 收尾。**每张卡都由 DSH 像人类一样决策，绝不静默代确认。**
- **`gate:"auto"`**：`/goal-auto` 无人值守（xujing 内部 LLM 代确认），与旧版一致，仅作显式回退。

门闩邮箱文件：`<project>/.xujing/gate.json`（卡片）与 `gate.answer.json`（答案），
协议见 `crates/xujing-cli/src/gate_sink.rs`。单张卡超时（默认 3600s）则 Goal 暂停并给出报告。

### Drive 写章闭环（dsh 门闩顺序）

`/goal`/`/write` 写章走 `drive.chapter`：效果确认 → 细纲门闩（修改/审计/生成正文）→
**整章一次生成正文**（不再按拍分镜）→ 整章 `body_audit`(full) → 正文门闩（修改/再审计/采纳）。
正文/细纲门闩卡片的 `context.summary` 已带上「审计总评：红/黄/绿 + 定点问题」，DSH 按卡即可
决策：**红（或黄+边界项）→ 修改；纯文风黄/绿 → 采纳**，最多改 1 次收口，勿追黄灯空转。

## 自动化门闩

- `xujing_status` / `xujing_db_query` / `xujing_exec`（auto）不打断用户；`dsh` 模式的门闩决定由 DSH 代表用户做出。
- 改 xujing 配置/模板/代码、以及 `xujing_build` 重编译：执行前须用 `ask_user_question` 征得用户同意。

## 开发

```sh
node test/xujing.test.js   # 纯逻辑单测（pwshQuote/解析/DB 只读查询）
node --check lib/*.js      # 语法检查
```

# XujingCompare

虚静（xujing）模型对照结果的 **Typecho 展示插件**。

在 xujing Web 的「模型对照」页点「导出 JSON」，把下载的 `compare-xxx.json` 导入本插件后台，即可在文章中用短代码静态渲染「同提示词多模型对照」：

- 完整 **System + User** 发送内容（默认折叠）
- 候选按 **原始 index 顺序**（不按 AI 打分排序）
- 卡片主标题用真实 **model** 名
- 默认 **单列竖排** + 紧凑间距
- 卡片工具栏：字号 A±、明/暗切换（localStorage 记忆）
- **读者投票**：0.0–10.0 总分，**主显示平均分**，票数次要；可按读者均分排序
- 后台支持 **增量合并** 多次同提示词生成结果

## 安装

1. 把整个 `XujingCompare/` 目录拷到 Typecho 的 `usr/plugins/XujingCompare/`。
2. 后台「插件」页**停用再启用** XujingCompare（更新钩子/Action 后必须重新启用）。
3. 进入后台「模型对照」菜单导入 JSON。
4. 复制列表「快照 id」，正文写入 `[xujing-compare id="快照id"]`。
5. 确保 `usr/plugins/XujingCompare/data/` 与 `data/votes/` **可写**（共享主机常见需 `chmod 777 data data/votes`；启用插件时会尝试自动建目录）。若投票提示「无法打开/创建投票文件」，多半是目录权限，不是 token 问题。

## 前台用法

```
[xujing-compare id="0f8e2c3a-xxxx"]
```

- 提示词区展示快照里的 `system`（System）与 `prompt`（User/任务）。
- 候选标题优先 `candidates[].model`。
- 默认不按 AI ranking 重排；不默认高亮「最佳」。
- 读者均分以大号数字显示；滑条 0.0–10.0 投票/改分（Cookie + IP 指纹，约 60 秒限频）。
- 工具栏「原文序 / 读者均分」可切换排序（偏好记 localStorage）。
- 展开长文后向下滚动：顶部出现与卡片一致的固定条（序号 + 模型名 + 收起），不依赖主题 sticky。

### 短代码参数

| 参数 | 说明 |
|------|------|
| `title` | 自定义标题；缺省取 user 提示词前 24 字 |
| `theme` | `light` / `dark` |
| `cols` | `1`（默认）或 `2` |
| `vote="0"` | 关闭读者投票 |
| `show` / `hide` | 白/黑名单（profile 或 model） |
| `hide_verdict="1"` | 隐藏总评 |
| `hide_scores="1"` | 隐藏 AI 评分 |
| `hide_comment="1"` | 隐藏评语 |
| `rank_by="index"` | 默认：按候选 index |
| `rank_by="score"` | 按 AI overall 降序 |
| `rank_by="snapshot"` | 按快照 ranking |
| `show_best="1"` | 高亮快照 best_index |

## 读者投票

- 数据：`data/votes/{id}.json`（与快照分离，导入/还原不丢票）
- API：`action/xujing-compare-action?do=vote`（POST）/ `do=votes`（GET）
- 防伪：页面渲染时签发 `data-xc-vote-token`（HMAC，按日滚动，绑定快照 id）；POST 带 `token` 校验。**不用** Typecho `protect()`（失败会 goBack 成 HTML 200）
- 同一访客每个候选一票，可改分（count 不重复加）
- 后台列表显示读者均分摘要；可「清投票」；删除快照时同步删投票文件
- 全局配置：`enable_vote`、可选 `vote_salt`

## 后台导入

- **新建 / 覆盖同 id**
- **增量合并到已有**：追加 candidates，保留目标 system/prompt/verdict

## 兼容性

- **Typecho 1.2+（含 1.3.x）**，命名空间 `TypechoPlugin\XujingCompare`
- 前台：HTML + CSS + 极小内联 JS（字号/主题/投票/展开固定条）
- 类名前缀 `xujing-cmp-`
- PHP 7.2+

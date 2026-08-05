//! global_crafts
use super::*;


/// 本机全局技法库：轻量目录（`global_crafts_list`）。
pub struct GlobalCraftsListTool;

impl GlobalCraftsListTool {
    /// 解析调用参数：返回 (domain, q, limit)。
    /// `summary` 仅作 LLM 意图备注，绝不作为搜索关键词。
    pub(super) fn parse_args(args: &Value) -> (String, Option<String>, usize) {
        let domain = args
            .get("domain")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(xujing_db::DOMAIN_PARAGRAPH_EFFECT)
            .to_string();
        let q = args
            .get("q")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(80)
            .clamp(1, 100) as usize;
        (domain, q, limit)
    }
}

#[async_trait]
impl Tool for GlobalCraftsListTool {
    fn name(&self) -> &str {
        "global_crafts_list"
    }

    fn description(&self) -> &str {
        "列出本机全局技法库目录（仅名称/摘要/variant 数）。强制：本章首次须无 q、limit=100 拉满目录，再从 items 挑短名单；禁止用 q 代替翻目录。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "domain": {
                    "type": "string",
                    "description": "技法域，默认 paragraph_effect；须为已注册 domain"
                },
                "q": {
                    "type": "string",
                    "description": "可选过滤。禁止用作首选发现；仅当已见全目录且用户明确要求按关键词收窄时才传"
                },
                "limit": {
                    "type": "integer",
                    "description": "返回条数上限；本章首次拉目录须 100（最大），默认 80"
                }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let (domain, q, limit) = Self::parse_args(&args);
        if !xujing_db::is_known_global_craft_domain(&domain) {
            return Err(ToolError::Message(format!(
                "未知 domain「{domain}」。已知：{}",
                xujing_db::known_global_craft_domains_csv()
            )));
        }

        let conn = xujing_db::open_global_crafts_db()
            .map_err(|e| ToolError::Message(format!("打开全局技法库失败：{e}")))?;
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        let total = repo
            .count_effects(Some(&domain), q.as_deref())
            .map_err(|e| ToolError::Message(e.to_string()))? as usize;
        let items = repo
            .list_effects_catalog(&domain, q.as_deref(), limit, 0)
            .map_err(|e| ToolError::Message(e.to_string()))?;

        if items.is_empty() {
            return Ok(ToolResult {
                summary: format!(
                    "调用了 global_crafts_list · domain={domain} · 空（库空或 q 无匹配）"
                ),
                data: serde_json::json!({
                    "domain": domain,
                    "total": total,
                    "items": [],
                }),
            });
        }

        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).take(8).collect();
        Ok(ToolResult {
            summary: format!(
                "调用了 global_crafts_list · domain={domain} · {}/{} 条：{}",
                items.len(),
                total,
                names.join("；")
            ),
            data: serde_json::json!({
                "domain": domain,
                "total": total,
                "items": items,
            }),
        })
    }
}

/// 本机全局技法库：按 id/name 读完整效果卡（`global_crafts_get`）。
pub struct GlobalCraftsGetTool;

#[async_trait]
impl Tool for GlobalCraftsGetTool {
    fn name(&self) -> &str {
        "global_crafts_get"
    }

    fn description(&self) -> &str {
        "按 id 或 name 读取全局技法完整效果卡与 variants（含 structure）。须先完成无 q 的全目录 list，再从目录点名短名单（2～5）调用；禁止未 list 猜名；选定 1 个 structure 写入该场景。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "domain": {
                    "type": "string",
                    "description": "技法域，默认 paragraph_effect"
                },
                "ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "效果卡 id 列表（可与 names 并用，合计去重后 1～5）"
                },
                "names": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "效果卡名称列表（可与 ids 并用，合计去重后 1～5）"
                }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let domain = args
            .get("domain")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(xujing_db::DOMAIN_PARAGRAPH_EFFECT);
        if !xujing_db::is_known_global_craft_domain(domain) {
            return Err(ToolError::Message(format!(
                "未知 domain「{domain}」。已知：{}",
                xujing_db::known_global_craft_domains_csv()
            )));
        }

        let ids: Vec<String> = args
            .get("ids")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let names: Vec<String> = args
            .get("names")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        // 合计去重计数：先 ids 再 names（names 可能解析出更多卡）
        let request_slots = ids.len() + names.len();
        if request_slots == 0 {
            return Err(ToolError::Message(
                "global_crafts_get 须提供 ids 和/或 names（合计 1～5 条）".into(),
            ));
        }
        if request_slots > 5 {
            return Err(ToolError::Message(format!(
                "global_crafts_get 单次最多 5 条（ids+names 合计），当前 {request_slots}"
            )));
        }

        let conn = xujing_db::open_global_crafts_db()
            .map_err(|e| ToolError::Message(format!("打开全局技法库失败：{e}")))?;
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);

        let mut found = repo
            .get_effects_by_ids(domain, &ids)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let by_name = repo
            .get_effects_by_names(domain, &names)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let mut seen: std::collections::HashSet<String> =
            found.iter().map(|e| e.effect.id.clone()).collect();
        for e in by_name {
            if seen.insert(e.effect.id.clone()) {
                found.push(e);
            }
        }
        if found.len() > 5 {
            found.truncate(5);
        }

        if found.is_empty() {
            return Ok(ToolResult {
                summary: format!("调用了 global_crafts_get · domain={domain} · 未命中"),
                data: serde_json::json!({ "domain": domain, "count": 0, "effects": [] }),
            });
        }

        let titles: Vec<String> = found
            .iter()
            .map(|e| format!("{}·{}var", e.effect.name, e.variants.len()))
            .collect();

        let effects_json: Vec<Value> = found
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.effect.id,
                    "name": e.effect.name,
                    "slug": e.effect.slug,
                    "domain": e.effect.domain,
                    "when_to_use": e.effect.when_to_use,
                    "prompt_block": e.effect.prompt_block,
                    "variants": e.variants.iter().map(|v| {
                        let factors: Value = serde_json::from_str(&v.factors_json)
                            .unwrap_or_else(|_| serde_json::json!([]));
                        serde_json::json!({
                            "label": v.label,
                            "factors": factors,
                            "structure": v.structure,
                            "example_anon": v.example_anon,
                            "fit": v.fit,
                            "avoid": v.avoid,
                        })
                    }).collect::<Vec<_>>(),
                })
            })
            .collect();

        Ok(ToolResult {
            summary: format!(
                "调用了 global_crafts_get · domain={domain} · {} 条：{}",
                found.len(),
                titles.join("；")
            ),
            data: serde_json::json!({
                "domain": domain,
                "count": found.len(),
                "effects": effects_json,
            }),
        })
    }
}

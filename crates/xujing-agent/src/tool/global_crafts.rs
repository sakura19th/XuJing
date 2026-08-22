//! global_crafts
use super::*;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// global_crafts_get 单次最大读取卡数（ids+names 合计去重后）。
pub(super) const GC_GET_MAX_SLOTS: usize = 8;
/// global_crafts_list 单次目录拉取上限。
pub(super) const GC_LIST_LIMIT_MAX: u64 = 200;
/// get 时 variants 点名上限（局部读取）。
pub(super) const GC_GET_VARIANT_LABEL_MAX: usize = 8;

/// 本机全局技法库：轻量目录（`global_crafts_list`）。
/// 持有项目库连接以便从 premise 推断基调，把 mismatch 卡沉底。
pub struct GlobalCraftsListTool {
    world_conn: Arc<Mutex<Connection>>,
    project_id: String,
}

impl GlobalCraftsListTool {
    pub fn new(world_conn: Arc<Mutex<Connection>>, project_id: impl Into<String>) -> Self {
        Self {
            world_conn,
            project_id: project_id.into(),
        }
    }

    /// 解析调用参数：返回 (domain, q, limit, tone_override)。
    /// `summary` 仅作 LLM 意图备注，绝不作为搜索关键词。
    /// `tone` 可选；缺省时从本书 premise 推断。
    pub(super) fn parse_args(args: &Value) -> (String, Option<String>, usize, Option<String>) {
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
            .clamp(1, GC_LIST_LIMIT_MAX) as usize;
        let tone = args
            .get("tone")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        (domain, q, limit, tone)
    }

    /// 从项目 premise lore 推断 comedy/drama；读库失败则 None。
    fn resolve_tone_from_premise(&self) -> Option<String> {
        let guard = self.world_conn.lock().ok()?;
        let repo = ProjectRepo::new(&guard);
        let entries = repo
            .list_lore_entries(&self.project_id, Some("premise"), 5)
            .ok()?;
        let blob: String = entries
            .iter()
            .map(|e| format!("{} {}", e.title, e.content))
            .collect::<Vec<_>>()
            .join("\n");
        xujing_db::craft_tone_from_text(&blob).map(|s| s.to_string())
    }
}

#[async_trait]
impl Tool for GlobalCraftsListTool {
    fn name(&self) -> &str {
        "global_crafts_list"
    }

    fn description(&self) -> &str {
        "列出本机全局技法库目录（名称/摘要/variant 数/tone_fit）。强制：本章首次须无 q、limit=200 拉满目录；items 含 tone_fit=match|weak|mismatch——mismatch 禁止当主卡；零 match 可跳过写「未引用」，禁止拿跑调卡硬顶。"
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
                    "description": "返回条数上限；本章首次拉目录须 200（最大），默认 80"
                },
                "tone": {
                    "type": "string",
                    "description": "可选基调覆盖（comedy/drama）；默认从本书 premise 自动推断，模型通常不必传"
                }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let (domain, q, limit, tone_arg) = Self::parse_args(&args);
        if !xujing_db::is_known_global_craft_domain(&domain) {
            return Err(ToolError::Message(format!(
                "未知 domain「{domain}」。已知：{}",
                xujing_db::known_global_craft_domains_csv()
            )));
        }

        let tone = tone_arg
            .as_deref()
            .and_then(|t| xujing_db::normalize_craft_tone(Some(t)).map(|s| s.to_string()))
            .or_else(|| self.resolve_tone_from_premise());

        let conn = match xujing_db::open_global_crafts_db_readonly() {
            Ok(Some(conn)) => conn,
            Ok(None) => {
                return Ok(ToolResult {
                    summary: format!(
                        "调用了 global_crafts_list · domain={domain} · 空（全局技法库尚未建立）"
                    ),
                    data: serde_json::json!({
                        "domain": domain,
                        "total": 0,
                        "items": [],
                        "tone": tone,
                    }),
                });
            }
            Err(e) => {
                return Ok(ToolResult {
                    summary: format!(
                        "调用了 global_crafts_list · domain={domain} · 库不可读（{e}）"
                    ),
                    data: serde_json::json!({
                        "domain": domain,
                        "total": 0,
                        "items": [],
                        "tone": tone,
                    }),
                });
            }
        };
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        let total = repo
            .count_effects(Some(&domain), q.as_deref())
            .map_err(|e| ToolError::Message(e.to_string()))? as usize;
        let items = repo
            .list_effects_catalog_toned(&domain, q.as_deref(), limit, 0, tone.as_deref())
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
                    "tone": tone,
                }),
            });
        }

        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).take(8).collect();
        let match_n = items.iter().filter(|i| i.tone_fit == "match").count();
        let mismatch_n = items.iter().filter(|i| i.tone_fit == "mismatch").count();
        let tone_note = tone
            .as_deref()
            .map(|t| format!(" · tone={t} match={match_n} mismatch={mismatch_n}"))
            .unwrap_or_default();
        Ok(ToolResult {
            summary: format!(
                "调用了 global_crafts_list · domain={domain} · {}/{} 条{tone_note}：{}",
                items.len(),
                total,
                names.join("；")
            ),
            data: serde_json::json!({
                "domain": domain,
                "total": total,
                "tone": tone,
                "items": items,
                "hint": "tone_fit=mismatch 禁止当主卡；零 match 可跳过写未引用，禁止拿跑调卡硬顶",
            }),
        })
    }
}

/// 本机全局技法库：按 id/name 读效果卡（`global_crafts_get`）。
///
/// 进程内缓存完整卡 JSON（key=`domain:id`），同会话重复 get 同一卡直接命中，
/// 避免跨章重复注入百 KB 级 payload。`/gc` 更新技法库后需重启进程才刷新缓存。
pub struct GlobalCraftsGetTool {
    /// 完整卡缓存（未按 variants 过滤的全量序列化结果）。
    /// 使用 `Arc<Value>` 使 cache hit 为 O(1) 引用计数，避免深拷贝百 KB 级 payload。
    cache: Arc<Mutex<HashMap<String, Arc<Value>>>>,
}

impl Default for GlobalCraftsGetTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalCraftsGetTool {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn cache_key(domain: &str, id: &str) -> String {
        format!("{domain}:{id}")
    }

    /// 将完整卡序列化为 JSON 对象（含全部 variants）。
    pub(super) fn serialize_effect(e: &xujing_db::GcEffectWithVariants) -> Value {
        let mut obj = serde_json::json!({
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
        });
        if let Some(profile) = parse_profile_json(&e.effect.profile_json) {
            obj["profile"] = profile;
        }
        obj
    }

    /// 按 variant label 过滤已序列化卡的 variants 数组；labels 空则原样返回。
    pub(super) fn filter_effect_json_variants(effect: &Value, labels: &[String]) -> Value {
        if labels.is_empty() {
            return effect.clone();
        }
        let wanted: Vec<String> = labels
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if wanted.is_empty() {
            return effect.clone();
        }
        let mut obj = effect.clone();
        if let Some(arr) = obj.get("variants").and_then(|v| v.as_array()) {
            let filtered: Vec<Value> = arr
                .iter()
                .filter(|v| {
                    v.get("label")
                        .and_then(|l| l.as_str())
                        .map(|l| wanted.iter().any(|w| w == l.trim()))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            obj["variants"] = Value::Array(filtered);
        }
        obj
    }

    /// 查询 + 序列化完整卡（db 连接由调用方提供；invoke 打开默认库，测试可传临时库）。
    /// `variant_labels` 空=返回全部 variants；非空=只返回 label 命中的。
    /// 按 id 先查进程缓存，未命中再读库；按 name 仍须解析后再缓存。
    pub(super) fn run_with(
        conn: &Connection,
        domain: &str,
        ids: &[String],
        names: &[String],
        variant_labels: &[String],
        cache: Option<&Mutex<HashMap<String, Arc<Value>>>>,
    ) -> Result<ToolResult, ToolError> {
        let repo = xujing_db::GlobalCraftsRepo::new(conn);

        let mut effects_json: Vec<Value> = Vec::new();
        let mut names_short: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        let push_cached = |full: &Arc<Value>,
                           effects_json: &mut Vec<Value>,
                           names_short: &mut Vec<String>,
                           variant_labels: &[String]| {
            if names_short.len() < 3 {
                if let Some(n) = full.get("name").and_then(|v| v.as_str()) {
                    names_short.push(n.to_string());
                }
            }
            effects_json.push(Self::filter_effect_json_variants(full, variant_labels));
        };

        let mut miss_ids: Vec<String> = Vec::new();
        for id in ids {
            let id = id.trim();
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let mut hit = false;
            if let Some(cache) = cache {
                if let Ok(guard) = cache.lock() {
                    let key = Self::cache_key(domain, id);
                    if let Some(cached) = guard.get(&key) {
                        push_cached(cached, &mut effects_json, &mut names_short, variant_labels);
                        hit = true;
                    }
                }
            }
            if !hit {
                miss_ids.push(id.to_string());
            }
        }

        let mut load_and_push =
            |full_row: &xujing_db::GcEffectWithVariants| -> Result<(), ToolError> {
                let full: Arc<Value> = if let Some(cache) = cache {
                    let key = Self::cache_key(domain, &full_row.effect.id);
                    let mut guard = cache.lock().map_err(|e| {
                        ToolError::Message(format!("global_crafts 缓存锁失败：{e}"))
                    })?;
                    if let Some(cached) = guard.get(&key) {
                        Arc::clone(cached)
                    } else {
                        let arc = Arc::new(Self::serialize_effect(full_row));
                        guard.insert(key, Arc::clone(&arc));
                        arc
                    }
                } else {
                    Arc::new(Self::serialize_effect(full_row))
                };
                push_cached(&full, &mut effects_json, &mut names_short, variant_labels);
                Ok(())
            };

        if !miss_ids.is_empty() {
            let found = repo
                .get_effects_by_ids(domain, &miss_ids)
                .map_err(|e| ToolError::Message(e.to_string()))?;
            for e in &found {
                load_and_push(e)?;
            }
        }

        if !names.is_empty() {
            let by_name = repo
                .get_effects_by_names(domain, names)
                .map_err(|e| ToolError::Message(e.to_string()))?;
            for e in &by_name {
                if !seen.insert(e.effect.id.clone()) {
                    continue;
                }
                load_and_push(e)?;
            }
        }

        if effects_json.len() > GC_GET_MAX_SLOTS {
            effects_json.truncate(GC_GET_MAX_SLOTS);
        }

        if effects_json.is_empty() {
            return Ok(ToolResult {
                summary: format!("调用了 global_crafts_get · domain={domain} · 未命中"),
                data: serde_json::json!({ "domain": domain, "count": 0, "effects": [] }),
            });
        }

        let filtered_note = if variant_labels.is_empty() {
            String::new()
        } else {
            format!(" · variants={}", variant_labels.join(","))
        };

        Ok(ToolResult {
            summary: format!(
                "调用了 global_crafts_get · domain={domain} · {} 条：{}{filtered_note}",
                effects_json.len(),
                names_short.join("；")
            ),
            data: serde_json::json!({
                "domain": domain,
                "count": effects_json.len(),
                "profile_note": "各卡 profile 为结构化参考（框架/参数/节奏），含专名与原文时禁止照抄，须改写为本项目内容。",
                "variants_note": if variant_labels.is_empty() {
                    "未传 variants：返回卡内全部 variants。优先用 variants 点名 1～3 个 label 做局部读取，减少上下文。"
                } else {
                    "已按 variants 过滤；未命中 label 的 variant 已省略。"
                },
                "effects": effects_json,
            }),
        })
    }
}

/// 解析效果卡的 profile_json；空串/空对象/空数组/null 视为无结构化参考，返回 None。
pub(super) fn parse_profile_json(raw: &str) -> Option<Value> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return None;
    };
    match &v {
        Value::Null => None,
        Value::Object(m) if m.is_empty() => None,
        Value::Array(a) if a.is_empty() => None,
        Value::String(s) if s.trim().is_empty() => None,
        _ => Some(v),
    }
}

#[async_trait]
impl Tool for GlobalCraftsGetTool {
    fn name(&self) -> &str {
        "global_crafts_get"
    }

    fn description(&self) -> &str {
        "按 id 或 name 读取全局技法效果卡与 variants（含 structure），并返回各卡 profile 结构化参考。须先完成无 q 的全目录 list，再从目录点名短名单（2～8）调用；一次可多读几张类似卡对照选型，上限内尽量给全；禁止未 list 猜名。优先传 variants（1～3 个 label）做局部读取，避免整卡全量 variants 灌入上下文；不传则返回全部 variants。每场景选定 1 张主卡 structure 写入该场景；可按需再读 1~3 张辅卡组合局部手法，禁止把多套完整 structure 机械拼装成四不像。profile 仅作结构/节奏参考，含专名或原文禁止照抄。同会话重复 get 同一卡由进程缓存，不重复读库。"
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
                    "description": "效果卡 id 列表（可与 names 并用，合计去重后 1～8）"
                },
                "names": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "效果卡名称列表（可与 ids 并用，合计去重后 1～8）"
                },
                "variants": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "可选：按 variant label 局部读取（精确匹配，1～8）；优先点名 1～3 个最相关 label，禁止无必要整卡全量。不传或空=返回全部 variants"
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
        let variant_labels: Vec<String> = args
            .get("variants")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .take(GC_GET_VARIANT_LABEL_MAX)
                    .collect()
            })
            .unwrap_or_default();

        // 合计去重计数：先 ids 再 names（names 可能解析出更多卡）
        let request_slots = ids.len() + names.len();
        if request_slots == 0 {
            return Err(ToolError::Message(
                "global_crafts_get 须提供 ids 和/或 names（合计 1～8 条）".into(),
            ));
        }
        if request_slots > GC_GET_MAX_SLOTS {
            return Err(ToolError::Message(format!(
                "global_crafts_get 单次最多 {} 条（ids+names 合计），当前 {request_slots}",
                GC_GET_MAX_SLOTS
            )));
        }

        let conn = match xujing_db::open_global_crafts_db_readonly() {
            Ok(Some(conn)) => conn,
            Ok(None) => {
                return Err(ToolError::Message("全局技法库尚未建立，无卡可读".into()));
            }
            Err(e) => {
                return Err(ToolError::Message(format!("打开全局技法库失败：{e}")));
            }
        };
        Self::run_with(
            &conn,
            domain,
            &ids,
            &names,
            &variant_labels,
            Some(&self.cache),
        )
    }
}

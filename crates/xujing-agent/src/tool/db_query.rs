//! db_query
use super::*;

/// 真实只读查询：白名单 scope，禁止任意 SQL。
pub struct DbQueryTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    /// 当前 agent 线程（与 TUI `/agent` 同步），供 scope=schema 默认使用。
    agent_id: Arc<Mutex<String>>,
}

impl DbQueryTool {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        project_id: impl Into<String>,
        agent_id: Arc<Mutex<String>>,
    ) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
            agent_id,
        }
    }

    pub(super) fn current_agent(&self) -> String {
        self.agent_id
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "main".into())
    }
}

/// 按空白拆分查询词（去空）。多关键词查询（如「废弃疗养院 D级 新人副本 规则」）
/// 任一分词命中任一匹配字段即视为命中（OR 语义），避免整体子串匹配必然无匹配。
fn split_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|t| t.to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// 查询词是否命中任一字段（空词视为恒真）。
fn terms_match(terms: &[String], fields: &[&str]) -> bool {
    terms
        .iter()
        .any(|t| fields.iter().any(|f| f.contains(t.as_str())))
}

#[async_trait]
impl Tool for DbQueryTool {
    fn name(&self) -> &str {
        "db_query"
    }

    fn description(&self) -> &str {
        "只读查世界库。scope=scenes|characters|lore|outline*|chapters|shuangdian|world_delta|relationships|events|reverse|crafts_custom|reverse_custom|summary 查内容（reverse/自定义表仅用户要求参考蓝本或自定义提取时查）；scope=schema|schema_all 查本线程可写字段（先查再写拟写入块）。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "scope": {
                    "type": "string",
                    "enum": ["scenes", "characters", "lore", "outline", "outline_master", "outline_volumes", "outline_chapters", "chapters", "shuangdian", "world_delta", "relationships", "events", "reverse", "reverse_payloads", "crafts_custom", "custom_craft", "reverse_custom", "custom_reverse", "summary", "schema", "schema_all"],
                    "description": "查询范围；reverse=逆向蓝本（按需）；crafts_custom/custom_craft=自定义技法笔记；reverse_custom/custom_reverse=自定义逆向笔记（仅用户要求参考自定义提取时查）；chapters 可用 query=章号或1-10区间；schema=单 entity 字段；schema_all=本线程全部可写 entity；summary=场景+角色概览"
                },
                "query": { "type": "string", "description": "标题/名称关键词，可空；schema 时也可作 entity 名；chapters 时可为章号或起止如 1-10" },
                "entity": { "type": "string", "description": "scope=schema 时指定 entity（如 character、outline_volume）" },
                "agent": { "type": "string", "description": "schema 用的线程名；缺省用当前 /agent 线程" },
                "limit": { "type": "integer", "description": "最多返回条数，默认 8，上限 20；chapters 上限 30" }
            },
            "required": ["scope"]
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let scope = args
            .get("scope")
            .and_then(|v| v.as_str())
            .unwrap_or("summary");
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let limit_cap = if scope == "chapters" { 30 } else { 20 };
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(8)
            .clamp(1, limit_cap as u64) as usize;

        if scope == "schema" || scope == "schema_all" {
            let agent = args
                .get("agent")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.current_agent());
            let entity = args
                .get("entity")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    if scope == "schema" && !query.is_empty() {
                        Some(query.as_str())
                    } else {
                        None
                    }
                });
            let text = if scope == "schema_all" {
                xujing_db::schema_query_text(&agent, None)
            } else {
                xujing_db::schema_query_text(&agent, entity)
            };
            return Ok(ToolResult {
                summary: text,
                data: Value::Null,
            });
        }

        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let pid = &self.project_id;
        // body 线程：世界状态按写作指针章截断，避免 db_query 把后续章更新读出来。
        let as_of_before = if self.current_agent() == "body" {
            repo.ensure_writing_state(pid)
                .ok()
                .map(|s| s.current_chapter_no)
                .filter(|&n| n >= 1)
        } else {
            None
        };

        let summary = match scope {
            "scenes" => {
                let scenes = repo
                    .list_scenes(pid)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let terms = split_terms(&query);
                let lines: Vec<String> = scenes
                    .into_iter()
                    .filter(|s| query.is_empty() || terms_match(&terms, &[&s.name, &s.description]))
                    .take(limit)
                    .map(|s| format!("· {}：{}", s.name, clip(&s.description, 200)))
                    .collect();
                if lines.is_empty() {
                    format!("调用了 db_query · scenes：无匹配")
                } else {
                    format!(
                        "调用了 db_query · scenes（{}）：\n{}",
                        lines.len(),
                        lines.join("\n")
                    )
                }
            }
            "characters" => {
                let chars = repo
                    .list_characters_with_state_before(pid, as_of_before)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let terms = split_terms(&query);
                let lines: Vec<String> = chars
                    .into_iter()
                    .filter(|c| {
                        query.is_empty()
                            || terms_match(&terms, &[&c.character.name, &c.character.description])
                    })
                    .take(limit)
                    .map(|c| {
                        let state = if c.current_state.is_empty() {
                            String::new()
                        } else {
                            format!("｜状态：{}", clip(&c.current_state, 80))
                        };
                        format!(
                            "· {}：{}{}",
                            c.character.name,
                            clip(&c.character.description, 200),
                            state
                        )
                    })
                    .collect();
                if lines.is_empty() {
                    format!("调用了 db_query · characters：无匹配")
                } else {
                    format!(
                        "调用了 db_query · characters（{}）：\n{}",
                        lines.len(),
                        lines.join("\n")
                    )
                }
            }
            "lore" => {
                let lore = repo
                    .list_lore_entries(pid, None, 50)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let terms = split_terms(&query);
                let lines: Vec<String> = lore
                    .into_iter()
                    .filter(|e| {
                        query.is_empty()
                            || terms_match(&terms, &[&e.title, &e.content, &e.entry_type])
                    })
                    .take(limit)
                    .map(|e| {
                        format!(
                            "· [{}] {}：{}",
                            e.entry_type,
                            e.title,
                            clip(&e.content, 400)
                        )
                    })
                    .collect();
                if lines.is_empty() {
                    format!("调用了 db_query · lore：无匹配")
                } else {
                    format!(
                        "调用了 db_query · lore（{}）：\n{}",
                        lines.len(),
                        lines.join("\n")
                    )
                }
            }
            "outline" | "outline_master" | "outline_volumes" | "outline_chapters" => {
                let block = match scope {
                    "outline_master" => {
                        let docs = repo
                            .list_outline_docs(pid)
                            .map_err(|e| ToolError::Message(e.to_string()))?;
                        let Some(doc) = docs.into_iter().next() else {
                            return Ok(ToolResult {
                                summary: "调用了 db_query · outline_master：尚无大纲文档".into(),
                                data: serde_json::json!({}),
                            });
                        };
                        if let Some(m) = repo
                            .get_outline_master(&doc.id)
                            .map_err(|e| ToolError::Message(e.to_string()))?
                        {
                            format!(
                                "一句话：{}\n主旨：{}\n主要矛盾：{}\n结局：{} / {}\n脉络：{}\n结构：{}",
                                m.one_liner,
                                m.theme,
                                clip(&m.conflict_primary, 200),
                                m.ending_type,
                                clip(&m.ending_detail, 200),
                                clip(&m.development_arc, 200),
                                clip(&m.structure_json, 300)
                            )
                        } else {
                            "总纲尚未写入".into()
                        }
                    }
                    "outline_volumes" => {
                        let docs = repo
                            .list_outline_docs(pid)
                            .map_err(|e| ToolError::Message(e.to_string()))?;
                        let Some(doc) = docs.into_iter().next() else {
                            return Ok(ToolResult {
                                summary: "调用了 db_query · outline_volumes：尚无大纲文档".into(),
                                data: serde_json::json!({}),
                            });
                        };
                        let vols = repo
                            .list_outline_volumes(&doc.id)
                            .map_err(|e| ToolError::Message(e.to_string()))?;
                        let lines: Vec<_> = vols
                            .into_iter()
                            .take(limit)
                            .map(|v| {
                                format!(
                                    "· 第{}卷 {}：主旨={} | 作用={} | 冲突={}",
                                    v.volume_no,
                                    v.title,
                                    clip(&v.theme, 80),
                                    clip(&v.role_in_book, 80),
                                    clip(&v.core_conflict, 120)
                                )
                            })
                            .collect();
                        if lines.is_empty() {
                            "卷纲尚未写入".into()
                        } else {
                            lines.join("\n")
                        }
                    }
                    "outline_chapters" => {
                        let docs = repo
                            .list_outline_docs(pid)
                            .map_err(|e| ToolError::Message(e.to_string()))?;
                        let Some(doc) = docs.into_iter().next() else {
                            return Ok(ToolResult {
                                summary: "调用了 db_query · outline_chapters：尚无大纲文档".into(),
                                data: serde_json::json!({}),
                            });
                        };
                        let mut chs = repo
                            .list_outline_chapters(&doc.id)
                            .map_err(|e| ToolError::Message(e.to_string()))?;
                        // query 为章号/区间（如 15-18）时按章号过滤，否则维持 take(limit) 截断
                        let focus_nos = parse_chapter_nos_from_text(&query);
                        if !focus_nos.is_empty() {
                            chs.retain(|c| focus_nos.contains(&c.chapter_no));
                        }
                        let lines: Vec<_> = chs
                            .into_iter()
                            .take(limit)
                            .map(|c| {
                                format!(
                                    "· 第{}章 id:{}：{} | {} | {}",
                                    c.chapter_no,
                                    c.id,
                                    clip(&c.core_event, 120),
                                    clip(&c.emotion_arc, 60),
                                    clip(&c.ending_hook, 60)
                                )
                            })
                            .collect();
                        let summary = if lines.is_empty() {
                            "调用了 db_query · outline_chapters：章纲尚未写入".into()
                        } else {
                            format!("调用了 db_query · outline_chapters：\n{}", lines.join("\n"))
                        };
                        return Ok(ToolResult {
                            summary,
                            data: serde_json::json!({}),
                        });
                    }
                    _ => repo
                        .render_outline_full_block(pid)
                        .map_err(|e| ToolError::Message(e.to_string()))?,
                };
                let filtered = if query.is_empty() || block.contains(&query) {
                    clip(&block, 6000)
                } else {
                    format!(
                        "（关键词「{query}」未命中摘要片段）\n{}",
                        clip(&block, 2000)
                    )
                };
                format!("调用了 db_query · {scope}：\n{filtered}")
            }
            "events" => {
                let events = repo
                    .list_recent_events_before(pid, as_of_before, limit)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let lines: Vec<_> = events
                    .into_iter()
                    .filter(|e| query.is_empty() || e.description.contains(&query))
                    .map(|e| format!("· {}", clip(&e.description, 200)))
                    .collect();
                if lines.is_empty() {
                    format!("调用了 db_query · events：无匹配")
                } else {
                    format!(
                        "调用了 db_query · events（{}）：\n{}",
                        lines.len(),
                        lines.join("\n")
                    )
                }
            }
            "chapters" => {
                let all = repo
                    .list_chapters_for_reader(pid)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                // body：最多读到当前写作指针章，禁止拉后续章正文当上下文。
                let all: Vec<_> = if let Some(max_ch) = as_of_before {
                    all.into_iter().filter(|c| c.chapter_no <= max_ch).collect()
                } else {
                    all
                };
                if all.is_empty() {
                    "调用了 db_query · chapters：尚无已写正文".into()
                } else {
                    // 优先按章号解析（支持 第N章 / 区间 / 列举 / 中文数字），
                    // 修复「第1章 规则已加载」这类含章号的标题串查询无匹配的问题。
                    let nos: Vec<i64> = parse_chapter_nos_from_text(&query);
                    let filtered: Vec<_> = all
                        .into_iter()
                        .filter(|c| {
                            if !nos.is_empty() {
                                nos.contains(&c.chapter_no)
                            } else if !query.is_empty() {
                                c.title.contains(&query) || c.body.contains(&query)
                            } else {
                                true
                            }
                        })
                        .take(if nos.is_empty() && query.is_empty() {
                            limit.min(3)
                        } else {
                            limit
                        })
                        .collect();
                    if filtered.is_empty() {
                        format!("调用了 db_query · chapters：无匹配（query={query}）")
                    } else {
                        let lines: Vec<_> = filtered
                            .iter()
                            .map(|c| {
                                format!(
                                    "======== 第{}章 {}（{} · {}字）========\n{}",
                                    c.chapter_no,
                                    if c.title.is_empty() {
                                        "未命名"
                                    } else {
                                        &c.title
                                    },
                                    c.status,
                                    c.word_count,
                                    clip(&c.body, 2500)
                                )
                            })
                            .collect();
                        format!(
                            "调用了 db_query · chapters（{}）：\n{}",
                            lines.len(),
                            lines.join("\n\n")
                        )
                    }
                }
            }
            "shuangdian" => {
                let mut parts = Vec::new();
                if let Ok(Some((title, block))) = repo.latest_shuangdian_craft_prompt(pid) {
                    parts.push(format!("【技法 · {title}】\n{}", clip(&block, 2000)));
                }
                if let Ok(docs) = repo.list_outline_docs(pid) {
                    if let Some(doc) = docs.into_iter().next() {
                        if let Ok(vols) = repo.list_outline_volumes(&doc.id) {
                            let vol_lines: Vec<_> = vols
                                .into_iter()
                                .filter(|v| {
                                    query.is_empty()
                                        || v.title.contains(&query)
                                        || v.shuangdian_json.contains(&query)
                                })
                                .take(limit)
                                .map(|v| {
                                    format!(
                                        "· 第{}卷 {}：{}",
                                        v.volume_no,
                                        v.title,
                                        clip(&v.shuangdian_json, 400)
                                    )
                                })
                                .collect();
                            if !vol_lines.is_empty() {
                                parts.push(format!("【卷爽点】\n{}", vol_lines.join("\n")));
                            }
                        }
                        if let Ok(chs) = repo.list_outline_chapters(&doc.id) {
                            let ch_lines: Vec<_> = chs
                                .into_iter()
                                .filter(|c| {
                                    !c.shuangdian.trim().is_empty()
                                        && (query.is_empty()
                                            || c.shuangdian.contains(&query)
                                            || c.title.contains(&query))
                                })
                                .take(limit)
                                .map(|c| {
                                    format!(
                                        "· 第{}章 {}：{}",
                                        c.chapter_no,
                                        c.title,
                                        clip(&c.shuangdian, 200)
                                    )
                                })
                                .collect();
                            if !ch_lines.is_empty() {
                                parts.push(format!("【章爽点】\n{}", ch_lines.join("\n")));
                            }
                        }
                    }
                }
                if parts.is_empty() {
                    "调用了 db_query · shuangdian：尚无爽点数据".into()
                } else {
                    format!("调用了 db_query · shuangdian：\n{}", parts.join("\n\n"))
                }
            }
            "world_delta" => {
                let block = match as_of_before {
                    Some(ch) => repo
                        .render_world_delta_block_before(pid, ch)
                        .map_err(|e| ToolError::Message(e.to_string()))?,
                    None => repo
                        .render_world_delta_block(pid)
                        .map_err(|e| ToolError::Message(e.to_string()))?,
                };
                format!("调用了 db_query · world_delta：\n{}", clip(&block, 6000))
            }
            "relationships" => {
                let rels = repo
                    .list_relationships_before(pid, as_of_before)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let lines: Vec<_> = rels
                    .into_iter()
                    .filter(|r| {
                        query.is_empty()
                            || r.relation_type.contains(&query)
                            || r.description.contains(&query)
                            || r.label.contains(&query)
                    })
                    .take(limit)
                    .map(|r| {
                        let from_n = repo
                            .get_character_by_id(&r.from_character_id)
                            .ok()
                            .flatten()
                            .map(|c| c.name)
                            .unwrap_or_else(|| r.from_character_id.clone());
                        let to_n = repo
                            .get_character_by_id(&r.to_character_id)
                            .ok()
                            .flatten()
                            .map(|c| c.name)
                            .unwrap_or_else(|| r.to_character_id.clone());
                        format!(
                            "· {} → {}（{}）：{} {}",
                            from_n,
                            to_n,
                            r.relation_type,
                            clip(&r.description, 120),
                            if r.label.is_empty() {
                                String::new()
                            } else {
                                format!("[{}]", r.label)
                            }
                        )
                    })
                    .collect();
                if lines.is_empty() {
                    "调用了 db_query · relationships：无匹配".into()
                } else {
                    format!(
                        "调用了 db_query · relationships（{}）：\n{}",
                        lines.len(),
                        lines.join("\n")
                    )
                }
            }
            "reverse" | "reverse_payloads" | "blueprint" => {
                let block = repo
                    .render_reverse_block(pid, 6000)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let rows = repo
                    .list_reverse_payloads(pid)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let filtered = if query.is_empty() {
                    block
                } else {
                    let q = query.to_ascii_lowercase();
                    let kinds: Vec<_> = rows
                        .iter()
                        .filter(|r| {
                            r.kind.to_ascii_lowercase().contains(&q)
                                || r.source_path.to_ascii_lowercase().contains(&q)
                        })
                        .map(|r| {
                            format!(
                                "· {} · {} · updated={}",
                                r.kind, r.source_path, r.updated_at
                            )
                        })
                        .collect();
                    if kinds.is_empty() {
                        format!("无匹配 query={query}\n\n{block}")
                    } else {
                        format!("{}\n\n{block}", kinds.join("\n"))
                    }
                };
                format!("调用了 db_query · reverse：\n{filtered}")
            }
            "crafts_custom" | "custom_craft" => {
                let rows = repo
                    .list_crafts_custom(pid, limit)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                format_custom_notes_summary("crafts_custom", &rows, &query)
            }
            "reverse_custom" | "custom_reverse" => {
                let rows = repo
                    .list_reverse_custom(pid, limit)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                format_custom_notes_summary("reverse_custom", &rows, &query)
            }
            _ => {
                // summary
                let scenes = repo
                    .list_scenes(pid)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let chars = repo
                    .list_characters_with_state(pid)
                    .map_err(|e| ToolError::Message(e.to_string()))?;
                let scene_names: Vec<_> = scenes.iter().map(|s| s.name.as_str()).collect();
                let char_names: Vec<_> = chars.iter().map(|c| c.character.name.as_str()).collect();
                format!(
                    "调用了 db_query · summary：场景 [{}]；角色 [{}]",
                    scene_names.join("、"),
                    char_names.join("、")
                )
            }
        };

        Ok(ToolResult {
            summary,
            data: serde_json::json!({ "scope": scope, "query": query, "limit": limit }),
        })
    }
}

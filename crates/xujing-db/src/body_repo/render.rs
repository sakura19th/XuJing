//! render
use super::*;

impl ProjectRepo<'_> {

    pub fn render_writing_progress_block(&self, project_id: &str) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        self.render_writing_progress_block_at(project_id, st.current_chapter_no)
    }

    /// 按指定章号渲染写作进度（不改 writing_state）。
    pub fn render_writing_progress_block_at(
        &self,
        project_id: &str,
        chapter_no: i64,
    ) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        let ch_count = self.count_chapters(project_id)?;
        let items = self.list_items_with_state(project_id)?.len();
        let factions = self.list_faction_states(project_id)?.len();
        let rels = self.list_relationships(project_id)?.len();
        Ok(format!(
            "状态：{}\nactive_doc_id：{}\n目标章号：{}\nwriting_state 指针章号：{}\n当前章纲id：{}\n已写章节数：{}\n物品数：{} · 势力状态：{} · 关系：{}\nprogress：{}\n",
            st.status,
            st.active_doc_id.as_deref().unwrap_or("（无）"),
            chapter_no,
            st.current_chapter_no,
            st.current_outline_chapter_id.as_deref().unwrap_or("（无）"),
            ch_count,
            items,
            factions,
            rels,
            st.progress_json
        ))
    }

    /// polish 线程极简写作指针（仅章号，不塞世界统计）。
    pub fn render_polish_writing_block(&self, project_id: &str) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        Ok(format!(
            "当前章号：{}\nactive_doc_id：{}\n（本线程不注入世界观/大纲；入库时 chapter_no 须与此一致）\n",
            st.current_chapter_no,
            st.active_doc_id.as_deref().unwrap_or("（无）"),
        ))
    }

    /// polish：只注入当前章已入库 title+body（无章纲/细纲/世界观）。
    pub fn render_polish_chapter_block(&self, project_id: &str) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        let doc_id = st.active_doc_id.clone().or_else(|| {
            self.get_outline_state(project_id)
                .ok()
                .flatten()
                .and_then(|o| o.active_doc_id)
        });
        let Some(doc_id) = doc_id else {
            return Ok(
                "（无 active 大纲文档；请先完成大纲或 /write 指定章，或直接粘贴【正文】）".into(),
            );
        };
        let chapter_no = st.current_chapter_no;
        let Some(ch) = self.get_chapter_by_no(project_id, &doc_id, chapter_no)? else {
            return Ok(format!(
                "（第{chapter_no}章尚无已入库正文；请先 /write 写章，或粘贴【正文】覆盖）\n建议 chapter_no: {chapter_no}\n"
            ));
        };
        let title = if ch.title.is_empty() {
            "未命名"
        } else {
            ch.title.as_str()
        };
        let body = if ch.body.trim().is_empty() {
            "（正文为空；请粘贴【正文】）"
        } else {
            ch.body.as_str()
        };
        Ok(format!(
            "chapter_no: {}\noutline_chapter_id: {}\ntitle: {}\n---\n{}\n",
            ch.chapter_no, ch.outline_chapter_id, title, body
        ))
    }

    pub fn render_current_chapter_block(&self, project_id: &str) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        let doc_id = st
            .active_doc_id
            .clone()
            .or_else(|| {
                self.get_outline_state(project_id)
                    .ok()
                    .flatten()
                    .and_then(|o| o.active_doc_id)
            });
        let Some(doc_id) = doc_id else {
            return Ok("（无 active 大纲文档；请先完成大纲或 /write 指定章）".into());
        };
        let ch = if let Some(ref oid) = st.current_outline_chapter_id {
            self.get_outline_chapter(oid)?
        } else {
            self.find_outline_chapter_by_no(&doc_id, st.current_chapter_no)?
        };
        let Some(ch) = ch else {
            return Ok(format!(
                "（未找到第{}章章纲；请确认大纲章纲或 /write 章号）",
                st.current_chapter_no
            ));
        };
        let beats = self.list_beats_for_chapter(&ch.id)?;
        let mut out = format!(
            "### 第{}章 {}\n- outline_chapter_id: {}\n- core_event: {}\n- emotion_arc: {}\n- ending_hook: {}\n- conflict_type: {}\n- shuangdian: {}\n- plot_enrichment: {}\n- cast_ids: {}\n- lore_refs: {}\n- causal_from_prev: {}\n- status: {}\n",
            ch.chapter_no,
            if ch.title.is_empty() { "未命名" } else { &ch.title },
            ch.id,
            ch.core_event,
            ch.emotion_arc,
            ch.ending_hook,
            ch.conflict_type,
            ch.shuangdian,
            ch.plot_enrichment,
            ch.cast_ids_json,
            ch.lore_ref_ids_json,
            ch.causal_from_prev,
            ch.status
        );
        if beats.is_empty() {
            out.push_str("\n（本章无细纲 beats；写作卡须自行补施工要点）\n");
        } else {
            out.push_str("\n#### 细纲 beats\n");
            for b in beats {
                out.push_str(&format!(
                    "- beat {}: function={} · pace={} · words={}\n  summary: {}\n  dialogue: {}\n  description_focus: {}\n  emotion: {}\n  foreshadow: {}\n",
                    b.beat_no,
                    b.function,
                    b.pace,
                    b.word_estimate,
                    b.summary,
                    b.dialogue,
                    b.description_focus,
                    b.emotion_beat,
                    b.foreshadow_action
                ));
            }
        }
        Ok(out)
    }

    /// 按指定章号渲染章纲+细纲（同 `render_chapter_block_by_no`）。
    pub fn render_current_chapter_block_at(
        &self,
        project_id: &str,
        chapter_no: i64,
    ) -> Result<String, DbError> {
        self.render_chapter_block_by_no(project_id, chapter_no)
    }

    /// 按指定章号渲染章纲+细纲（供 body_audit 与写作指针对齐时使用）。
    pub fn render_chapter_block_by_no(
        &self,
        project_id: &str,
        chapter_no: i64,
    ) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        let doc_id = st
            .active_doc_id
            .clone()
            .or_else(|| {
                self.get_outline_state(project_id)
                    .ok()
                    .flatten()
                    .and_then(|o| o.active_doc_id)
            });
        let Some(doc_id) = doc_id else {
            return Ok(format!(
                "（无 active 大纲文档；无法加载第{chapter_no}章章纲）"
            ));
        };
        let Some(ch) = self.find_outline_chapter_by_no(&doc_id, chapter_no)? else {
            return Ok(format!(
                "（未找到第{chapter_no}章章纲；请确认大纲或传入正确 chapter_no）"
            ));
        };
        let beats = self.list_beats_for_chapter(&ch.id)?;
        let mut out = format!(
            "### 第{}章 {}\n- outline_chapter_id: {}\n- core_event: {}\n- emotion_arc: {}\n- ending_hook: {}\n- conflict_type: {}\n- shuangdian: {}\n- plot_enrichment: {}\n- cast_ids: {}\n- lore_refs: {}\n- causal_from_prev: {}\n- status: {}\n",
            ch.chapter_no,
            if ch.title.is_empty() {
                "未命名"
            } else {
                &ch.title
            },
            ch.id,
            ch.core_event,
            ch.emotion_arc,
            ch.ending_hook,
            ch.conflict_type,
            ch.shuangdian,
            ch.plot_enrichment,
            ch.cast_ids_json,
            ch.lore_ref_ids_json,
            ch.causal_from_prev,
            ch.status
        );
        if beats.is_empty() {
            out.push_str("\n（本章无细纲 beats；写作卡须自行补施工要点）\n");
        } else {
            out.push_str("\n#### 细纲 beats\n");
            for b in beats {
                out.push_str(&format!(
                    "- beat {}: function={} · pace={} · words={}\n  summary: {}\n  dialogue: {}\n  description_focus: {}\n  emotion: {}\n  foreshadow: {}\n",
                    b.beat_no,
                    b.function,
                    b.pace,
                    b.word_estimate,
                    b.summary,
                    b.dialogue,
                    b.description_focus,
                    b.emotion_beat,
                    b.foreshadow_action
                ));
            }
        }
        Ok(out)
    }

    /// 为 body_audit 组装上一章完整衔接参考（章纲+细纲 + 完整正文）。
    /// `chapter_no` 为待审章号；若 ≤1 或上章无内容则返回空串。
    pub fn render_prev_chapter_for_audit(
        &self,
        project_id: &str,
        chapter_no: i64,
    ) -> Result<String, DbError> {
        if chapter_no <= 1 {
            return Ok(String::new());
        }
        let prev_no = chapter_no - 1;
        let outline = self.render_chapter_block_by_no(project_id, prev_no)?;

        let st = self.ensure_writing_state(project_id)?;
        let doc_id = st.active_doc_id.clone().or_else(|| {
            self.get_outline_state(project_id)
                .ok()
                .flatten()
                .and_then(|o| o.active_doc_id)
        });
        let mut body = String::new();
        if let Some(doc) = doc_id {
            if let Some(ch) = self.get_chapter_by_no(project_id, &doc, prev_no)? {
                body = ch.body;
            }
        }
        if body.is_empty() {
            let row: Option<String> = self
                .conn
                .query_row(
                    "SELECT body FROM chapters WHERE project_id=?1 AND chapter_no=?2
                     ORDER BY updated_at DESC LIMIT 1",
                    rusqlite::params![project_id, prev_no],
                    |r| r.get(0),
                )
                .ok();
            if let Some(b) = row {
                body = b;
            }
        }

        if outline.trim().is_empty() && body.trim().is_empty() {
            return Ok(String::new());
        }

        let mut out = String::new();
        out.push_str(&outline);
        out.push('\n');
        if body.trim().is_empty() {
            out.push_str(&format!("#### 第{prev_no}章正文\n（尚无已写正文）\n"));
        } else {
            out.push_str(&format!("#### 第{prev_no}章正文（完整）\n{body}\n"));
        }
        Ok(out)
    }

    /// 为 body_audit 组装「再前 N 章」压缩去重对照（不含上一章；上一章走 `render_prev_chapter_for_audit`）。
    ///
    /// `lookback=3` 且审第 5 章时，注入第 1–3 章（即 `chapter_no-4 ..= chapter_no-2`）；
    /// 第 4 章由衔接全文块单独注入，避免在此重复塞全文。
    /// 每章：短名 + 章纲三要素摘要 + 正文首约 800 字 + 末约 400 字，单章约 2k 上限。
    pub fn render_earlier_chapters_for_repetition_audit(
        &self,
        project_id: &str,
        chapter_no: i64,
        lookback: u32,
    ) -> Result<String, DbError> {
        let lookback = lookback.clamp(1, 10) as i64;
        // 再前 lookback 章：… 不含上一章 (chapter_no-1)
        let to = chapter_no - 2;
        let from = chapter_no - lookback - 1;
        if to < 1 || from > to {
            return Ok(String::new());
        }
        let from = from.max(1);

        let st = self.ensure_writing_state(project_id)?;
        let doc_id = st.active_doc_id.clone().or_else(|| {
            self.get_outline_state(project_id)
                .ok()
                .flatten()
                .and_then(|o| o.active_doc_id)
        });

        let mut parts: Vec<String> = Vec::new();
        for no in from..=to {
            let (title, core, emotion, hook) = if let Some(ref doc) = doc_id {
                match self.find_outline_chapter_by_no(doc, no)? {
                    Some(ch) => (
                        if ch.title.is_empty() {
                            "未命名".into()
                        } else {
                            ch.title
                        },
                        ch.core_event,
                        ch.emotion_arc,
                        ch.ending_hook,
                    ),
                    None => ("未命名".into(), String::new(), String::new(), String::new()),
                }
            } else {
                ("未命名".into(), String::new(), String::new(), String::new())
            };

            let mut body = String::new();
            if let Some(ref doc) = doc_id {
                if let Some(ch) = self.get_chapter_by_no(project_id, doc, no)? {
                    body = ch.body;
                }
            }
            if body.is_empty() {
                let row: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT body FROM chapters WHERE project_id=?1 AND chapter_no=?2
                         ORDER BY updated_at DESC LIMIT 1",
                        rusqlite::params![project_id, no],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(b) = row {
                    body = b;
                }
            }

            if title == "未命名"
                && core.is_empty()
                && emotion.is_empty()
                && hook.is_empty()
                && body.trim().is_empty()
            {
                continue;
            }

            let body_snip = compress_chapter_body_for_repetition(&body);
            let mut block = format!(
                "======== 第{no}章 {title}（去重压缩）========\n- core_event: {}\n- emotion_arc: {}\n- ending_hook: {}\n",
                truncate_chars(&core, 200),
                truncate_chars(&emotion, 80),
                truncate_chars(&hook, 120)
            );
            if body_snip.is_empty() {
                block.push_str("#### 正文摘要\n（尚无已写正文）\n");
            } else {
                block.push_str(&format!("#### 正文摘要\n{body_snip}\n"));
            }
            // 单章上限约 2k 字
            parts.push(truncate_chars(&block, 2000));
        }

        if parts.is_empty() {
            return Ok(String::new());
        }
        let mut out = format!(
            "共 {} 章去重对照（再前，不含上一章；单章压缩）：\n\n{}",
            parts.len(),
            parts.join("\n")
        );
        // 整块约 8k
        if out.chars().count() > 8000 {
            out = truncate_chars(&out, 8000);
            out.push_str("\n…（去重对照已截断）\n");
        }
        Ok(out)
    }

    /// 用正文前缀在已入库 chapters 中反查章号（审计对齐用）。
    pub fn find_chapter_no_by_body_prefix(
        &self,
        project_id: &str,
        body: &str,
    ) -> Result<Option<i64>, DbError> {
        let needle: String = body.chars().take(120).collect();
        if needle.chars().count() < 40 {
            return Ok(None);
        }
        let mut stmt = self.conn.prepare(
            "SELECT chapter_no, body FROM chapters WHERE project_id=?1 ORDER BY chapter_no DESC",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (no, b) = r?;
            let prefix: String = b.chars().take(120).collect();
            if prefix == needle || b.starts_with(&needle) || needle.starts_with(&prefix) {
                return Ok(Some(no));
            }
        }
        Ok(None)
    }

    pub fn render_prev_chapters_block(
        &self,
        project_id: &str,
        prev_n: u32,
    ) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        self.render_prev_chapters_block_at(project_id, st.current_chapter_no, prev_n)
    }

    /// 按指定目标章号注入前文（不改 writing_state）。
    pub fn render_prev_chapters_block_at(
        &self,
        project_id: &str,
        chapter_no: i64,
        prev_n: u32,
    ) -> Result<String, DbError> {
        let st = self.ensure_writing_state(project_id)?;
        let Some(doc_id) = st.active_doc_id.clone().or_else(|| {
            self.get_outline_state(project_id)
                .ok()
                .flatten()
                .and_then(|o| o.active_doc_id)
        }) else {
            return Ok("（无前文：尚无大纲文档）".into());
        };
        let limit = prev_n.clamp(1, 50) as usize;
        let chapters =
            self.list_chapters_before(project_id, &doc_id, chapter_no, limit)?;
        if chapters.is_empty() {
            return Ok(format!(
                "（第{chapter_no}章之前尚无已写正文；可写开篇）"
            ));
        }
        let mut out = format!(
            "共注入 {} 章前文（配置上限 {}）：\n\n",
            chapters.len(),
            limit
        );
        for c in chapters {
            out.push_str(&format!(
                "======== 第{}章 {}（v{} · {}）========\n{}\n\n",
                c.chapter_no,
                if c.title.is_empty() { "未命名" } else { &c.title },
                c.version,
                c.status,
                c.body
            ));
        }
        Ok(out)
    }

    pub fn render_world_delta_block(&self, project_id: &str) -> Result<String, DbError> {
        self.render_world_delta_block_impl(project_id, None)
    }

    /// 写第 N 章 / 重写第 N 章：只注入 `source_chapter_no < N` 的世界快照，避免把后续章更新泄漏给 LLM。
    pub fn render_world_delta_block_before(
        &self,
        project_id: &str,
        before_chapter_no: i64,
    ) -> Result<String, DbError> {
        let before = before_chapter_no.max(1);
        self.render_world_delta_block_impl(project_id, Some(before))
    }

    pub(super) fn render_world_delta_block_impl(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
    ) -> Result<String, DbError> {
        let as_of_note = match before_chapter_no {
            Some(n) => format!("（截至第{n}章开写前 · 不含本章及后续更新）"),
            None => "（仅当前快照）".into(),
        };
        let mut out = format!("## 人物最新状态{as_of_note}\n");
        let chars = self.list_characters_with_state_before(project_id, before_chapter_no)?;
        if chars.is_empty() {
            out.push_str("（无）\n");
        } else {
            for c in &chars {
                let label = if c.label.is_empty() {
                    format!("角色 · {}", c.character.name)
                } else {
                    c.label.clone()
                };
                out.push_str(&format!(
                    "- {label}\n  id={} · {}\n  设定：{}\n  最新状态：{}\n",
                    c.character.id,
                    c.character.role,
                    c.character.description,
                    if c.current_state.is_empty() {
                        "（未记录）"
                    } else {
                        &c.current_state
                    }
                ));
            }
            out.push_str("\n### 本章可引用角色\n");
            for c in &chars {
                out.push_str(&format!("- {} · {}\n", c.character.name, c.character.id));
            }
        }

        out.push_str(&format!("\n## 势力最新状态{as_of_note}\n"));
        let factions = self.list_faction_states_before(project_id, before_chapter_no)?;
        let lore = self.list_lore_entries(project_id, Some("faction"), 100)?;
        let faction_lore: Vec<_> = lore
            .iter()
            .filter(|e| e.entry_type == "faction")
            .collect();
        if factions.is_empty() && faction_lore.is_empty() {
            out.push_str("（无）\n");
        } else {
            for f in &factions {
                let label = if f.label.is_empty() {
                    format!("势力 · {}", f.faction_name)
                } else {
                    f.label.clone()
                };
                out.push_str(&format!(
                    "- {label}\n  lore={}\n  现状：{}\n  立场：{}\n",
                    f.lore_entry_id.as_deref().unwrap_or("无"),
                    f.current_state,
                    f.stance
                ));
            }
            for e in faction_lore {
                if factions
                    .iter()
                    .any(|f| f.lore_entry_id.as_deref() == Some(e.id.as_str()))
                {
                    continue;
                }
                out.push_str(&format!(
                    "- [设定] {} ({})\n{}\n",
                    e.title, e.id, e.content
                ));
            }
        }

        out.push_str(&format!("\n## 物品与状态{as_of_note}\n"));
        let items = self.list_items_with_state_before(project_id, before_chapter_no)?;
        if items.is_empty() {
            out.push_str("（无）\n");
        } else {
            for it in &items {
                let label = if it.label.is_empty() {
                    format!("物品 · {}", it.item.name)
                } else {
                    it.label.clone()
                };
                let owner_name = it
                    .item
                    .owner_character_id
                    .as_ref()
                    .and_then(|oid| {
                        chars
                            .iter()
                            .find(|c| c.character.id == *oid)
                            .map(|c| c.character.name.clone())
                    })
                    .unwrap_or_else(|| {
                        it.item
                            .owner_character_id
                            .clone()
                            .unwrap_or_else(|| "无".into())
                    });
                out.push_str(&format!(
                    "- {label}\n  id={} type={} owner={}\n  描述：{}\n  状态：{} · 位置：{}\n",
                    it.item.id,
                    it.item.item_type,
                    owner_name,
                    it.item.description,
                    it.current_state,
                    it.location_note
                ));
            }
            out.push_str("\n### 本章可引用物品\n");
            for it in &items {
                out.push_str(&format!("- {} · {}\n", it.item.name, it.item.id));
            }
        }

        out.push_str(&format!("\n## 人物关系{as_of_note}\n"));
        let rels = self.list_relationships_before(project_id, before_chapter_no)?;
        if rels.is_empty() {
            out.push_str("（无）\n");
        } else {
            let name_of = |id: &str| -> String {
                chars
                    .iter()
                    .find(|c| c.character.id == id)
                    .map(|c| c.character.name.clone())
                    .unwrap_or_else(|| id.to_string())
            };
            for r in rels {
                let from_name = name_of(&r.from_character_id);
                let to_name = name_of(&r.to_character_id);
                let label = if r.label.is_empty() {
                    format!("{from_name}→{to_name} · {}", r.relation_type)
                } else {
                    r.label.clone()
                };
                out.push_str(&format!(
                    "- {label}\n  {} → {} · {} · {}\n  {}\n",
                    from_name, to_name, r.relation_type, r.status, r.description
                ));
            }
        }

        out.push_str(&format!("\n## 最近事件{as_of_note}\n"));
        let (evt_sql, evt_params_before): (&str, Option<i64>) = match before_chapter_no {
            Some(n) => (
                "SELECT COALESCE(NULLIF(title,''), description), COALESCE(event_no,0),
                        COALESCE(source_chapter_no,0), timestamp, description
                 FROM events WHERE project_id=?1
                   AND (source_chapter_no IS NULL OR source_chapter_no = 0 OR source_chapter_no < ?2)
                 ORDER BY COALESCE(event_no,0) DESC, created_at DESC LIMIT 30",
                Some(n),
            ),
            None => (
                "SELECT COALESCE(NULLIF(title,''), description), COALESCE(event_no,0),
                        COALESCE(source_chapter_no,0), timestamp, description
                 FROM events WHERE project_id=?1
                 ORDER BY COALESCE(event_no,0) DESC, created_at DESC LIMIT 30",
                None,
            ),
        };
        let mut evt_stmt = self.conn.prepare(evt_sql)?;
        let events: Vec<(String, i64, i64, String, String)> = if let Some(n) = evt_params_before {
            evt_stmt
                .query_map(rusqlite::params![project_id, n], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })?
                .filter_map(|r| r.ok())
                .collect()
        } else {
            evt_stmt
                .query_map([project_id], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })?
                .filter_map(|r| r.ok())
                .collect()
        };
        if events.is_empty() {
            out.push_str("（无）\n");
        } else {
            for (title, event_no, ch_no, ts, desc) in events {
                let head = if ch_no > 0 && event_no > 0 {
                    format!("第{ch_no}章 · 事件{event_no} · {title}")
                } else if event_no > 0 {
                    format!("事件{event_no} · {title}")
                } else {
                    format!("[{ts}] {title}")
                };
                out.push_str(&format!("- {head}\n  {desc}\n"));
            }
        }
        Ok(out)
    }
}

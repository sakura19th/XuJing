//! render
use super::*;

impl<'a> ProjectRepo<'a> {

    /// 解析活跃大纲文档 id：优先 state.active_doc_id，否则取首个大纲文档。
    pub(super) fn resolve_active_outline_doc_id(&self, project_id: &str) -> Result<Option<String>, DbError> {
        let state = self.get_outline_state(project_id)?;
        Ok(state
            .as_ref()
            .and_then(|s| s.active_doc_id.clone())
            .or_else(|| {
                self.list_outline_docs(project_id)
                    .ok()
                    .and_then(|docs| docs.into_iter().next().map(|d| d.id))
            }))
    }

    /// 渲染活跃大纲全文（供 Prompt 注入，宁详勿省）。
    pub fn render_outline_full_block(&self, project_id: &str) -> Result<String, DbError> {
        let Some(doc_id) = self.resolve_active_outline_doc_id(project_id)? else {
            return Ok("（尚无大纲文档）".into());
        };
        let Some(doc) = self.get_outline_doc(&doc_id)? else {
            return Ok("（活跃大纲文档缺失）".into());
        };
        let mut out = String::new();
        out.push_str(&self.render_outline_doc_head(&doc)?);
        out.push_str(&self.render_outline_chapters_block(&doc_id, None)?);
        out.push_str(&self.render_outline_refs_block(&doc_id)?);
        Ok(out)
    }

    /// 渲染活跃大纲全文；focus_chapters 对应章（含细纲）优先渲染在最前，
    /// 其余章按序放后，供目标章可能被整体截断的审计/上下文场景使用。
    pub fn render_outline_full_block_scoped(
        &self,
        project_id: &str,
        focus_chapters: &[i64],
    ) -> Result<String, DbError> {
        let Some(doc_id) = self.resolve_active_outline_doc_id(project_id)? else {
            return Ok("（尚无大纲文档）".into());
        };
        let Some(doc) = self.get_outline_doc(&doc_id)? else {
            return Ok("（活跃大纲文档缺失）".into());
        };
        let mut out = String::new();
        out.push_str(&self.render_outline_doc_head(&doc)?);
        out.push_str(&self.render_outline_chapters_block(&doc_id, Some(focus_chapters))?);
        out.push_str(&self.render_outline_refs_block(&doc_id)?);
        Ok(out)
    }

    /// 正文生成近端大纲：仅渲染 文档头+总纲+卷纲 + focus 章（含细纲）+ 设定引用冲突，
    /// 不渲染其它章纲/细纲（收敛正文上下文体积）。
    pub fn render_outline_full_block_near(
        &self,
        project_id: &str,
        focus_chapters: &[i64],
    ) -> Result<String, DbError> {
        let Some(doc_id) = self.resolve_active_outline_doc_id(project_id)? else {
            return Ok("（尚无大纲文档）".into());
        };
        let Some(doc) = self.get_outline_doc(&doc_id)? else {
            return Ok("（活跃大纲文档缺失）".into());
        };
        let mut out = String::new();
        out.push_str(&self.render_outline_doc_head(&doc)?);
        out.push_str(&self.render_outline_focus_chapters_block(&doc_id, focus_chapters)?);
        out.push_str(&self.render_outline_refs_block(&doc_id)?);
        Ok(out)
    }

    /// 渲染文档头 + 总纲 + 卷纲。
    pub(super) fn render_outline_doc_head(&self, doc: &OutlineDoc) -> Result<String, DbError> {
        let mut out = String::new();
        out.push_str(&format!(
            "## 大纲文档\n- id: {}\n- kind: {}\n- status: {}\n- title: {}\n- route: {}\n- platform: {}\n- word_target: {}\n- summary: {}\n- scope: {}\n- notes: {}\n\n### premise_snapshot\n{}\n\n",
            doc.id,
            doc.kind,
            doc.status,
            doc.title,
            doc.route,
            doc.platform,
            doc.word_target,
            doc.summary,
            doc.scope_json,
            doc.user_notes,
            if doc.premise_snapshot.is_empty() {
                "（空）"
            } else {
                &doc.premise_snapshot
            }
        ));
        if let Some(m) = self.get_outline_master(&doc.id)? {
            out.push_str(&format!(
                "## 总纲 · {}\n一句话主线：{}\n主旨：{}\n主要矛盾：{}\n次要矛盾：{}\n内矛盾：{}\n人际矛盾：{}\n外矛盾：{}\n结局类型：{}\n结局：{}\n\n### 发展脉络\n{}\n\n### 结构骨架\n{}\n\n硬规则摘录：\n{}\n\n",
                if doc.title.is_empty() { "未命名" } else { &doc.title },
                m.one_liner,
                m.theme,
                m.conflict_primary,
                m.conflict_secondary_json,
                m.conflict_internal,
                m.conflict_interpersonal,
                m.conflict_external,
                m.ending_type,
                m.ending_detail,
                m.development_arc,
                m.structure_json,
                m.hard_rules_excerpt
            ));
        } else {
            out.push_str(&format!(
                "## 总纲 · {}\n（尚未写入）\n\n",
                if doc.title.is_empty() { "未命名" } else { &doc.title }
            ));
        }
        let volumes = self.list_outline_volumes(&doc.id)?;
        if volumes.is_empty() {
            out.push_str("## 卷纲\n（尚未写入）\n\n");
        } else {
            out.push_str("## 卷纲\n");
            for v in &volumes {
                out.push_str(&format!(
                    "### {}（{}）\n本卷主旨：{}\n全文作用：{}\n核心冲突：{}\n阶段目标：{}\n主旨呼应：{}\n涉及角色：{}\n发展脉络：{}\n结构骨架：{}\n换地图：{}\n爽点：{}\n伏笔：{}\n势力引用：{}\n地理引用：{}\n\n",
                    format_volume_heading(v.volume_no, &v.title),
                    v.word_target,
                    v.theme,
                    v.role_in_book,
                    v.core_conflict,
                    v.stage_goal,
                    v.theme_note,
                    v.cast_json,
                    v.development_arc,
                    v.structure_json,
                    v.map_change,
                    v.shuangdian_json,
                    v.foreshadow_json,
                    v.faction_ref_ids_json,
                    v.geo_ref_ids_json
                ));
            }
        }
        Ok(out)
    }

    /// 渲染章纲；focus 指定时 focus 章（含细纲）优先，其余章按原序放后。
    pub(super) fn render_outline_chapters_block(
        &self,
        doc_id: &str,
        focus: Option<&[i64]>,
    ) -> Result<String, DbError> {
        let chapters = self.list_outline_chapters(doc_id)?;
        if chapters.is_empty() {
            return Ok("## 章纲\n（尚未写入）\n\n".into());
        }
        let (focused, rest): (Vec<_>, Vec<_>) = match focus {
            Some(nos) => {
                let mut focused = Vec::new();
                let mut rest = Vec::new();
                for c in chapters {
                    if nos.contains(&c.chapter_no) {
                        focused.push(c);
                    } else {
                        rest.push(c);
                    }
                }
                (focused, rest)
            }
            None => (Vec::new(), chapters),
        };
        let mut out = String::from("## 章纲\n");
        for c in focused.into_iter().chain(rest) {
            out.push_str(&format!(
                "- {} | 事件：{} | 情绪：{} | 钩子：{} | 冲突：{} | 爽点：{} | 因果：{} | 状态：{}\n",
                format_chapter_heading(c.chapter_no, &c.title),
                c.core_event,
                c.emotion_arc,
                c.ending_hook,
                c.conflict_type,
                c.shuangdian,
                c.causal_from_prev,
                c.status
            ));
            let beats = self.list_outline_beats(&c.id)?;
            for b in beats {
                out.push_str(&format!(
                    "  · 节{} [{}] {} | 对话：{} | 描写：{} | 节奏：{} | 字数：{}\n",
                    b.beat_no,
                    b.function,
                    b.summary,
                    b.dialogue,
                    b.description_focus,
                    b.pace,
                    b.word_estimate
                ));
            }
        }
        out.push('\n');
        Ok(out)
    }

    /// 仅渲染 focus 章（含细纲）；用于正文生成近端大纲，不渲染其它章。
    pub(super) fn render_outline_focus_chapters_block(
        &self,
        doc_id: &str,
        focus: &[i64],
    ) -> Result<String, DbError> {
        let chapters = self.list_outline_chapters(doc_id)?;
        if chapters.is_empty() {
            return Ok("## 本章章纲\n（尚未写入）\n\n".into());
        }
        let focused: Vec<_> = chapters
            .into_iter()
            .filter(|c| focus.contains(&c.chapter_no))
            .collect();
        if focused.is_empty() {
            return Ok("## 本章章纲\n（未找到目标章；可写开篇或补章纲）\n\n".into());
        }
        let mut out = String::from("## 本章章纲\n");
        for c in focused {
            out.push_str(&format!(
                "- {} | 事件：{} | 情绪：{} | 钩子：{} | 冲突：{} | 爽点：{} | 因果：{} | 状态：{}\n",
                format_chapter_heading(c.chapter_no, &c.title),
                c.core_event,
                c.emotion_arc,
                c.ending_hook,
                c.conflict_type,
                c.shuangdian,
                c.causal_from_prev,
                c.status
            ));
            let beats = self.list_outline_beats(&c.id)?;
            for b in beats {
                out.push_str(&format!(
                    "  · 节{} [{}] {} | 对话：{} | 描写：{} | 节奏：{} | 字数：{}\n",
                    b.beat_no,
                    b.function,
                    b.summary,
                    b.dialogue,
                    b.description_focus,
                    b.pace,
                    b.word_estimate
                ));
            }
        }
        out.push('\n');
        Ok(out)
    }

    /// 渲染设定引用冲突列表；无冲突返回空串。
    pub(super) fn render_outline_refs_block(&self, doc_id: &str) -> Result<String, DbError> {
        let refs = self.list_outline_refs(doc_id)?;
        let conflicts: Vec<_> = refs
            .iter()
            .filter(|r| r.conflict_status == "stale" || r.conflict_status == "conflict")
            .collect();
        if conflicts.is_empty() {
            return Ok(String::new());
        }
        let mut out = String::from("## 设定引用冲突\n");
        for r in conflicts {
            out.push_str(&format!(
                "- [{}] {}/{} ← {}/{} hash={} note={}\n",
                r.conflict_status,
                r.outline_entity,
                r.outline_row_id,
                r.source_table,
                r.source_id,
                r.source_hash,
                r.note
            ));
        }
        Ok(out)
    }

    pub fn render_outline_progress_block(&self, project_id: &str) -> Result<String, DbError> {
        let state = self.get_outline_state(project_id)?;
        match state {
            Some(s) => {
                let mut out = format!(
                    "状态：{}；active_doc：{}；进度：{}\n",
                    s.status,
                    s.active_doc_id.as_deref().unwrap_or("（无）"),
                    s.progress_json
                );
                if let Some(doc_id) = &s.active_doc_id {
                    if let Ok(Some(doc)) = self.get_outline_doc(doc_id) {
                        out.push_str(&format!(
                            "文档：{} | kind={} | status={} | platform={} | route={}\n",
                            doc.title, doc.kind, doc.status, doc.platform, doc.route
                        ));
                    }
                    let vc = self.count_outline_volumes(doc_id).unwrap_or(0);
                    let cc = self.count_outline_chapters(doc_id).unwrap_or(0);
                    let bc = self.count_outline_beats_for_doc(doc_id).unwrap_or(0);
                    out.push_str(&format!("计数：卷={vc} 章={cc} 细纲节拍={bc}\n"));
                    let refs = self.list_outline_refs(doc_id).unwrap_or_default();
                    let bad = refs
                        .iter()
                        .filter(|r| r.conflict_status != "ok")
                        .count();
                    if bad > 0 {
                        out.push_str(&format!("引用冲突/过期：{bad} 条\n"));
                    }
                }
                Ok(out)
            }
            None => Ok("（无大纲进度；可用 /agent outline 开始）".into()),
        }
    }
}

//! polish_chapter
use super::*;


/// 润色线程：按章号取已入库正文全文，或切换写作指针到第 N 章。
pub struct PolishChapterTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
}

impl PolishChapterTool {
    pub fn new(conn: Arc<Mutex<Connection>>, project_id: impl Into<String>) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
        }
    }
}

pub(super) fn polish_resolve_doc_id(
    repo: &ProjectRepo<'_>,
    project_id: &str,
) -> Result<Option<String>, ToolError> {
    let st = repo
        .ensure_writing_state(project_id)
        .map_err(|e| ToolError::Message(e.to_string()))?;
    if let Some(id) = st.active_doc_id {
        return Ok(Some(id));
    }
    Ok(repo
        .get_outline_state(project_id)
        .map_err(|e| ToolError::Message(e.to_string()))?
        .and_then(|o| o.active_doc_id))
}

#[async_trait]
impl Tool for PolishChapterTool {
    fn name(&self) -> &str {
        "polish_chapter"
    }

    fn description(&self) -> &str {
        "润色用：从库取第 N 章已入库正文全文（action=get），或切换写作指针到第 N 章并返回该章正文（action=set_current）。不返回世界观。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "chapter_no": {
                    "type": "integer",
                    "description": "章号（≥1）。缺省时 get 用当前写作指针；set_current 必须提供"
                },
                "action": {
                    "type": "string",
                    "enum": ["get", "set_current"],
                    "description": "get=只读取正文；set_current=改写作指针并返回该章正文。默认 get"
                }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("get");
        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let st = repo
            .ensure_writing_state(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?;

        let chapter_no = match args.get("chapter_no").and_then(|v| v.as_i64()) {
            Some(n) if n >= 1 => n,
            Some(_) => {
                return Err(ToolError::Message(
                    "chapter_no 须 ≥1".into(),
                ));
            }
            None if action == "set_current" => {
                return Err(ToolError::Message(
                    "set_current 必须提供 chapter_no".into(),
                ));
            }
            None => st.current_chapter_no.max(1),
        };

        if action == "set_current" {
            let mut doc_id = st.active_doc_id.clone();
            let mut outline_id = None;
            if doc_id.is_none() {
                doc_id = polish_resolve_doc_id(&repo, &self.project_id)?;
            }
            if let Some(ref did) = doc_id {
                if let Ok(Some(ch)) = repo.find_outline_chapter_by_no(did, chapter_no) {
                    outline_id = Some(ch.id);
                }
            }
            let new_st = repo
                .set_writing_chapter(
                    &self.project_id,
                    chapter_no,
                    outline_id.as_deref(),
                    doc_id.as_deref(),
                )
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let (title, body, status, word_count, outline_chapter_id) =
                load_chapter_fields(&repo, &self.project_id, doc_id.as_deref(), chapter_no)?;
            let outline_hint = if outline_id.is_some() {
                "已定位章纲"
            } else {
                "未找到对应章纲"
            };
            return Ok(ToolResult {
                summary: format!(
                    "调用了 polish_chapter · set_current → 第{chapter_no}章「{title}」· {outline_hint} · {}字",
                    word_count
                ),
                data: serde_json::json!({
                    "action": "set_current",
                    "current_chapter_no": new_st.current_chapter_no,
                    "chapter_no": chapter_no,
                    "title": title,
                    "body": body,
                    "status": status,
                    "word_count": word_count,
                    "outline_chapter_id": outline_chapter_id,
                    "outline_located": outline_id.is_some(),
                    "writing_status": new_st.status,
                }),
            });
        }

        if action != "get" {
            return Err(ToolError::Message(format!(
                "未知 action={action}；仅支持 get / set_current"
            )));
        }

        let doc_id = polish_resolve_doc_id(&repo, &self.project_id)?;
        let (title, body, status, word_count, outline_chapter_id) =
            load_chapter_fields(&repo, &self.project_id, doc_id.as_deref(), chapter_no)?;
        Ok(ToolResult {
            summary: format!(
                "调用了 polish_chapter · get 第{chapter_no}章「{title}」· {}字",
                word_count
            ),
            data: serde_json::json!({
                "action": "get",
                "chapter_no": chapter_no,
                "title": title,
                "body": body,
                "status": status,
                "word_count": word_count,
                "outline_chapter_id": outline_chapter_id,
                "pointer_chapter_no": st.current_chapter_no,
            }),
        })
    }
}

pub(super) fn load_chapter_fields(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    doc_id: Option<&str>,
    chapter_no: i64,
) -> Result<(String, String, String, i64, String), ToolError> {
    let Some(doc_id) = doc_id else {
        return Ok((
            String::new(),
            format!("（无 active 大纲文档；第{chapter_no}章无法从库加载，请粘贴【正文】）"),
            String::new(),
            0,
            String::new(),
        ));
    };
    match repo
        .get_chapter_by_no(project_id, doc_id, chapter_no)
        .map_err(|e| ToolError::Message(e.to_string()))?
    {
        Some(ch) => {
            let title = if ch.title.is_empty() {
                "未命名".into()
            } else {
                ch.title
            };
            let body = if ch.body.trim().is_empty() {
                format!("（第{chapter_no}章正文为空；请粘贴【正文】）")
            } else {
                ch.body
            };
            Ok((
                title,
                body,
                ch.status,
                ch.word_count,
                ch.outline_chapter_id,
            ))
        }
        None => Ok((
            String::new(),
            format!("（第{chapter_no}章尚无已入库正文；请先 /write 写章或粘贴【正文】）"),
            String::new(),
            0,
            String::new(),
        )),
    }
}

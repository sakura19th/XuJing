import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api/client";
import type {
  ChapterDetail,
  ChapterRevisionMeta,
  SelectionReviseDone,
} from "../types";

const ANCHOR = 200;
const MIN_CHARS = 8;

type Props = {
  chapter: ChapterDetail;
  locked: boolean;
  onUpdated: (c: ChapterDetail) => void;
  onError: (msg: string | null) => void;
  onMsg: (msg: string | null) => void;
};

type PopupState = {
  selectedText: string;
  start: number;
  end: number;
  before: string;
  after: string;
  x: number;
  y: number;
};

function sourceLabel(source: string): string {
  switch (source) {
    case "agent":
      return "Agent";
    case "web":
      return "网页";
    case "restore":
      return "恢复";
    default:
      return source;
  }
}

export function ChapterReader({
  chapter,
  locked,
  onUpdated,
  onError,
  onMsg,
}: Props) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(chapter.body);
  const [saving, setSaving] = useState(false);
  const [popup, setPopup] = useState<PopupState | null>(null);
  const [instruction, setInstruction] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [streamText, setStreamText] = useState("");
  const [result, setResult] = useState<SelectionReviseDone | null>(null);
  const [applying, setApplying] = useState(false);
  const abortRef = useRef<AbortController | null>(null);

  const [revisions, setRevisions] = useState<ChapterRevisionMeta[]>([]);
  const [selectedRevId, setSelectedRevId] = useState<string>("");
  const [previewBody, setPreviewBody] = useState<string | null>(null);
  const [previewTitle, setPreviewTitle] = useState<string | null>(null);
  const [loadingRev, setLoadingRev] = useState(false);
  const [restoring, setRestoring] = useState(false);

  const selectedMeta = revisions.find((r) => r.id === selectedRevId);
  const viewingHistorical = Boolean(
    selectedMeta && !selectedMeta.is_current && previewBody != null,
  );
  const displayBody = viewingHistorical ? previewBody! : chapter.body;
  const displayWordCount = viewingHistorical
    ? selectedMeta?.word_count ?? [...displayBody].length
    : chapter.word_count;

  const loadRevisions = useCallback(async (chapterId: string) => {
    try {
      const list = await api.chapterRevisions(chapterId);
      setRevisions(list);
      const current = list.find((r) => r.is_current) ?? list[0];
      if (current) {
        setSelectedRevId(current.id);
      } else {
        setSelectedRevId("");
      }
      setPreviewBody(null);
      setPreviewTitle(null);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  }, [onError]);

  useEffect(() => {
    setEditing(false);
    setDraft(chapter.body);
    setPopup(null);
    setInstruction("");
    setStreamText("");
    setResult(null);
    abortRef.current?.abort();
    abortRef.current = null;
    void loadRevisions(chapter.id);
    // 仅换章时重载；避免 onError 引用变化导致循环
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chapter.id]);

  useEffect(() => {
    if (!viewingHistorical) {
      setDraft(chapter.body);
    }
  }, [chapter.body, viewingHistorical]);

  const closePopup = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setPopup(null);
    setInstruction("");
    setStreamText("");
    setResult(null);
    setStreaming(false);
  }, []);

  async function onSelectRevision(revId: string) {
    setSelectedRevId(revId);
    closePopup();
    setEditing(false);
    const meta = revisions.find((r) => r.id === revId);
    if (!meta || meta.is_current) {
      setPreviewBody(null);
      setPreviewTitle(null);
      return;
    }
    setLoadingRev(true);
    onError(null);
    try {
      const detail = await api.chapterRevision(chapter.id, revId);
      setPreviewBody(detail.body);
      setPreviewTitle(detail.title);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoadingRev(false);
    }
  }

  async function restoreSelected() {
    if (!selectedRevId || !viewingHistorical) return;
    if (locked) {
      onError("CLI 占用中，无法恢复");
      return;
    }
    setRestoring(true);
    onError(null);
    try {
      const res = await api.restoreChapterRevision(chapter.id, selectedRevId);
      onUpdated(res.chapter);
      onMsg("已恢复为当前正文");
      await loadRevisions(chapter.id);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setRestoring(false);
    }
  }

  const onMouseUp = useCallback(() => {
    if (editing || streaming || viewingHistorical) return;
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || !bodyRef.current) {
      return;
    }
    const selectedText = sel.toString();
    if (!selectedText.trim()) return;
    if (!bodyRef.current.contains(sel.anchorNode) || !bodyRef.current.contains(sel.focusNode)) {
      return;
    }

    const body = chapter.body;
    let start = body.indexOf(selectedText);
    if (start < 0) {
      onError("无法在章节原文中定位选区（可能跨段空白不一致）");
      return;
    }
    const second = body.indexOf(selectedText, start + selectedText.length);
    let before = "";
    let after = "";
    if (second >= 0) {
      before = body.slice(Math.max(0, start - ANCHOR), start);
      after = body.slice(start + selectedText.length, start + selectedText.length + ANCHOR);
    } else {
      before = body.slice(Math.max(0, start - ANCHOR), start);
      after = body.slice(start + selectedText.length, start + selectedText.length + ANCHOR);
    }
    const end = start + selectedText.length;

    if ([...selectedText].length < MIN_CHARS) {
      onError(`选区过短（至少 ${MIN_CHARS} 字），请扩大选区`);
      return;
    }

    const range = sel.getRangeAt(0);
    const rect = range.getBoundingClientRect();
    const host = bodyRef.current.getBoundingClientRect();
    setResult(null);
    setStreamText("");
    setInstruction("");
    onError(null);
    setPopup({
      selectedText,
      start,
      end,
      before,
      after,
      x: Math.min(Math.max(8, rect.left - host.left), host.width - 320),
      y: rect.bottom - host.top + 8,
    });
  }, [chapter.body, editing, streaming, viewingHistorical, onError]);

  async function saveChapter() {
    if (locked) {
      onError("CLI 占用中，无法保存");
      return;
    }
    setSaving(true);
    onError(null);
    try {
      const word_count = [...draft].length;
      const res = await api.dbUpdate("chapters", chapter.id, {
        body: draft,
        word_count,
        version: chapter.version + 1,
      });
      const row = res.row;
      onUpdated({
        ...chapter,
        body: String(row.body ?? draft),
        word_count: Number(row.word_count ?? word_count),
        version: Number(row.version ?? chapter.version + 1),
      });
      setEditing(false);
      onMsg("章节已保存");
      await loadRevisions(chapter.id);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  }

  async function runRevise() {
    if (!popup || !instruction.trim()) return;
    abortRef.current?.abort();
    const ac = new AbortController();
    abortRef.current = ac;
    setStreaming(true);
    setStreamText("");
    setResult(null);
    onError(null);
    try {
      const done = await api.reviseSelection(
        chapter.id,
        {
          selected_text: popup.selectedText,
          before: popup.before,
          after: popup.after,
          instruction: instruction.trim(),
        },
        {
          signal: ac.signal,
          onMeta: () => {},
          onDelta: (text) => setStreamText((s) => s + text),
        },
      );
      setResult(done);
      if (!done.revised_fragment) {
        onError("未能解析【改后片段】，可查看下方原文后重试");
      }
    } catch (e) {
      if ((e as Error).name === "AbortError") return;
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setStreaming(false);
    }
  }

  async function acceptRevise() {
    if (!popup || !result?.revised_fragment) return;
    if (locked) {
      onError("CLI 占用中，无法写库");
      return;
    }
    setApplying(true);
    onError(null);
    try {
      const newBody =
        chapter.body.slice(0, popup.start) +
        result.revised_fragment +
        chapter.body.slice(popup.end);
      const word_count = [...newBody].length;
      const res = await api.dbUpdate("chapters", chapter.id, {
        body: newBody,
        word_count,
        version: chapter.version + 1,
      });
      const row = res.row;
      onUpdated({
        ...chapter,
        body: String(row.body ?? newBody),
        word_count: Number(row.word_count ?? word_count),
        version: Number(row.version ?? chapter.version + 1),
      });
      onMsg(`已接受改写（${result.routed_agent}）`);
      closePopup();
      await loadRevisions(chapter.id);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setApplying(false);
    }
  }

  return (
    <article className="chapter-reader">
      <h1 className="chapter-heading">
        {viewingHistorical && previewTitle
          ? `第${chapter.chapter_no}章 ${previewTitle}`
          : chapter.display_title}
      </h1>
      <p className="chapter-meta">
        {displayWordCount} 字 · {chapter.status}
        {chapter.version > 1 ? ` · v${chapter.version}` : ""}
        {viewingHistorical ? " · 历史预览" : ""}
      </p>

      {revisions.length > 0 && (
        <div className="chapter-revision-bar">
          <label>
            修改记录
            <select
              value={selectedRevId}
              disabled={loadingRev || editing}
              onChange={(e) => void onSelectRevision(e.target.value)}
            >
              {revisions.map((r) => (
                <option key={r.id} value={r.id}>
                  #{r.rev_no} · {r.created_at} · {sourceLabel(r.source)}
                  {r.is_current ? " · 当前" : ""}
                </option>
              ))}
            </select>
          </label>
          {viewingHistorical && (
            <button
              type="button"
              className="primary"
              disabled={locked || restoring || loadingRev}
              title={locked ? "CLI 占用中" : "将此版写回为当前正文"}
              onClick={() => void restoreSelected()}
            >
              {restoring ? "恢复中…" : "恢复为当前正文"}
            </button>
          )}
          {loadingRev && <span className="meta">加载中…</span>}
        </div>
      )}

      <div className="edit-actions chapter-toolbar">
        {!editing ? (
          <button
            type="button"
            disabled={locked || viewingHistorical}
            title={
              locked
                ? "CLI 占用中"
                : viewingHistorical
                  ? "请先切回当前版本再编辑"
                  : "整章手动编辑"
            }
            onClick={() => {
              closePopup();
              setDraft(chapter.body);
              setEditing(true);
              onMsg(null);
            }}
          >
            编辑
          </button>
        ) : (
          <>
            <button
              type="button"
              className="primary"
              disabled={saving || locked}
              onClick={() => void saveChapter()}
            >
              {saving ? "保存中…" : "保存"}
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={() => {
                setDraft(chapter.body);
                setEditing(false);
              }}
            >
              取消
            </button>
          </>
        )}
        {locked && <span className="meta">CLI 占用 · 只读</span>}
        {viewingHistorical && !locked && (
          <span className="meta">历史预览 · 只读</span>
        )}
        {!editing && !locked && !viewingHistorical && (
          <span className="meta">选中文字可提出 AI 改写意见</span>
        )}
      </div>

      {editing ? (
        <textarea
          className="chapter-edit-area"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          rows={24}
        />
      ) : (
        <div className="chapter-body-wrap" ref={bodyRef} onMouseUp={onMouseUp}>
          <div className="chapter-body">
            {displayBody.split(/\n{2,}/).map((para, i) => (
              <p key={i}>{para.trim()}</p>
            ))}
          </div>

          {popup && (
            <div
              className="selection-revise-popup"
              style={{ left: popup.x, top: popup.y }}
              onMouseDown={(e) => e.stopPropagation()}
            >
              <div className="selection-revise-head">
                <strong>选区改写</strong>
                <button type="button" className="linkish" onClick={closePopup}>
                  关闭
                </button>
              </div>
              <p className="selection-preview">{popup.selectedText}</p>
              <label>
                修改意见
                <textarea
                  value={instruction}
                  onChange={(e) => setInstruction(e.target.value)}
                  rows={3}
                  placeholder="例如：更有压迫感；或补一点情节因果"
                  disabled={streaming}
                />
              </label>
              <div className="edit-actions">
                <button
                  type="button"
                  className="primary"
                  disabled={streaming || !instruction.trim()}
                  onClick={() => void runRevise()}
                >
                  {streaming ? "生成中…" : "发送"}
                </button>
              </div>
              {(streamText || result) && (
                <div className="selection-revise-result">
                  {result?.modify_summary && (
                    <p className="kind">{result.modify_summary}</p>
                  )}
                  <strong>改后片段</strong>
                  <pre>{result?.revised_fragment ?? streamText}</pre>
                  {result?.craft_block && (
                    <>
                      <p className="kind">技法提示</p>
                      <pre>{result.craft_block}</pre>
                    </>
                  )}
                  {result?.revised_fragment && (
                    <div className="edit-actions" style={{ marginTop: "0.5rem" }}>
                      <button
                        type="button"
                        className="primary"
                        disabled={applying || locked}
                        onClick={() => void acceptRevise()}
                      >
                        {applying ? "写入中…" : "接受并写入"}
                      </button>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </article>
  );
}

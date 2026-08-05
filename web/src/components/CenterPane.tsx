import { useEffect, useMemo, useState } from "react";
import { api } from "../api/client";
import type {
  ChapterDetail,
  DbRowResponse,
  OutputDetail,
  Selection,
  SessionDetail,
} from "../types";
import { Markdown } from "./Markdown";
import { SettingsPanel } from "./SettingsPanel";
import { CompareWorkbench } from "./CompareWorkbench";
import { ChapterReader } from "./ChapterReader";
import { GlobalCraftsPane } from "./GlobalCraftsPane";
import { globalCraftLabel } from "../globalCraftDomains";

type Props = {
  selection: Selection;
  locked: boolean;
  onDeletedRow?: (table: string) => void;
  onComparePersisted?: () => void;
  onNewCompare?: () => void;
  onSelectGlobal?: (id: string) => void;
};

export function CenterPane({
  selection,
  locked,
  onDeletedRow,
  onComparePersisted,
  onNewCompare,
  onSelectGlobal,
}: Props) {
  const [output, setOutput] = useState<OutputDetail | null>(null);
  const [session, setSession] = useState<SessionDetail | null>(null);
  const [chapter, setChapter] = useState<ChapterDetail | null>(null);
  const [dbRow, setDbRow] = useState<DbRowResponse | null>(null);
  const [editFields, setEditFields] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    setError(null);
    setMsg(null);
    setEditing(false);
    setOutput(null);
    setSession(null);
    setChapter(null);
    setDbRow(null);
    let cancelled = false;
    (async () => {
      try {
        if (selection.kind === "output") {
          const o = await api.output(selection.id);
          if (!cancelled) setOutput(o);
        } else if (selection.kind === "session") {
          const s = await api.session(selection.id);
          if (!cancelled) setSession(s);
        } else if (selection.kind === "chapter") {
          const c = await api.chapter(selection.id);
          if (!cancelled) setChapter(c);
        } else if (selection.kind === "db") {
          const r = await api.dbRow(selection.table, selection.id);
          if (!cancelled) {
            setDbRow(r);
            const fields: Record<string, string> = {};
            for (const col of r.editable_columns) {
              const v = r.row[col];
              fields[col] =
                v === null || v === undefined
                  ? ""
                  : typeof v === "string"
                    ? v
                    : JSON.stringify(v);
            }
            setEditFields(fields);
          }
        }
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selection]);

  const title = useMemo(() => {
    switch (selection.kind) {
      case "output":
        return "叙事输出";
      case "session":
        return "会话记录";
      case "chapter":
        return chapter?.display_title ?? "阅读";
      case "db":
        return `${selection.table} / ${selection.id.slice(0, 8)}`;
      case "settings":
        return "设置";
      case "compare":
        return "模型对照";
      case "global":
        return globalCraftLabel(selection.domain);
      default:
        return "虚静";
    }
  }, [selection, chapter]);

  async function saveRow() {
    if (selection.kind !== "db" || !dbRow) return;
    try {
      const body: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(editFields)) body[k] = v;
      const res = await api.dbUpdate(selection.table, selection.id, body);
      setDbRow({ ...dbRow, row: res.row });
      setEditing(false);
      setMsg("已保存");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function deleteRow() {
    if (selection.kind !== "db") return;
    if (!confirm("确认删除此行？")) return;
    try {
      await api.dbDelete(selection.table, selection.id);
      setMsg("已删除");
      onDeletedRow?.(selection.table);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  if (selection.kind === "global") {
    return (
      <main className="center">
        <GlobalCraftsPane
          domain={selection.domain}
          selectedId={selection.id ?? null}
          onSelect={(id) => onSelectGlobal?.(id)}
        />
      </main>
    );
  }

  if (selection.kind === "compare") {
    return (
      <main className="center">
        <CompareWorkbench
          locked={locked}
          viewRunId={selection.runId}
          onPersisted={onComparePersisted}
          onNewCompare={onNewCompare}
        />
      </main>
    );
  }

  return (
    <main className="center">
      <div className="center-head">
        <h2>{title}</h2>
        {selection.kind === "output" && output && (
          <span className="meta">
            {output.created_at} · scene {output.scene_id ?? "-"}
          </span>
        )}
        {selection.kind === "session" && session && (
          <span className="meta">
            {(session.meta as { title?: string }).title} ·{" "}
            {(session.meta as { turn_count?: number }).turn_count} turns
          </span>
        )}
        {selection.kind === "chapter" && chapter && (
          <span className="meta">
            {chapter.word_count} 字 · {chapter.status}
          </span>
        )}
      </div>
      <div className="center-body">
        {error && <p className="msg error">{error}</p>}
        {msg && <p className="msg ok">{msg}</p>}

        {selection.kind === "none" && (
          <p className="empty-hint">
            从左侧选择输出、会话或阅读章节，或从右侧选择数据库行。
          </p>
        )}

        {selection.kind === "settings" && (
          <SettingsPanel locked={locked} />
        )}

        {selection.kind === "output" && output && (
          <Markdown text={output.narrative} />
        )}

        {selection.kind === "chapter" && chapter && (
          <ChapterReader
            chapter={chapter}
            locked={locked}
            onUpdated={(c) => {
              setChapter(c);
              setMsg(null);
            }}
            onError={setError}
            onMsg={setMsg}
          />
        )}

        {selection.kind === "session" && session && (
          <div className="transcript">
            {session.events.map((ev) => (
              <div key={ev.id} className={`event ${ev.kind}`}>
                <div className="kind">
                  {ev.kind} · turn {ev.turn}
                </div>
                {ev.kind === "assistant_narrative" ? (
                  <Markdown text={ev.text} />
                ) : (
                  <pre style={{ margin: 0, whiteSpace: "pre-wrap", fontFamily: "inherit" }}>
                    {ev.text}
                  </pre>
                )}
              </div>
            ))}
            {session.events.length === 0 && (
              <p className="empty-hint">无对话事件</p>
            )}
          </div>
        )}

        {selection.kind === "db" && dbRow && (
          <div>
            {!editing && (
              <>
                <pre className="row-json">
                  {JSON.stringify(prettyDbRow(dbRow.row), null, 2)}
                </pre>
                {dbRow.editable && (
                  <div className="edit-actions">
                    <button
                      type="button"
                      disabled={locked}
                      onClick={() => setEditing(true)}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      className="danger"
                      disabled={locked}
                      onClick={deleteRow}
                    >
                      删除
                    </button>
                  </div>
                )}
              </>
            )}
            {editing && (
              <div className="edit-grid">
                {dbRow.editable_columns.map((col) => (
                  <label key={col}>
                    {col}
                    <textarea
                      value={editFields[col] ?? ""}
                      onChange={(e) =>
                        setEditFields({ ...editFields, [col]: e.target.value })
                      }
                      rows={col === "narrative" || col === "content" ? 10 : 3}
                    />
                  </label>
                ))}
                <div className="edit-actions">
                  <button type="button" className="primary" onClick={saveRow}>
                    保存
                  </button>
                  <button type="button" onClick={() => setEditing(false)}>
                    取消
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </main>
  );
}

/** progress_json 等字段若是 JSON 字符串则展开，便于阅读 */
function prettyDbRow(row: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(row)) {
    if (typeof v === "string" && (k.endsWith("_json") || k === "progress_json" || k === "meta_json")) {
      try {
        out[k] = JSON.parse(v);
        continue;
      } catch {
        /* keep raw */
      }
    }
    out[k] = v;
  }
  return out;
}

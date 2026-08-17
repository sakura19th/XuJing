import { useEffect, useState } from "react";
import { api } from "../api/client";
import {
  GLOBAL_CRAFT_ENTRIES,
  type GlobalCraftDomain,
} from "../globalCraftDomains";
import type {
  ChapterListItem,
  CompareRunListItem,
  LeftTab,
  OutputItem,
  SessionItem,
} from "../types";

type Props = {
  leftTab: LeftTab;
  onLeftTab: (t: LeftTab) => void;
  globalDomain: GlobalCraftDomain | null;
  onSelectGlobalDomain: (domain: GlobalCraftDomain) => void;
  selectedOutputId: string | null;
  selectedSessionId: string | null;
  selectedChapterId: string | null;
  selectedCompareRunId: string | null;
  onSelectOutput: (id: string) => void;
  onSelectSession: (id: string) => void;
  onSelectChapter: (id: string) => void;
  onSelectCompareRun: (id: string) => void;
  onOpenSettings: () => void;
  onOpenCompare: () => void;
  settingsOpen: boolean;
  compareOpen: boolean;
  /** 跑完后刷新历史列表用。 */
  compareListTick?: number;
};

function modeLabel(mode: string): string {
  const m = mode.trim().toLowerCase();
  if (!m) return "对照";
  if (m === "free") return "自由";
  if (m === "body") return "正文";
  if (m === "polish") return "润色";
  if (m === "drive") return "Drive";
  if (m === "outline") return "大纲";
  if (m === "worldbuild") return "建设定";
  if (m === "character") return "人物";
  if (m === "shuangdian") return "爽点";
  if (m === "maintain") return "维护";
  if (m === "editor") return "编辑";
  if (m === "narrative") return "叙事";
  return mode;
}

export function LeftRail({
  leftTab,
  onLeftTab,
  globalDomain,
  onSelectGlobalDomain,
  selectedOutputId,
  selectedSessionId,
  selectedChapterId,
  selectedCompareRunId,
  onSelectOutput,
  onSelectSession,
  onSelectChapter,
  onSelectCompareRun,
  onOpenSettings,
  onOpenCompare,
  settingsOpen,
  compareOpen,
  compareListTick = 0,
}: Props) {
  const [outputs, setOutputs] = useState<OutputItem[]>([]);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [chapters, setChapters] = useState<ChapterListItem[]>([]);
  const [compareRuns, setCompareRuns] = useState<CompareRunListItem[]>([]);
  const [q, setQ] = useState("");
  const [debouncedQ, setDebouncedQ] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [exportMsg, setExportMsg] = useState<string | null>(null);

  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedQ(q), 250);
    return () => window.clearTimeout(t);
  }, [q]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        setError(null);
        if (leftTab === "outputs") {
          const list = await api.outputs(debouncedQ || undefined);
          if (!cancelled) setOutputs(list);
        } else if (leftTab === "sessions") {
          const list = await api.sessions();
          if (!cancelled) setSessions(list);
        } else if (leftTab === "chapters") {
          const list = await api.chapters();
          if (!cancelled) setChapters(list);
        } else if (leftTab === "compare") {
          const list = await api.compareList();
          if (!cancelled) setCompareRuns(list);
        }
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [leftTab, debouncedQ, compareListTick]);

  async function onExportTxt() {
    try {
      setExportMsg(null);
      setError(null);
      await api.exportChaptersTxt();
      setExportMsg("已开始下载");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <aside className="rail left-rail">
      <div className="rail-header">
        <button
          type="button"
          className={leftTab === "outputs" ? "active" : ""}
          onClick={() => onLeftTab("outputs")}
        >
          输出
        </button>
        <button
          type="button"
          className={leftTab === "sessions" ? "active" : ""}
          onClick={() => onLeftTab("sessions")}
        >
          会话
        </button>
        <button
          type="button"
          className={leftTab === "chapters" ? "active" : ""}
          onClick={() => onLeftTab("chapters")}
        >
          阅读
        </button>
        <button
          type="button"
          className={leftTab === "compare" || compareOpen ? "active" : ""}
          onClick={() => {
            onLeftTab("compare");
            onOpenCompare();
          }}
        >
          对照
        </button>
        {GLOBAL_CRAFT_ENTRIES.map((e) => (
          <button
            key={e.domain}
            type="button"
            className={
              leftTab === "global" && globalDomain === e.domain ? "active" : ""
            }
            onClick={() => {
              onLeftTab("global");
              onSelectGlobalDomain(e.domain);
            }}
          >
            {e.label}
          </button>
        ))}
      </div>
      {leftTab === "outputs" && (
        <div className="search-box">
          <input
            placeholder="搜索叙事…"
            value={q}
            onChange={(e) => setQ(e.target.value)}
          />
        </div>
      )}
      {leftTab === "chapters" && (
        <div className="chapters-toolbar">
          <button type="button" onClick={onExportTxt} disabled={chapters.length === 0}>
            导出 txt
          </button>
          {exportMsg && <span className="meta">{exportMsg}</span>}
        </div>
      )}
      {leftTab === "compare" && (
        <div className="chapters-toolbar">
          <button type="button" onClick={onOpenCompare}>
            新建对照
          </button>
        </div>
      )}
      <div className="rail-body">
        {error && <p className="msg error" style={{ padding: "0.75rem" }}>{error}</p>}
        {leftTab === "outputs" &&
          outputs.map((o) => (
            <button
              key={o.id}
              type="button"
              className={`list-item ${selectedOutputId === o.id ? "selected" : ""}`}
              onClick={() => onSelectOutput(o.id)}
            >
              <span className="title">{o.created_at}</span>
              <span className="meta">scene {o.scene_id ?? "-"}</span>
              <span className="preview">{o.preview}</span>
            </button>
          ))}
        {leftTab === "outputs" && !error && outputs.length === 0 && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            暂无输出
          </p>
        )}
        {leftTab === "sessions" &&
          sessions.map((s) => (
            <button
              key={s.id}
              type="button"
              className={`list-item ${selectedSessionId === s.id ? "selected" : ""}`}
              onClick={() => onSelectSession(s.id)}
            >
              <span className="title">{s.title || s.id.slice(0, 8)}</span>
              <span className="meta">
                {s.updated_at_fmt} · {s.turn_count} turns
              </span>
              {s.last_user_preview && (
                <span className="preview">{s.last_user_preview}</span>
              )}
            </button>
          ))}
        {leftTab === "sessions" && !error && sessions.length === 0 && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            暂无会话
          </p>
        )}
        {leftTab === "chapters" &&
          chapters.map((c) => (
            <button
              key={c.id}
              type="button"
              className={`list-item ${selectedChapterId === c.id ? "selected" : ""}`}
              onClick={() => onSelectChapter(c.id)}
            >
              <span className="title">{c.display_title}</span>
              <span className="meta">
                {c.word_count} 字 · {c.status}
              </span>
            </button>
          ))}
        {leftTab === "chapters" && !error && chapters.length === 0 && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            暂无章节正文。在 CLI 用 /write 写完并确认入库后会出现在这里。
          </p>
        )}
        {leftTab === "compare" &&
          compareRuns.map((r) => {
            const metaParts = [
              r.created_at_fmt,
              modeLabel(r.mode),
              r.chapter_no != null ? `第${r.chapter_no}章` : null,
              r.best_profile ? `最佳 ${r.best_profile}` : null,
              r.status === "failed" ? "失败" : null,
            ].filter(Boolean);
            return (
              <button
                key={r.id}
                type="button"
                className={`list-item ${selectedCompareRunId === r.id ? "selected" : ""}`}
                onClick={() => onSelectCompareRun(r.id)}
              >
                <span className="title">{metaParts[0] ?? r.id.slice(0, 8)}</span>
                <span className="meta">{metaParts.slice(1).join(" · ")}</span>
                {r.preview && <span className="preview">{r.preview}</span>}
              </button>
            );
          })}
        {leftTab === "compare" && !error && compareRuns.length === 0 && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            同一提示词并行打多个模型，再由指定审计模型定量打分。跑完后快照会出现在这里，可随时回看。
          </p>
        )}
        {leftTab === "global" && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            {GLOBAL_CRAFT_ENTRIES.find((e) => e.domain === globalDomain)?.hint ??
              "全局技法（~/.xujing/global_crafts.db）。详情见中间栏。"}
          </p>
        )}
      </div>
      <div className="rail-foot">
        <button
          type="button"
          className={compareOpen || leftTab === "compare" ? "active" : ""}
          onClick={() => {
            onLeftTab("compare");
            onOpenCompare();
          }}
        >
          对照
        </button>
        <button
          type="button"
          className={settingsOpen ? "active" : ""}
          onClick={onOpenSettings}
        >
          设置
        </button>
      </div>
    </aside>
  );
}

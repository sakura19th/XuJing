import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api/client";
import type {
  CompareCandidate,
  CompareEvent,
  CompareModeMeta,
  CompareProfile,
  CompareRunSnapshot,
  CompareScore,
} from "../types";

type Props = {
  locked: boolean;
  /** 历史快照 id；有值时只读回看，不跑 SSE。 */
  viewRunId?: string;
  onPersisted?: () => void;
  onNewCompare?: () => void;
};

type PaneState = {
  profile: string;
  model: string;
  text: string;
  done: boolean;
  error?: string | null;
  score?: CompareScore | null;
  audit_error?: string | null;
  toolSummaries?: string[];
};

const FALLBACK_MODES: CompareModeMeta[] = [
  {
    id: "body",
    label: "正文 Body",
    needs_chapter: true,
    chapter_optional: false,
    needs_task: false,
  },
  {
    id: "free",
    label: "自由提示词",
    needs_chapter: false,
    chapter_optional: false,
    needs_task: true,
  },
];

export function CompareWorkbench({
  locked,
  viewRunId,
  onPersisted,
  onNewCompare,
}: Props) {
  const viewing = !!viewRunId;
  const [profiles, setProfiles] = useState<CompareProfile[]>([]);
  const [modes, setModes] = useState<CompareModeMeta[]>(FALLBACK_MODES);
  const [defaultAuditor, setDefaultAuditor] = useState("");
  const [minG, setMinG] = useState(2);
  const [maxG, setMaxG] = useState(6);
  const [prompt, setPrompt] = useState("");
  const [system, setSystem] = useState("");
  const [mode, setMode] = useState("body");
  const [chapterNo, setChapterNo] = useState(1);
  const [useChapter, setUseChapter] = useState(false);
  const [enableTools, setEnableTools] = useState(true);
  const [selected, setSelected] = useState<string[]>([]);
  const [auditor, setAuditor] = useState("");
  const [running, setRunning] = useState(false);
  const [status, setStatus] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [panes, setPanes] = useState<PaneState[]>([]);
  const [ranking, setRanking] = useState<number[]>([]);
  const [bestIndex, setBestIndex] = useState<number | null>(null);
  const [verdict, setVerdict] = useState("");
  const [auditing, setAuditing] = useState(false);
  const [runId, setRunId] = useState<string | null>(null);
  const esRef = useRef<EventSource | null>(null);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const r = await api.compareProfiles();
        if (cancelled) return;
        setProfiles(r.profiles);
        setDefaultAuditor(r.default_auditor);
        setAuditor(r.default_auditor || r.default);
        setMinG(r.min_generators);
        setMaxG(r.max_generators);
        if (r.modes && r.modes.length > 0) {
          setModes(r.modes);
        }
        if (r.default_chapter_no && r.default_chapter_no >= 1) {
          setChapterNo(r.default_chapter_no);
        }
        if (r.mode_default) {
          setMode(r.mode_default);
          setEnableTools(r.mode_default !== "free");
        }
        const names = r.profiles.map((p) => p.name);
        const pick = names.slice(0, Math.min(2, names.length));
        setSelected(pick);
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
      esRef.current?.close();
    };
  }, []);

  const applySnapshot = useCallback((snap: CompareRunSnapshot) => {
    setPanes(
      snap.candidates.map((c: CompareCandidate) => ({
        profile: c.profile,
        model: c.model,
        text: c.text,
        done: c.done,
        error: c.error,
        score: c.score,
        audit_error: c.audit_error,
        toolSummaries: c.tool_summaries ?? [],
      })),
    );
    setRanking(snap.ranking ?? []);
    setBestIndex(
      typeof snap.best_index === "number" ? snap.best_index : null,
    );
    setVerdict(snap.verdict ?? "");
    setAuditing(!!snap.auditing);
    setStatus(snap.status);
    setRunId(snap.id);
    if (snap.mode) setMode(snap.mode);
    if (typeof snap.chapter_no === "number" && snap.chapter_no >= 1) {
      setChapterNo(snap.chapter_no);
      setUseChapter(true);
    }
    if (snap.prompt) setPrompt(snap.prompt);
    if (snap.system) setSystem(snap.system);
    if (snap.auditor) setAuditor(snap.auditor);
    if (snap.generators?.length) setSelected(snap.generators);
    if (typeof snap.enable_tools === "boolean") setEnableTools(snap.enable_tools);
    if (snap.error) setError(snap.error);
    else setError(null);
  }, []);

  useEffect(() => {
    if (!viewRunId) return;
    let cancelled = false;
    esRef.current?.close();
    setRunning(false);
    setMsg(null);
    setError(null);
    (async () => {
      try {
        const snap = await api.compareRun(viewRunId);
        if (cancelled) return;
        applySnapshot(snap);
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [viewRunId, applySnapshot]);

  // 从历史回看切回「新建对照」时清掉只读结果，避免残留。
  const wasViewingRef = useRef(false);
  useEffect(() => {
    if (viewRunId) {
      wasViewingRef.current = true;
      return;
    }
    if (!wasViewingRef.current) return;
    wasViewingRef.current = false;
    esRef.current?.close();
    setPanes([]);
    setRanking([]);
    setBestIndex(null);
    setVerdict("");
    setAuditing(false);
    setStatus("");
    setRunId(null);
    setError(null);
    setMsg(null);
    setRunning(false);
  }, [viewRunId]);

  const modeMeta = useMemo(
    () => modes.find((m) => m.id === mode) ?? FALLBACK_MODES[0],
    [modes, mode],
  );
  const showChapter =
    modeMeta.needs_chapter || (modeMeta.chapter_optional && useChapter);

  const toggleGen = (name: string) => {
    setSelected((prev) => {
      if (prev.includes(name)) return prev.filter((x) => x !== name);
      if (prev.length >= maxG) return prev;
      return [...prev, name];
    });
  };

  const onCompareEvent = useCallback((ev: CompareEvent) => {
    if (ev.type === "candidate_started") {
      setPanes((prev) => {
        const next = [...prev];
        const i = ev.index;
        if (!next[i]) {
          next[i] = {
            profile: ev.profile,
            model: "",
            text: "",
            done: false,
            toolSummaries: [],
          };
        } else {
          next[i] = {
            ...next[i],
            profile: ev.profile,
            text: "",
            done: false,
            error: null,
            toolSummaries: [],
          };
        }
        return next;
      });
      return;
    }
    if (ev.type === "candidate_delta") {
      setPanes((prev) => {
        const next = [...prev];
        if (next[ev.index]) {
          next[ev.index] = {
            ...next[ev.index],
            text: next[ev.index].text + ev.text,
          };
        }
        return next;
      });
      return;
    }
    if (ev.type === "candidate_tool") {
      setPanes((prev) => {
        const next = [...prev];
        if (next[ev.index]) {
          next[ev.index] = {
            ...next[ev.index],
            toolSummaries: [
              ...(next[ev.index].toolSummaries ?? []),
              ev.summary,
            ],
          };
        }
        return next;
      });
      return;
    }
    if (ev.type === "candidate_done") {
      setPanes((prev) => {
        const next = [...prev];
        if (next[ev.index]) {
          next[ev.index] = {
            ...next[ev.index],
            text: ev.text || next[ev.index].text,
            done: true,
            error: ev.error ?? null,
          };
        }
        return next;
      });
      return;
    }
    if (ev.type === "audit_started") {
      setAuditing(true);
      setStatus("汇总横评中…");
      return;
    }
    if (ev.type === "audit_done") {
      setAuditing(false);
      if (ev.error) {
        setError(ev.error);
        setPanes((prev) =>
          prev.map((p) =>
            p.done && !p.error
              ? { ...p, audit_error: ev.error ?? null }
              : p,
          ),
        );
        return;
      }
      setBestIndex(typeof ev.best_index === "number" ? ev.best_index : null);
      setVerdict(ev.verdict ?? "");
      if (ev.ranking && ev.ranking.length > 0) {
        setRanking(ev.ranking);
      }
      if (ev.candidates && ev.candidates.length > 0) {
        setPanes((prev) => {
          const next = [...prev];
          for (const c of ev.candidates!) {
            if (next[c.index]) {
              next[c.index] = {
                ...next[c.index],
                score: c.score,
                audit_error: null,
              };
            }
          }
          return next;
        });
      }
      return;
    }
    if (ev.type === "run_done") {
      setRanking(ev.ranking);
      setAuditing(false);
      setRunning(false);
      setStatus("done");
      // 落盘在服务端 RunDone 之后；稍后再刷左栏历史
      window.setTimeout(() => onPersisted?.(), 200);
    }
  }, [onPersisted]);

  async function startRun() {
    setError(null);
    setMsg(null);
    if (selected.length < minG || selected.length > maxG) {
      setError(`请选择 ${minG}–${maxG} 个生成模型`);
      return;
    }
    if (!auditor) {
      setError("请选择审计模型");
      return;
    }
    if (modeMeta.needs_task && !prompt.trim()) {
      setError(mode === "free" ? "自由模式提示词不能为空" : "请填写本轮任务说明");
      return;
    }
    if (modeMeta.needs_chapter && (!Number.isFinite(chapterNo) || chapterNo < 1)) {
      setError("请填写有效章号（≥1）");
      return;
    }

    esRef.current?.close();
    setRunning(true);
    setStatus("running");
    setRanking([]);
    setBestIndex(null);
    setVerdict("");
    setAuditing(false);
    setPanes(
      selected.map((name) => {
        const p = profiles.find((x) => x.name === name);
        return {
          profile: name,
          model: p?.model ?? "",
          text: "",
          done: false,
          toolSummaries: [],
        };
      }),
    );

    try {
      const { run_id } = await api.compareCreate({
        prompt: prompt.trim() || undefined,
        system: mode === "free" ? system.trim() || undefined : undefined,
        generators: selected,
        auditor,
        mode,
        chapter_no: showChapter ? chapterNo : undefined,
        enable_tools: enableTools,
      });
      setRunId(run_id);

      const es = new EventSource(`/api/compare/runs/${encodeURIComponent(run_id)}/events`);
      esRef.current = es;
      es.addEventListener("snapshot", (e) => {
        try {
          applySnapshot(JSON.parse((e as MessageEvent).data));
        } catch {
          /* ignore */
        }
      });
      es.addEventListener("compare", (e) => {
        try {
          onCompareEvent(JSON.parse((e as MessageEvent).data) as CompareEvent);
        } catch {
          /* ignore */
        }
      });
      es.onerror = () => {
        // 结束后服务端关流属正常；再拉一次快照
        es.close();
        api.compareRun(run_id)
          .then((snap) => {
            applySnapshot(snap);
            setRunning(snap.status === "running");
            if (snap.status === "done" || snap.status === "failed") {
              onPersisted?.();
            }
          })
          .catch(() => setRunning(false));
      };
    } catch (e) {
      setRunning(false);
      setStatus("");
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function saveOutputs() {
    if (!runId) return;
    setError(null);
    setMsg(null);
    try {
      const r = await api.compareSave(runId);
      setMsg(`已保存到输出 ${r.output_id.slice(0, 8)}…`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function exportRun() {
    if (!runId) return;
    setError(null);
    setMsg(null);
    try {
      const snap = await api.compareRun(runId);
      const blob = new Blob([JSON.stringify(snap, null, 2)], {
        type: "application/json;charset=utf-8",
      });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = `compare-${snap.id}.json`;
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  const ranked = useMemo(() => {
    if (ranking.length > 0) {
      return ranking
        .map((i) => ({ i, pane: panes[i] }))
        .filter((x) => x.pane);
    }
    return panes
      .map((pane, i) => ({ i, pane }))
      .filter((x) => x.pane?.score)
      .sort((a, b) => (b.pane.score?.overall ?? 0) - (a.pane.score?.overall ?? 0));
  }, [panes, ranking]);

  const headerMeta = useMemo(() => {
    if (viewing) {
      const modeName =
        modes.find((m) => m.id === mode)?.label ?? (mode || "对照快照");
      if (typeof chapterNo === "number" && chapterNo >= 1 && mode !== "free") {
        return `回看 · ${modeName} · 第${chapterNo}章`;
      }
      return `回看 · ${modeName}`;
    }
    if (mode === "free") return "自由提示词 · 定量横评";
    if (modeMeta.needs_chapter) {
      return `${modeMeta.label} · 第${chapterNo}章 · 定量横评`;
    }
    if (showChapter) {
      return `${modeMeta.label} · 第${chapterNo}章 · 定量横评`;
    }
    return `${modeMeta.label} · 定量横评`;
  }, [mode, modeMeta, chapterNo, showChapter, viewing, modes]);

  const controlsDisabled = running || viewing;

  return (
    <div className="compare-workbench">
      <div className="pane-header">
        <h2>模型对照</h2>
        <span className="meta">
          {headerMeta}
          {status ? ` · ${status}` : ""}
        </span>
        {viewing && (
          <button type="button" onClick={() => onNewCompare?.()}>
            新建对照
          </button>
        )}
      </div>
      {!viewing && (
      <div className="compare-controls">
        <div className="compare-row mode-row">
          <label className="compare-label auditor">
            模式
            <select
              value={mode}
              onChange={(e) => {
                const next = e.target.value;
                setMode(next);
                setEnableTools(next !== "free");
                const meta = modes.find((m) => m.id === next);
                if (meta?.needs_chapter) setUseChapter(true);
                else if (!meta?.chapter_optional) setUseChapter(false);
              }}
              disabled={controlsDisabled}
            >
              {modes.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.label}
                </option>
              ))}
            </select>
          </label>
          {modeMeta.chapter_optional && !modeMeta.needs_chapter && (
            <label className="compare-check">
              <input
                type="checkbox"
                checked={useChapter}
                disabled={controlsDisabled}
                onChange={(e) => setUseChapter(e.target.checked)}
              />
              指定章号
            </label>
          )}
          {showChapter && (
            <label className="compare-label auditor">
              章号
              <input
                type="number"
                min={1}
                step={1}
                value={chapterNo}
                disabled={controlsDisabled}
                onChange={(e) => setChapterNo(Math.max(1, Number(e.target.value) || 1))}
              />
            </label>
          )}
          <label className="compare-check">
            <input
              type="checkbox"
              checked={enableTools}
              disabled={controlsDisabled}
              onChange={(e) => setEnableTools(e.target.checked)}
            />
            查阅全局技法与世界库
          </label>
        </div>
        <label className="compare-label">
          {mode === "free"
            ? "提示词"
            : modeMeta.needs_task
              ? "本轮任务"
              : "补充要求（可选）"}
          <textarea
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder={
              mode === "free"
                ? "写一段夜色开场，约 400 字…"
                : modeMeta.needs_task
                  ? "例：补第1卷卷纲主冲突 / 设计主角深卡 / 润色偏动作…"
                  : "可选：额外强调（如「偏动作」「少心理」）…"
            }
            rows={modeMeta.needs_task || mode === "free" ? 4 : 2}
            disabled={controlsDisabled}
          />
        </label>
        {mode === "free" && (
          <label className="compare-label">
            自定义 system（可选，空则用内置模板）
            <textarea
              value={system}
              onChange={(e) => setSystem(e.target.value)}
              rows={2}
              disabled={controlsDisabled}
            />
          </label>
        )}
        {mode !== "free" && (
          <p className="msg">
            复用「{modeMeta.label}」真实 system + 库上下文；
            {enableTools
              ? "可调只读 tool（技法目录/效果卡/世界库），仍不写库、不拟写入、不跑审计 tool。"
              : "无工具、不写库。"}
            汇总横评不变。
          </p>
        )}
        {mode === "free" && enableTools && (
          <p className="msg">
            自由模式已开放只读 tool：可查全局技法与当前世界库；仍不写库。
          </p>
        )}
        <div className="compare-row">
          <div className="compare-gens">
            <div className="compare-label-text">
              生成模型（{selected.length}/{maxG}，至少 {minG}）
            </div>
            <div className="compare-chips">
              {profiles.map((p) => {
                const on = selected.includes(p.name);
                return (
                  <button
                    key={p.name}
                    type="button"
                    className={on ? "active" : ""}
                    disabled={controlsDisabled || (!on && selected.length >= maxG)}
                    onClick={() => toggleGen(p.name)}
                    title={p.model}
                  >
                    {p.name}
                    <span className="meta"> {p.model}</span>
                  </button>
                );
              })}
            </div>
          </div>
          <label className="compare-label auditor">
            审计模型
            <select
              value={auditor}
              onChange={(e) => setAuditor(e.target.value)}
              disabled={controlsDisabled}
            >
              {profiles.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} · {p.model}
                  {p.name === defaultAuditor ? "（默认）" : ""}
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="compare-actions">
          <button
            type="button"
            className="primary"
            disabled={running || profiles.length < minG}
            onClick={startRun}
          >
            {running
              ? auditing
                ? "汇总横评中…"
                : "生成中…"
              : "开始对照"}
          </button>
          <button
            type="button"
            disabled={!runId || running || locked}
            onClick={saveOutputs}
            title={locked ? "CLI 占用中不可写" : undefined}
          >
            保存到输出
          </button>
          <button
            type="button"
            disabled={!runId || running}
            onClick={exportRun}
            title="导出快照 JSON，可导入 Typecho 展示插件"
          >
            导出 JSON
          </button>
        </div>
        {error && <p className="msg error">{error}</p>}
        {msg && <p className="msg ok">{msg}</p>}
      </div>
      )}
      {viewing && (
        <div className="compare-controls">
          <p className="msg">
            {prompt
              ? `提示/任务：${prompt}`
              : "（无额外提示词）"}
            {auditor ? ` · 审计 ${auditor}` : ""}
          </p>
          <div className="compare-actions">
            <button
              type="button"
              disabled={!runId || locked}
              onClick={saveOutputs}
              title={locked ? "CLI 占用中不可写" : undefined}
            >
              保存到输出
            </button>
            <button type="button" disabled={!runId} onClick={exportRun}>
              导出 JSON
            </button>
          </div>
          {error && <p className="msg error">{error}</p>}
          {msg && <p className="msg ok">{msg}</p>}
        </div>
      )}

      {(auditing || verdict || ranked.some((x) => x.pane.score)) && (
        <div className="compare-ranking">
          {auditing && !verdict && (
            <p className="compare-verdict">
              <strong>汇总横评中…</strong> 全部候选已生成，正在一次送审比较。
            </p>
          )}
          {verdict && (
            <p className="compare-verdict">
              <strong>总评</strong> {verdict}
            </p>
          )}
          {ranked.length > 0 && ranked.some((x) => x.pane.score) && (
            <div className="compare-rank-row">
              <strong>排序</strong>
              {ranked.map(({ i, pane }, rank) => (
                <span
                  key={i}
                  className={
                    bestIndex === i ? "rank-chip best" : "rank-chip"
                  }
                >
                  #{rank + 1} {pane.profile}
                  {bestIndex === i ? " · 最佳" : ""}
                  {pane.score ? ` · ${pane.score.overall}` : ""}
                </span>
              ))}
            </div>
          )}
        </div>
      )}

      <div
        className="compare-panes"
        style={{
          gridTemplateColumns: `repeat(${Math.max(panes.length, 1)}, minmax(220px, 1fr))`,
        }}
      >
        {panes.length === 0 && (
          <p className="empty-hint">
            {viewing
              ? "快照为空或加载中…"
              : "选择至少两个模型并填写提示词后开始。"}
          </p>
        )}
        {panes.map((pane, i) => (
          <article
            key={`${pane.profile}-${i}`}
            className={
              bestIndex === i ? "compare-pane best" : "compare-pane"
            }
          >
            <header>
              <strong>{pane.profile}</strong>
              {bestIndex === i && <span className="best-badge">最佳</span>}
              <span className="meta">{pane.model}</span>
              {pane.score && (
                <span className="score-badge">overall {pane.score.overall}</span>
              )}
            </header>
            {pane.error && <p className="msg error">{pane.error}</p>}
            {pane.audit_error && <p className="msg error">审计：{pane.audit_error}</p>}
            {pane.toolSummaries && pane.toolSummaries.length > 0 && (
              <pre className="compare-tools" title="工具摘要，非正式正文">
                {pane.toolSummaries
                  .slice(-10)
                  .map((s) => {
                    const line = s.trim().split(/\r?\n/, 1)[0] ?? "";
                    return line.length > 160 ? `${line.slice(0, 159)}…` : line;
                  })
                  .join("\n")}
              </pre>
            )}
            {pane.score && (
              <div className="score-card">
                <div className="score-dims">
                  {pane.score.scores &&
                    Object.entries(pane.score.scores).map(([k, v]) => (
                      <span key={k}>
                        {k} {String(v)}
                      </span>
                    ))}
                </div>
                {pane.score.comment && (
                  <p className="score-comment">{pane.score.comment}</p>
                )}
              </div>
            )}
            <pre className="compare-body">{pane.text || (running ? "…" : "")}</pre>
          </article>
        ))}
      </div>
    </div>
  );
}

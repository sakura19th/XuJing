import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { api } from "./api/client";
import { parseHash, setHash } from "./hash";
import { CenterPane } from "./components/CenterPane";
import { LeftRail } from "./components/LeftRail";
import { LockBadge } from "./components/LockBadge";
import { RightRail } from "./components/RightRail";
import type { LeftTab, LockInfo, Meta, Selection } from "./types";
import "./styles/app.css";

const LEFT_KEY = "xujing.leftW";
const RIGHT_KEY = "xujing.rightW";

export default function App() {
  const [meta, setMeta] = useState<Meta | null>(null);
  const [lock, setLock] = useState<LockInfo | null>(null);
  const [selection, setSelection] = useState<Selection>(() => parseHash());
  const [leftTab, setLeftTab] = useState<LeftTab>(() => {
    const s = parseHash();
    if (s.kind === "compare") return "compare";
    if (s.kind === "global") return "global";
    return "outputs";
  });
  const [dbTable, setDbTable] = useState<string | null>(
    selection.kind === "db" ? selection.table : null,
  );
  const [leftW, setLeftW] = useState(
    () => Number(localStorage.getItem(LEFT_KEY)) || 260,
  );
  const [rightW, setRightW] = useState(
    () => Number(localStorage.getItem(RIGHT_KEY)) || 300,
  );
  const drag = useRef<"left" | "right" | null>(null);
  const appRef = useRef<HTMLDivElement>(null);
  const leftWRef = useRef(leftW);
  const rightWRef = useRef(rightW);

  const applySelection = useCallback((sel: Selection) => {
    setSelection(sel);
    setHash(sel);
    if (sel.kind === "output") setLeftTab("outputs");
    if (sel.kind === "session") setLeftTab("sessions");
    if (sel.kind === "chapter") setLeftTab("chapters");
    if (sel.kind === "compare") setLeftTab("compare");
    if (sel.kind === "global") setLeftTab("global");
    if (sel.kind === "db") setDbTable(sel.table);
  }, []);

  useEffect(() => {
    const onHash = () => setSelection(parseHash());
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  useEffect(() => {
    api.meta().then((m) => {
      setMeta(m);
      setLock(m.lock);
    });
  }, []);

  useEffect(() => {
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(`${proto}://${location.host}/ws/lock`);
    ws.onmessage = (ev) => {
      try {
        setLock(JSON.parse(ev.data));
      } catch {
        /* ignore */
      }
    };
    return () => ws.close();
  }, []);

  useEffect(() => {
    leftWRef.current = leftW;
    rightWRef.current = rightW;
  }, [leftW, rightW]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!drag.current) return;
      const el = appRef.current;
      if (drag.current === "left") {
        const w = Math.min(420, Math.max(180, e.clientX));
        leftWRef.current = w;
        el?.style.setProperty("--left-w", `${w}px`);
      } else {
        const w = Math.min(420, Math.max(180, window.innerWidth - e.clientX));
        rightWRef.current = w;
        el?.style.setProperty("--right-w", `${w}px`);
      }
    };
    const onUp = () => {
      if (drag.current === "left") {
        setLeftW(leftWRef.current);
        localStorage.setItem(LEFT_KEY, String(leftWRef.current));
      } else if (drag.current === "right") {
        setRightW(rightWRef.current);
        localStorage.setItem(RIGHT_KEY, String(rightWRef.current));
      }
      drag.current = null;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  function startDrag(side: "left" | "right") {
    drag.current = side;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
  }

  const locked = lock?.held ?? false;
  const compareMode = selection.kind === "compare";
  const [compareListTick, setCompareListTick] = useState(0);

  return (
    <div
      ref={appRef}
      className="app"
      style={
        {
          "--left-w": `${leftW}px`,
          "--right-w": compareMode ? "0px" : `${rightW}px`,
        } as CSSProperties
      }
    >
      <header className="topbar">
        <span className="brand">虚静</span>
        <span className="project">{meta?.project_name ?? "…"}</span>
        <span className="spacer" />
        <LockBadge lock={lock} />
      </header>
      <div className={`workspace ${compareMode ? "compare-mode" : ""}`}>
        <LeftRail
          leftTab={leftTab}
          onLeftTab={(t) => {
            setLeftTab(t);
            if (t === "compare") applySelection({ kind: "compare" });
          }}
          globalDomain={
            selection.kind === "global" ? selection.domain : null
          }
          onSelectGlobalDomain={(domain) =>
            applySelection({ kind: "global", domain })
          }
          selectedOutputId={selection.kind === "output" ? selection.id : null}
          selectedSessionId={selection.kind === "session" ? selection.id : null}
          selectedChapterId={selection.kind === "chapter" ? selection.id : null}
          selectedCompareRunId={
            selection.kind === "compare" ? selection.runId ?? null : null
          }
          onSelectOutput={(id) => applySelection({ kind: "output", id })}
          onSelectSession={(id) => applySelection({ kind: "session", id })}
          onSelectChapter={(id) => applySelection({ kind: "chapter", id })}
          onSelectCompareRun={(id) =>
            applySelection({ kind: "compare", runId: id })
          }
          onOpenSettings={() => applySelection({ kind: "settings" })}
          onOpenCompare={() => applySelection({ kind: "compare" })}
          settingsOpen={selection.kind === "settings"}
          compareOpen={compareMode}
          compareListTick={compareListTick}
        />
        <div
          className={`splitter ${drag.current === "left" ? "active" : ""}`}
          onMouseDown={() => startDrag("left")}
        />
        <CenterPane
          selection={selection}
          locked={locked}
          onDeletedRow={(table) => {
            setDbTable(table);
            applySelection({ kind: "none" });
          }}
          onComparePersisted={() => setCompareListTick((n) => n + 1)}
          onNewCompare={() => applySelection({ kind: "compare" })}
          onSelectGlobal={(id) => {
            const domain =
              selection.kind === "global"
                ? selection.domain
                : "paragraph_effect";
            applySelection(
              id
                ? { kind: "global", domain, id }
                : { kind: "global", domain },
            );
          }}
        />
        {!compareMode && (
          <>
            <div
              className={`splitter ${drag.current === "right" ? "active" : ""}`}
              onMouseDown={() => startDrag("right")}
            />
            <RightRail
              selectedTable={dbTable}
              selectedRowId={selection.kind === "db" ? selection.id : null}
              onSelectTable={(table) => setDbTable(table)}
              onSelectRow={(table, id) => applySelection({ kind: "db", table, id })}
            />
          </>
        )}
      </div>
    </div>
  );
}

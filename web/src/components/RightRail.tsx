import { useEffect, useRef, useState } from "react";
import { api } from "../api/client";
import type { DbPage, DbTable } from "../types";

type Props = {
  selectedTable: string | null;
  selectedRowId: string | null;
  onSelectTable: (table: string) => void;
  onSelectRow: (table: string, id: string) => void;
};

export function RightRail({
  selectedTable,
  selectedRowId,
  onSelectTable,
  onSelectRow,
}: Props) {
  const [tables, setTables] = useState<DbTable[]>([]);
  const [page, setPage] = useState<DbPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [craftMsg, setCraftMsg] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const refreshTables = async () => {
    const res = await api.dbTables();
    setTables(res.tables);
  };

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        await refreshTables();
        if (!cancelled) setError(null);
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!selectedTable) {
      setPage(null);
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const p = await api.dbPage(selectedTable, 0);
        if (!cancelled) {
          setPage(p);
          setError(null);
        }
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedTable]);

  const onExportCrafts = async () => {
    try {
      setCraftMsg(null);
      await api.exportCrafts();
      setCraftMsg("已导出技法包 JSON");
    } catch (e) {
      setCraftMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const onImportCraftsClick = () => {
    fileRef.current?.click();
  };

  const onImportFile = async (file: File | undefined) => {
    if (!file) return;
    const ok = window.confirm(
      "将按 source_path 覆盖同键技法行，是否继续导入？",
    );
    if (!ok) return;
    try {
      setCraftMsg(null);
      const text = await file.text();
      const bundle = JSON.parse(text);
      const res = await api.importCrafts(bundle);
      setCraftMsg(`已导入，更新 ${res.upserted} 行`);
      await refreshTables();
      if (selectedTable?.startsWith("crafts_")) {
        const p = await api.dbPage(selectedTable, 0);
        setPage(p);
      }
    } catch (e) {
      setCraftMsg(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <aside className="rail right-rail">
      <div className="section-label">数据库</div>
      <div
        className="craft-io"
        style={{
          padding: "0 0.75rem 0.5rem",
          display: "flex",
          gap: "0.5rem",
          flexWrap: "wrap",
        }}
      >
        <button type="button" className="table-chip" onClick={onExportCrafts}>
          导出技法
        </button>
        <button
          type="button"
          className="table-chip"
          onClick={onImportCraftsClick}
        >
          导入技法
        </button>
        <input
          ref={fileRef}
          type="file"
          accept="application/json,.json"
          style={{ display: "none" }}
          onChange={(e) => {
            void onImportFile(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      {craftMsg && (
        <p
          className="msg"
          style={{ padding: "0 0.75rem 0.5rem", fontSize: "0.85rem" }}
        >
          {craftMsg}
        </p>
      )}
      <div className="right-tables">
        {tables.map((t) => (
          <button
            key={t.name}
            type="button"
            className={`table-chip ${selectedTable === t.name ? "selected" : ""}`}
            onClick={() => onSelectTable(t.name)}
          >
            <span>{t.name}</span>
            <span className="tag">{t.editable ? "可编辑" : "只读"}</span>
          </button>
        ))}
      </div>
      <div className="section-label">
        {selectedTable ? `${selectedTable} 行` : "行列表"}
      </div>
      <div className="right-rows">
        {error && (
          <p className="msg error" style={{ padding: "0.75rem" }}>
            {error}
          </p>
        )}
        {!selectedTable && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            选择左侧表
          </p>
        )}
        {page?.rows.map((row, i) => {
          const keyCol = page.id_column || "id";
          const id = row[keyCol] || row.id || row.project_id || String(i);
          const label =
            row.name ||
            row.title ||
            (row.status
              ? `${row.status}${row.active_doc_id ? ` · ${row.active_doc_id.slice(0, 8)}` : ""}`
              : "") ||
            row.narrative?.slice(0, 40) ||
            row.description?.slice(0, 40) ||
            id;
          return (
            <button
              key={id}
              type="button"
              className={`list-item ${selectedRowId === id ? "selected" : ""}`}
              onClick={() => selectedTable && onSelectRow(selectedTable, id)}
            >
              <span className="title">{label}</span>
              <span className="meta">{id.slice(0, 12)}</span>
            </button>
          );
        })}
        {page && page.rows.length === 0 && (
          <p className="empty-hint" style={{ padding: "1rem" }}>
            空表
          </p>
        )}
      </div>
    </aside>
  );
}

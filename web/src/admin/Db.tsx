import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { api } from "../api/client";
import { DataTable } from "../components/DataTable";

export function AdminDb() {
  const tablesQ = useQuery({
    queryKey: ["db-tables"],
    queryFn: () => api.dbTables(),
  });
  const [table, setTable] = useState<string>("");
  const active = table || tablesQ.data?.tables[0]?.name || "";
  const pageQ = useQuery({
    queryKey: ["db-page", active],
    queryFn: () => api.dbPage(active, 0, 50),
    enabled: !!active,
  });

  const columns = useMemo(() => {
    const rows = pageQ.data?.rows ?? [];
    if (!rows.length) return [];
    return Object.keys(rows[0]!);
  }, [pageQ.data]);

  return (
    <div>
      <h1>项目数据库</h1>
      <p className="lead">浏览与编辑当前项目 SQLite 表。</p>
      <div className="toolbar-row">
        <select
          value={active}
          onChange={(e) => setTable(e.target.value)}
          disabled={!tablesQ.data}
        >
          {(tablesQ.data?.tables ?? []).map((t) => (
            <option key={t.name} value={t.name}>
              {t.name}
              {t.editable ? "" : " (只读)"}
            </option>
          ))}
        </select>
        {pageQ.data && (
          <span className="muted">
            {pageQ.data.editable ? "可编辑" : "只读"} · {pageQ.data.rows.length} 行
          </span>
        )}
      </div>
      {tablesQ.isError && (
        <p className="error-text">{(tablesQ.error as Error).message}</p>
      )}
      {pageQ.isError && (
        <p className="error-text">{(pageQ.error as Error).message}</p>
      )}
      <DataTable columns={columns} rows={pageQ.data?.rows ?? []} />
    </div>
  );
}

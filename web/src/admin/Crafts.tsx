import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "../api/client";
import { DataTable } from "../components/DataTable";

const DOMAINS = [
  "paragraph_effect",
  "character_voice",
  "scene_rhythm",
  "dialogue_craft",
];

export function AdminCrafts() {
  const [domain, setDomain] = useState(DOMAINS[0]!);
  const [name, setName] = useState("");
  const qc = useQueryClient();
  const q = useQuery({
    queryKey: ["global-crafts", domain],
    queryFn: () => api.globalCrafts({ domain, limit: 100 }),
  });
  const create = useMutation({
    mutationFn: () => api.createGlobalCraft({ domain, name }),
    onSuccess: () => {
      setName("");
      void qc.invalidateQueries({ queryKey: ["global-crafts", domain] });
    },
  });
  const remove = useMutation({
    mutationFn: (id: string) => api.deleteGlobalCraft(id),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["global-crafts", domain] }),
  });

  const effects = q.data?.effects ?? [];
  const columns = ["name", "slug", "when_to_use", "updated_at"];

  return (
    <div>
      <h1>全局技法</h1>
      <p className="lead">管理 ~/.xujing/global_crafts.db 中的技法条目。</p>
      <div className="toolbar-row">
        <select value={domain} onChange={(e) => setDomain(e.target.value)}>
          {DOMAINS.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
        </select>
        <input
          placeholder="新技法名称"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <button
          type="button"
          className="primary"
          disabled={!name.trim() || create.isPending}
          onClick={() => create.mutate()}
        >
          新建
        </button>
        <span className="muted">共 {q.data?.total ?? 0} 条</span>
      </div>
      {q.isError && <p className="error-text">{(q.error as Error).message}</p>}
      <DataTable
        columns={columns}
        rows={effects as unknown as Record<string, unknown>[]}
      />
      {effects.length > 0 && (
        <div className="toolbar-row" style={{ marginTop: "var(--space-3)" }}>
          {effects.slice(0, 5).map((e) => (
            <button
              key={e.id}
              type="button"
              className="danger"
              onClick={() => {
                if (confirm(`删除「${e.name}」？`)) remove.mutate(e.id);
              }}
            >
              删除 {e.name}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

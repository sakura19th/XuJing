import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import { DataTable } from "../components/DataTable";

export function AdminSessions() {
  const q = useQuery({
    queryKey: ["sessions"],
    queryFn: () => api.sessions(),
  });
  const sessions = q.data?.sessions ?? [];
  const columns = sessions[0] ? Object.keys(sessions[0]) : ["id", "path", "created_at"];

  return (
    <div>
      <h1>会话</h1>
      <p className="lead">项目内 Agent 会话与运行时快照。</p>
      {q.isError && <p className="error-text">{(q.error as Error).message}</p>}
      <DataTable
        columns={columns}
        rows={sessions as unknown as Record<string, unknown>[]}
      />
      {q.data?.runtime != null && (
        <div className="panel" style={{ marginTop: "var(--space-4)" }}>
          <h2>Runtime</h2>
          <pre style={{ margin: 0, fontSize: "0.8rem", overflow: "auto" }}>
            {JSON.stringify(q.data.runtime, null, 2)}
          </pre>
        </div>
      )}
    </div>
  );
}

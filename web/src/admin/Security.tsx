import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import {
  api,
  getAuthToken,
  getProjectPath,
  setAuthToken,
  setProjectPath,
} from "../api/client";

export function AdminSecurity() {
  const [token, setToken] = useState(() => getAuthToken());
  const [project, setProject] = useState(() => getProjectPath());
  const [saved, setSaved] = useState(false);
  const secretsQ = useQuery({
    queryKey: ["secrets"],
    queryFn: () => api.secrets(),
  });

  const save = async () => {
    setAuthToken(token.trim());
    setProjectPath(project.trim());
    if (project.trim()) {
      try {
        await api.openProject(project.trim());
      } catch {
        /* path may still be used as query */
      }
    }
    setSaved(true);
    setTimeout(() => setSaved(false), 2000);
  };

  return (
    <div>
      <h1>安全与主机</h1>
      <p className="lead">
        服务默认绑定 127.0.0.1。若配置了 XUJING_TOKEN 或 ~/.xujing/server.toml 中的
        token，请求需携带 Bearer。
      </p>

      <div className="panel">
        <h2>连接</h2>
        <div className="form-row">
          <label>Bearer Token</label>
          <input
            type="password"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="本地留空即可"
          />
        </div>
        <div className="form-row">
          <label>项目路径</label>
          <input
            value={project}
            onChange={(e) => setProject(e.target.value)}
            placeholder="/path/to/project"
          />
        </div>
        <div className="form-actions">
          <button type="button" className="primary" onClick={() => void save()}>
            保存到浏览器
          </button>
          {saved && <span className="muted">已保存</span>}
        </div>
      </div>

      <div className="panel">
        <h2>密钥（/api/secrets）</h2>
        {secretsQ.isLoading && <p className="muted">查询中…</p>}
        {secretsQ.data?.note && <p className="muted">{secretsQ.data.note}</p>}
        {secretsQ.data?.error && (
          <p className="error-text">{secretsQ.data.error}</p>
        )}
        {secretsQ.data?.secrets && (
          <pre style={{ fontSize: "0.8rem", overflow: "auto" }}>
            {JSON.stringify(secretsQ.data.secrets, null, 2)}
          </pre>
        )}
      </div>
    </div>
  );
}

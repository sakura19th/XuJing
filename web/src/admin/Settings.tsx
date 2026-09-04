import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { api } from "../api/client";
import type { LlmConfig } from "../types";

export function AdminSettings() {
  const qc = useQueryClient();
  const q = useQuery({
    queryKey: ["llm"],
    queryFn: () => api.settingsLlm(),
  });
  const [draft, setDraft] = useState<LlmConfig | null>(null);

  useEffect(() => {
    if (q.data) setDraft(structuredClone(q.data));
  }, [q.data]);

  const save = useMutation({
    mutationFn: (cfg: LlmConfig) => api.saveLlm(cfg),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["llm"] }),
  });

  if (q.isLoading || !draft) {
    return (
      <div>
        <h1>LLM 设置</h1>
        <p className="muted">加载中…</p>
      </div>
    );
  }

  if (q.isError) {
    return (
      <div>
        <h1>LLM 设置</h1>
        <p className="error-text">{(q.error as Error).message}</p>
      </div>
    );
  }

  const profileNames = Object.keys(draft.profiles);
  const active = draft.profiles[draft.default];

  return (
    <div>
      <h1>LLM 设置</h1>
      <p className="lead">编辑 ~/.xujing/llm.toml（掩码密钥原样提交时服务端会保留明文）。</p>

      <div className="panel">
        <h2>全局</h2>
        <div className="form-row">
          <label>默认配置</label>
          <select
            value={draft.default}
            onChange={(e) => setDraft({ ...draft, default: e.target.value })}
          >
            {profileNames.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </div>
        <div className="form-row">
          <label>HTTP 代理</label>
          <input
            value={draft.http_proxy ?? ""}
            onChange={(e) =>
              setDraft({ ...draft, http_proxy: e.target.value || undefined })
            }
            placeholder="可选"
          />
        </div>
      </div>

      {active && (
        <div className="panel">
          <h2>配置：{draft.default}</h2>
          <div className="form-row">
            <label>Provider</label>
            <input
              value={active.provider}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  profiles: {
                    ...draft.profiles,
                    [draft.default]: { ...active, provider: e.target.value },
                  },
                })
              }
            />
          </div>
          <div className="form-row">
            <label>Model</label>
            <input
              value={active.model}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  profiles: {
                    ...draft.profiles,
                    [draft.default]: { ...active, model: e.target.value },
                  },
                })
              }
            />
          </div>
          <div className="form-row">
            <label>Base URL</label>
            <input
              value={active.base_url}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  profiles: {
                    ...draft.profiles,
                    [draft.default]: { ...active, base_url: e.target.value },
                  },
                })
              }
            />
          </div>
          <div className="form-row">
            <label>API Key</label>
            <input
              type="password"
              value={active.api_key}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  profiles: {
                    ...draft.profiles,
                    [draft.default]: { ...active, api_key: e.target.value },
                  },
                })
              }
            />
          </div>
        </div>
      )}

      <div className="form-actions">
        <button
          type="button"
          className="primary"
          disabled={save.isPending}
          onClick={() => save.mutate(draft)}
        >
          保存
        </button>
        {save.isSuccess && <span className="muted">已保存</span>}
        {save.isError && (
          <span className="error-text">{(save.error as Error).message}</span>
        )}
      </div>
    </div>
  );
}

import { useEffect, useState } from "react";
import { api } from "../api/client";
import type { AppConfig } from "../types";

const DOC_NAMES = ["PROJECT", "WORLD", "NARRATIVE", "AGENTS"] as const;
const AGENT_KINDS = [
  "narrative",
  "worldbuild",
  "outline",
  "body",
  "polish",
  "maintain",
  "character",
  "shuangdian",
  "editor",
  "checklist",
  "lore",
  "craft",
] as const;

type Tab = "project" | "docs" | "agent" | "llm";

type Props = {
  locked: boolean;
  onSaved?: () => void;
};

export function SettingsPanel({ locked, onSaved }: Props) {
  const [tab, setTab] = useState<Tab>("project");
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [cfg, setCfg] = useState<AppConfig | null>(null);
  const [docName, setDocName] = useState<(typeof DOC_NAMES)[number]>("PROJECT");
  const [docContent, setDocContent] = useState("");
  const [agentKind, setAgentKind] = useState<(typeof AGENT_KINDS)[number]>("narrative");
  const [agentContent, setAgentContent] = useState("");
  const [agentPath, setAgentPath] = useState("");
  const [llm, setLlm] = useState<Awaited<ReturnType<typeof api.settingsLlm>> | null>(null);
  const [httpProxy, setHttpProxy] = useState("");
  const [samplingDrafts, setSamplingDrafts] = useState<
    Record<string, { temperature: string; top_p: string; top_k: string }>
  >({});

  useEffect(() => {
    setMsg(null);
    if (tab === "project") {
      api.settingsProject().then(setCfg).catch((e) => setMsg({ ok: false, text: String(e.message || e) }));
    } else if (tab === "docs") {
      api
        .settingsDoc(docName)
        .then((d) => setDocContent(d.content))
        .catch((e) => setMsg({ ok: false, text: String(e.message || e) }));
    } else if (tab === "agent") {
      api
        .settingsAgent(agentKind)
        .then((a) => {
          setAgentContent(a.content);
          setAgentPath(a.path);
        })
        .catch((e) => setMsg({ ok: false, text: String(e.message || e) }));
    } else if (tab === "llm") {
      api
        .settingsLlm()
        .then((data) => {
          setLlm(data);
          setHttpProxy(data.http_proxy || "");
          const drafts: Record<string, { temperature: string; top_p: string; top_k: string }> = {};
          for (const [name, p] of Object.entries(data.profiles)) {
            drafts[name] = {
              temperature: p.temperature == null ? "" : String(p.temperature),
              top_p: p.top_p == null ? "" : String(p.top_p),
              top_k: p.top_k == null ? "" : String(p.top_k),
            };
          }
          setSamplingDrafts(drafts);
        })
        .catch((e) => setMsg({ ok: false, text: String(e.message || e) }));
    }
  }, [tab, docName, agentKind]);

  async function saveProject() {
    if (!cfg) return;
    try {
      await api.saveProject(cfg);
      setMsg({ ok: true, text: "已保存 xujing.toml" });
      onSaved?.();
    } catch (e) {
      setMsg({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
  }

  async function saveDoc() {
    try {
      await api.saveDoc(docName, docContent);
      setMsg({ ok: true, text: `已保存 ${docName}.md` });
    } catch (e) {
      setMsg({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
  }

  async function saveAgent() {
    try {
      JSON.parse(agentContent);
      await api.saveAgent(agentKind, agentContent);
      setMsg({ ok: true, text: `已写入项目覆盖 ${agentKind}` });
    } catch (e) {
      setMsg({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
  }

  async function saveProxy() {
    try {
      const res = await api.saveLlmProxy(httpProxy.trim());
      setHttpProxy(res.http_proxy || "");
      setLlm((prev) => (prev ? { ...prev, http_proxy: res.http_proxy || "" } : prev));
      setMsg({
        ok: true,
        text: res.note || "已保存 http_proxy（重启 CLI/serve 后生效）",
      });
    } catch (e) {
      setMsg({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
  }

  function parseOptionalNumber(raw: string, label: string): number | null {
    const t = raw.trim();
    if (!t) return null;
    const n = Number(t);
    if (!Number.isFinite(n)) {
      throw new Error(`${label} 须为数字或留空`);
    }
    return n;
  }

  async function saveSampling(profile: string) {
    const draft = samplingDrafts[profile] || { temperature: "", top_p: "", top_k: "" };
    try {
      const temperature = parseOptionalNumber(draft.temperature, "temperature");
      const top_p = parseOptionalNumber(draft.top_p, "top_p");
      const top_k = parseOptionalNumber(draft.top_k, "top_k");
      const res = await api.saveLlmSampling({ profile, temperature, top_p, top_k });
      setLlm((prev) => {
        if (!prev) return prev;
        const cur = prev.profiles[profile];
        if (!cur) return prev;
        return {
          ...prev,
          profiles: {
            ...prev.profiles,
            [profile]: {
              ...cur,
              temperature: res.sampling?.temperature ?? null,
              top_p: res.sampling?.top_p ?? null,
              top_k: res.sampling?.top_k ?? null,
            },
          },
        };
      });
      setSamplingDrafts((prev) => ({
        ...prev,
        [profile]: {
          temperature:
            res.sampling?.temperature == null ? "" : String(res.sampling.temperature),
          top_p: res.sampling?.top_p == null ? "" : String(res.sampling.top_p),
          top_k: res.sampling?.top_k == null ? "" : String(res.sampling.top_k),
        },
      }));
      setMsg({
        ok: true,
        text: res.note || `已保存 ${profile} 采样参数（重启 CLI/serve 后生效）`,
      });
    } catch (e) {
      setMsg({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
  }

  return (
    <div>
      <div className="settings-tabs">
        {(
          [
            ["project", "项目"],
            ["docs", "写作指令"],
            ["agent", "Agent"],
            ["llm", "LLM"],
          ] as const
        ).map(([k, label]) => (
          <button
            key={k}
            type="button"
            className={tab === k ? "active" : ""}
            onClick={() => setTab(k)}
          >
            {label}
          </button>
        ))}
      </div>
      {msg && <p className={`msg ${msg.ok ? "ok" : "error"}`}>{msg.text}</p>}
      {locked && (
        <p className="msg error">CLI 占用中，设置写入已禁用。</p>
      )}

      {tab === "project" && cfg && (
        <div className="settings-form">
          <label>
            项目名
            <input
              value={cfg.project.name}
              onChange={(e) =>
                setCfg({ ...cfg, project: { ...cfg.project, name: e.target.value } })
              }
            />
          </label>
          <label>
            db_sandbox
            <select
              value={cfg.security.db_sandbox}
              onChange={(e) =>
                setCfg({
                  ...cfg,
                  security: { ...cfg.security, db_sandbox: e.target.value },
                })
              }
            >
              <option value="read-only">read-only</option>
              <option value="workspace-write">workspace-write</option>
              <option value="danger-full-access">danger-full-access</option>
            </select>
          </label>
          <label>
            approval_policy
            <select
              value={cfg.security.approval_policy}
              onChange={(e) =>
                setCfg({
                  ...cfg,
                  security: { ...cfg.security, approval_policy: e.target.value },
                })
              }
            >
              <option value="untrusted">untrusted</option>
              <option value="on-request">on-request</option>
              <option value="never">never</option>
            </select>
          </label>
          <label>
            assembler
            <input
              value={cfg.context.assembler}
              onChange={(e) =>
                setCfg({
                  ...cfg,
                  context: { ...cfg.context, assembler: e.target.value },
                })
              }
            />
          </label>
          <label>
            window_tokens
            <input
              type="number"
              value={cfg.context.window_tokens}
              onChange={(e) =>
                setCfg({
                  ...cfg,
                  context: {
                    ...cfg.context,
                    window_tokens: Number(e.target.value) || 0,
                  },
                })
              }
            />
          </label>
          <label>
            budget_ratio
            <input
              type="number"
              step="0.01"
              value={cfg.context.budget_ratio}
              onChange={(e) =>
                setCfg({
                  ...cfg,
                  context: {
                    ...cfg.context,
                    budget_ratio: Number(e.target.value) || 0,
                  },
                })
              }
            />
          </label>
          <label>
            <span>
              <input
                type="checkbox"
                checked={cfg.usage.enabled}
                onChange={(e) =>
                  setCfg({
                    ...cfg,
                    usage: { enabled: e.target.checked },
                  })
                }
              />{" "}
              usage.enabled
            </span>
          </label>
          <div className="edit-actions">
            <button type="button" className="primary" disabled={locked} onClick={saveProject}>
              保存
            </button>
          </div>
        </div>
      )}

      {tab === "docs" && (
        <div className="settings-form">
          <label>
            文档
            <select
              value={docName}
              onChange={(e) => setDocName(e.target.value as (typeof DOC_NAMES)[number])}
            >
              {DOC_NAMES.map((n) => (
                <option key={n} value={n}>
                  {n}.md
                </option>
              ))}
            </select>
          </label>
          <textarea value={docContent} onChange={(e) => setDocContent(e.target.value)} rows={18} />
          <div className="edit-actions">
            <button type="button" className="primary" disabled={locked} onClick={saveDoc}>
              保存
            </button>
          </div>
        </div>
      )}

      {tab === "agent" && (
        <div className="settings-form">
          <label>
            种类
            <select
              value={agentKind}
              onChange={(e) =>
                setAgentKind(e.target.value as (typeof AGENT_KINDS)[number])
              }
            >
              {AGENT_KINDS.map((k) => (
                <option key={k} value={k}>
                  {k}
                </option>
              ))}
            </select>
          </label>
          <p className="msg">{agentPath}</p>
          <textarea
            value={agentContent}
            onChange={(e) => setAgentContent(e.target.value)}
            rows={18}
          />
          <div className="edit-actions">
            <button type="button" className="primary" disabled={locked} onClick={saveAgent}>
              保存到项目覆盖
            </button>
          </div>
        </div>
      )}

      {tab === "llm" && llm && (
        <div>
          <p className="msg">{llm.note}</p>
          <p className="msg">default: {llm.default}</p>
          <p className="msg">{llm.path}</p>
          <div className="settings-form" style={{ marginBottom: "1rem" }}>
            <label>
              HTTP 代理（可选，空=直连）
              <input
                type="text"
                value={httpProxy}
                disabled={locked}
                placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
                onChange={(e) => setHttpProxy(e.target.value)}
              />
            </label>
            <button type="button" disabled={locked} onClick={() => void saveProxy()}>
              保存代理
            </button>
          </div>
          {Object.entries(llm.profiles).map(([name, p]) => {
            const draft = samplingDrafts[name] || {
              temperature: "",
              top_p: "",
              top_k: "",
            };
            return (
              <div key={name} className="llm-profile">
                <strong>{name}</strong>
                <div className="meta">
                  {p.provider} · {p.model}
                </div>
                <div className="meta">{p.base_url}</div>
                <div className="meta">
                  api_key: {p.has_api_key ? p.api_key_masked : "（未设置）"}
                </div>
                <div className="settings-form" style={{ marginTop: "0.75rem" }}>
                  <label>
                    temperature（空=不传，0~2）
                    <input
                      type="number"
                      step="0.1"
                      min={0}
                      max={2}
                      disabled={locked}
                      value={draft.temperature}
                      onChange={(e) =>
                        setSamplingDrafts((prev) => ({
                          ...prev,
                          [name]: { ...draft, temperature: e.target.value },
                        }))
                      }
                    />
                  </label>
                  <label>
                    top_p（空=不传，0~1）
                    <input
                      type="number"
                      step="0.01"
                      min={0}
                      max={1}
                      disabled={locked}
                      value={draft.top_p}
                      onChange={(e) =>
                        setSamplingDrafts((prev) => ({
                          ...prev,
                          [name]: { ...draft, top_p: e.target.value },
                        }))
                      }
                    />
                  </label>
                  <label>
                    top_k（空=不传，非负整数）
                    <input
                      type="number"
                      step="1"
                      min={0}
                      disabled={locked}
                      value={draft.top_k}
                      onChange={(e) =>
                        setSamplingDrafts((prev) => ({
                          ...prev,
                          [name]: { ...draft, top_k: e.target.value },
                        }))
                      }
                    />
                  </label>
                  <button
                    type="button"
                    disabled={locked}
                    onClick={() => void saveSampling(name)}
                  >
                    保存采样参数
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

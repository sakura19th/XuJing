import type {
  ChapterDetail,
  ChapterListItem,
  ChatEvent,
  DbPage,
  DbTablesResponse,
  GlobalCraftsResponse,
  Health,
  LlmConfig,
  Meta,
  OutlineTree,
  ProjectInfo,
  Proposal,
  SessionsResponse,
} from "../types";

const TOKEN_KEY = "xujing.token";
const PROJECT_KEY = "xujing.project";

export function getAuthToken(): string {
  return localStorage.getItem(TOKEN_KEY) ?? "";
}

export function setAuthToken(token: string): void {
  if (token) localStorage.setItem(TOKEN_KEY, token);
  else localStorage.removeItem(TOKEN_KEY);
}

export function getProjectPath(): string {
  return localStorage.getItem(PROJECT_KEY) ?? "";
}

export function setProjectPath(path: string): void {
  if (path) localStorage.setItem(PROJECT_KEY, path);
  else localStorage.removeItem(PROJECT_KEY);
}

function authHeaders(): HeadersInit {
  const token = getAuthToken();
  return token ? { Authorization: `Bearer ${token}` } : {};
}

function withProject(path: string): string {
  const project = getProjectPath();
  if (!project) return path;
  const sep = path.includes("?") ? "&" : "?";
  return `${path}${sep}project=${encodeURIComponent(project)}`;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(withProject(path), {
    ...init,
    headers: {
      Accept: "application/json",
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...authHeaders(),
      ...init?.headers,
    },
  });
  if (!res.ok) {
    let msg = res.statusText;
    try {
      const j = (await res.json()) as { error?: string };
      if (j?.error) msg = j.error;
    } catch {
      /* ignore */
    }
    const err = new Error(msg) as Error & { status?: number };
    err.status = res.status;
    throw err;
  }
  if (res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

export type ChatStreamHandlers = {
  onEvent?: (ev: ChatEvent) => void;
  signal?: AbortSignal;
};

/** Read SSE stream from POST /api/chat (ReadableStream). */
export async function streamChat(
  body: { message: string; agent?: string; chapterNo?: number },
  handlers: ChatStreamHandlers = {},
): Promise<void> {
  const res = await fetch(withProject("/api/chat"), {
    method: "POST",
    headers: {
      Accept: "text/event-stream",
      "Content-Type": "application/json",
      ...authHeaders(),
    },
    body: JSON.stringify(body),
    signal: handlers.signal,
  });
  if (!res.ok) {
    let msg = res.statusText;
    try {
      const j = (await res.json()) as { error?: string };
      if (j?.error) msg = j.error;
    } catch {
      /* ignore */
    }
    throw new Error(msg);
  }
  if (!res.body) throw new Error("无响应流");
  await readSse(res.body, handlers.onEvent);
}

async function readSse(
  body: ReadableStream<Uint8Array>,
  onEvent?: (ev: ChatEvent) => void,
): Promise<void> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buf = "";

  const flushBlock = (block: string) => {
    const lines = block.split(/\r?\n/);
    const dataLines: string[] = [];
    for (const line of lines) {
      if (line.startsWith("data:")) dataLines.push(line.slice(5).trimStart());
    }
    if (!dataLines.length) return;
    const data = dataLines.join("\n");
    if (data === "[DONE]") return;
    try {
      const ev = JSON.parse(data) as ChatEvent;
      onEvent?.(ev);
    } catch {
      /* keep-alive / partial */
    }
  };

  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    let idx: number;
    while ((idx = buf.indexOf("\n\n")) >= 0) {
      const block = buf.slice(0, idx);
      buf = buf.slice(idx + 2);
      flushBlock(block);
    }
  }
  if (buf.trim()) flushBlock(buf);
}

export const api = {
  health: () => request<Health>("/api/health"),
  meta: () => request<Meta>("/api/meta"),
  projects: () => request<{ projects: ProjectInfo[] }>("/api/projects"),
  openProject: (path: string) =>
    request<ProjectInfo>("/api/projects", {
      method: "POST",
      body: JSON.stringify({ path }),
    }),

  chapters: () => request<ChapterListItem[]>("/api/chapters"),
  chapter: (id: string) =>
    request<ChapterDetail>(`/api/chapters/${encodeURIComponent(id)}`),
  saveDraft: (id: string, body: { title?: string; body?: string; note?: string }) =>
    request<{ ok: boolean }>(`/api/chapters/${encodeURIComponent(id)}/draft`, {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  commitChapter: (id: string) =>
    request<{ ok: boolean; proposalId: string }>(
      `/api/chapters/${encodeURIComponent(id)}/commit`,
      { method: "POST", body: "{}" },
    ),

  outlineTree: async (): Promise<OutlineTree | null> => {
    const res = await fetch(withProject("/api/outline/tree"), {
      headers: { Accept: "application/json", ...authHeaders() },
    });
    if (res.status === 404) return null;
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = (await res.json()) as { error?: string };
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      throw new Error(msg);
    }
    return res.json() as Promise<OutlineTree>;
  },

  proposals: () =>
    request<{ proposals: Proposal[] }>("/api/proposals").then((r) => r.proposals),
  approveProposal: (id: string) =>
    request<{ ok: boolean; status: string }>(
      `/api/proposals/${encodeURIComponent(id)}/approve`,
      { method: "POST", body: "{}" },
    ),
  rejectProposal: (id: string) =>
    request<{ ok: boolean; status: string }>(
      `/api/proposals/${encodeURIComponent(id)}/reject`,
      { method: "POST", body: "{}" },
    ),

  sessions: () => request<SessionsResponse>("/api/sessions"),

  dbTables: () => request<DbTablesResponse>("/api/db/tables"),
  dbPage: (table: string, offset = 0, limit = 50) =>
    request<DbPage>(
      `/api/db/${encodeURIComponent(table)}?offset=${offset}&limit=${limit}`,
    ),
  dbInsert: (table: string, fields: Record<string, unknown>) =>
    request<{ id: string }>(`/api/db/${encodeURIComponent(table)}`, {
      method: "POST",
      body: JSON.stringify(fields),
    }),
  dbPatch: (table: string, id: string, fields: Record<string, unknown>) =>
    request<{ ok: boolean }>(
      `/api/db/${encodeURIComponent(table)}/${encodeURIComponent(id)}`,
      { method: "PATCH", body: JSON.stringify(fields) },
    ),
  dbDelete: (table: string, id: string) =>
    request<{ ok: boolean }>(
      `/api/db/${encodeURIComponent(table)}/${encodeURIComponent(id)}`,
      { method: "DELETE" },
    ),

  globalCrafts: (opts?: { domain?: string; limit?: number; offset?: number }) => {
    const sp = new URLSearchParams();
    if (opts?.domain) sp.set("domain", opts.domain);
    if (opts?.limit != null) sp.set("limit", String(opts.limit));
    if (opts?.offset != null) sp.set("offset", String(opts.offset));
    const qs = sp.toString();
    return request<GlobalCraftsResponse>(`/api/global-crafts${qs ? `?${qs}` : ""}`);
  },
  createGlobalCraft: (body: {
    domain?: string;
    name?: string;
    slug?: string;
    when_to_use?: string;
    prompt_block?: string;
    profile_json?: string;
  }) =>
    request<{ id: string }>("/api/global-crafts", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  updateGlobalCraft: (id: string, body: Record<string, unknown>) =>
    request<{ ok: boolean }>(`/api/global-crafts/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  deleteGlobalCraft: (id: string) =>
    request<{ ok: boolean }>(`/api/global-crafts/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  settingsLlm: () => request<LlmConfig>("/api/settings/llm"),
  saveLlm: (cfg: LlmConfig) =>
    request<{ ok: boolean }>("/api/settings/llm", {
      method: "PUT",
      body: JSON.stringify(cfg),
    }),

  /** Stub: call /api/secrets if present. */
  secrets: async (): Promise<{ secrets?: unknown[]; note?: string; error?: string }> => {
    const res = await fetch(withProject("/api/secrets"), {
      headers: { Accept: "application/json", ...authHeaders() },
    });
    if (res.status === 404) {
      return { note: "服务端暂未提供 /api/secrets；本地密钥请写在 ~/.xujing/llm.toml" };
    }
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = (await res.json()) as { error?: string };
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      return { error: msg };
    }
    return res.json() as Promise<{ secrets?: unknown[] }>;
  },

  streamChat,
};

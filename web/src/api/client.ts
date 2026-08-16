async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      Accept: "application/json",
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...init?.headers,
    },
  });
  if (!res.ok) {
    let msg = res.statusText;
    try {
      const j = await res.json();
      if (j?.error) msg = j.error;
    } catch {
      /* ignore */
    }
    throw new Error(msg);
  }
  if (res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

export const api = {
  meta: () => request<import("./types").Meta>("/api/meta"),
  lock: () => request<import("./types").LockInfo>("/api/lock"),
  outputs: (q?: string) => {
    const qs = q ? `?q=${encodeURIComponent(q)}` : "";
    return request<import("./types").OutputItem[]>(`/api/outputs${qs}`);
  },
  output: (id: string) =>
    request<import("./types").OutputDetail>(`/api/outputs/${encodeURIComponent(id)}`),
  sessions: () => request<import("./types").SessionItem[]>("/api/sessions"),
  session: (id: string) =>
    request<import("./types").SessionDetail>(`/api/sessions/${encodeURIComponent(id)}`),
  chapters: () =>
    request<import("./types").ChapterListItem[]>("/api/chapters"),
  chapter: (id: string) =>
    request<import("./types").ChapterDetail>(
      `/api/chapters/${encodeURIComponent(id)}`,
    ),
  chapterRevisions: (id: string) =>
    request<import("./types").ChapterRevisionMeta[]>(
      `/api/chapters/${encodeURIComponent(id)}/revisions`,
    ),
  chapterRevision: (id: string, revId: string) =>
    request<import("./types").ChapterRevisionDetail>(
      `/api/chapters/${encodeURIComponent(id)}/revisions/${encodeURIComponent(revId)}`,
    ),
  restoreChapterRevision: (id: string, revId: string) =>
    request<{
      chapter: import("./types").ChapterDetail;
      new_revision_id: string | null;
    }>(
      `/api/chapters/${encodeURIComponent(id)}/revisions/${encodeURIComponent(revId)}/restore`,
      { method: "POST" },
    ),
  exportChaptersTxt: async () => {
    const res = await fetch("/api/chapters/export.txt", {
      headers: { Accept: "text/plain" },
    });
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    const cd = res.headers.get("Content-Disposition") ?? "";
    const m = /filename="([^"]+)"/.exec(cd);
    const filename = m?.[1] || "novel.txt";
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  },
  exportCrafts: async () => {
    const res = await fetch("/api/crafts/export", {
      headers: { Accept: "application/json" },
    });
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    const cd = res.headers.get("Content-Disposition") ?? "";
    const m = /filename="([^"]+)"/.exec(cd);
    const filename = m?.[1] || "crafts.json";
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  },
  importCrafts: (bundle: unknown) =>
    request<{ ok: boolean; upserted: number }>("/api/crafts/import", {
      method: "POST",
      body: JSON.stringify(bundle),
      headers: { "Content-Type": "application/json" },
    }),
  globalEffects: (opts?: { q?: string; domain?: string; limit?: number; offset?: number }) => {
    const sp = new URLSearchParams();
    if (opts?.q) sp.set("q", opts.q);
    if (opts?.domain) sp.set("domain", opts.domain);
    if (opts?.limit != null) sp.set("limit", String(opts.limit));
    if (opts?.offset != null) sp.set("offset", String(opts.offset));
    const qs = sp.toString();
    return request<import("./types").GlobalEffectsListResponse>(
      `/api/global-crafts/effects${qs ? `?${qs}` : ""}`,
    );
  },
  globalEffect: (id: string) =>
    request<import("./types").GlobalEffectDetail>(
      `/api/global-crafts/effects/${encodeURIComponent(id)}`,
    ),
  createGlobalEffect: (body: {
    name: string;
    slug?: string;
    when_to_use?: string;
    prompt_block?: string;
    domain?: string;
  }) =>
    request<import("./types").GlobalEffectDetail>("/api/global-crafts/effects", {
      method: "POST",
      body: JSON.stringify(body),
      headers: { "Content-Type": "application/json" },
    }),
  updateGlobalEffect: (
    id: string,
    body: Partial<{
      name: string;
      slug: string;
      when_to_use: string;
      prompt_block: string;
    }>,
  ) =>
    request<import("./types").GlobalEffectDetail>(
      `/api/global-crafts/effects/${encodeURIComponent(id)}`,
      {
        method: "PUT",
        body: JSON.stringify(body),
        headers: { "Content-Type": "application/json" },
      },
    ),
  deleteGlobalEffect: (id: string) =>
    request<{ ok: boolean }>(
      `/api/global-crafts/effects/${encodeURIComponent(id)}`,
      { method: "DELETE" },
    ),
  globalEffectsMergePropose: (body: { profile: string; domain?: string }) =>
    request<import("./types").EffectsMergeProposeResponse>(
      "/api/global-crafts/effects/merge-propose",
      {
        method: "POST",
        body: JSON.stringify(body),
        headers: { "Content-Type": "application/json" },
      },
    ),
  globalEffectsMergeApply: (body: {
    clusters: import("./types").EffectsMergeCluster[];
  }) =>
    request<import("./types").EffectsMergeApplyResponse>(
      "/api/global-crafts/effects/merge-apply",
      {
        method: "POST",
        body: JSON.stringify(body),
        headers: { "Content-Type": "application/json" },
      },
    ),
  createGlobalVariant: (
    effectId: string,
    body: Partial<{
      label: string;
      factors: string[];
      structure: string;
      example_anon: string;
      fit: string;
      avoid: string;
      source_refs: string;
    }>,
  ) =>
    request<import("./types").GlobalVariant>(
      `/api/global-crafts/effects/${encodeURIComponent(effectId)}/variants`,
      {
        method: "POST",
        body: JSON.stringify(body),
        headers: { "Content-Type": "application/json" },
      },
    ),
  updateGlobalVariant: (
    id: string,
    body: Partial<{
      label: string;
      factors: string[];
      structure: string;
      example_anon: string;
      fit: string;
      avoid: string;
      source_refs: string;
    }>,
  ) =>
    request<import("./types").GlobalVariant>(
      `/api/global-crafts/variants/${encodeURIComponent(id)}`,
      {
        method: "PUT",
        body: JSON.stringify(body),
        headers: { "Content-Type": "application/json" },
      },
    ),
  deleteGlobalVariant: (id: string) =>
    request<{ ok: boolean }>(
      `/api/global-crafts/variants/${encodeURIComponent(id)}`,
      { method: "DELETE" },
    ),
  globalExtractorNovels: () =>
    request<import("./types").GlobalExtractorNovelsResponse>(
      "/api/global-crafts/extractor-novels",
    ),
  startGlobalExtract: (body: {
    file: string;
    chapters?: string;
    chunks?: string;
    kind?: string;
    character?: string;
    parallel?: boolean;
  }) =>
    request<{ job_id: string }>("/api/global-crafts/extract", {
      method: "POST",
      body: JSON.stringify(body),
      headers: { "Content-Type": "application/json" },
    }),
  globalExtractJob: (id: string) =>
    request<import("./types").GlobalExtractJob>(
      `/api/global-crafts/extract/${encodeURIComponent(id)}`,
    ),
  confirmGlobalExtract: (id: string) =>
    request<{
      ok: boolean;
      effects_upserted: number;
      variants_inserted: number;
      variants_updated: number;
    }>(`/api/global-crafts/extract/${encodeURIComponent(id)}/confirm`, {
      method: "POST",
    }),
  discardGlobalExtract: (id: string) =>
    request<{ ok: boolean }>(
      `/api/global-crafts/extract/${encodeURIComponent(id)}/discard`,
      { method: "POST" },
    ),
  exportGlobalCrafts: async (domain?: string) => {
    const qs = domain
      ? `?domain=${encodeURIComponent(domain)}`
      : "";
    const res = await fetch(`/api/global-crafts/export${qs}`, {
      headers: { Accept: "application/json" },
    });
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "global-crafts.json";
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  },
  dbTables: () => request<import("./types").DbTablesResponse>("/api/db/tables"),
  dbPage: (table: string, offset = 0) =>
    request<import("./types").DbPage>(
      `/api/db/${encodeURIComponent(table)}?offset=${offset}`,
    ),
  dbRow: (table: string, id: string) =>
    request<import("./types").DbRowResponse>(
      `/api/db/${encodeURIComponent(table)}/${encodeURIComponent(id)}`,
    ),
  dbUpdate: (table: string, id: string, body: Record<string, unknown>) =>
    request<{ ok: boolean; row: Record<string, unknown> }>(
      `/api/db/${encodeURIComponent(table)}/${encodeURIComponent(id)}`,
      { method: "PUT", body: JSON.stringify(body) },
    ),
  dbInsert: (table: string, body: Record<string, unknown>) =>
    request<{ ok: boolean; id: string }>(`/api/db/${encodeURIComponent(table)}`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  dbDelete: (table: string, id: string) =>
    request<{ ok: boolean }>(
      `/api/db/${encodeURIComponent(table)}/${encodeURIComponent(id)}`,
      { method: "DELETE" },
    ),
  settingsProject: () => request<import("./types").AppConfig>("/api/settings/project"),
  saveProject: (cfg: import("./types").AppConfig) =>
    request<{ ok: boolean }>("/api/settings/project", {
      method: "PUT",
      body: JSON.stringify(cfg),
    }),
  settingsDoc: (name: string) =>
    request<{ name: string; path: string; content: string }>(
      `/api/settings/doc/${encodeURIComponent(name)}`,
    ),
  saveDoc: (name: string, content: string) =>
    request<{ ok: boolean }>(`/api/settings/doc/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: JSON.stringify({ content }),
    }),
  settingsLlm: () =>
    request<{
      default: string;
      http_proxy: string;
      profiles: Record<
        string,
        {
          provider: string;
          model: string;
          base_url: string;
          api_key_masked: string;
          has_api_key: boolean;
          temperature: number | null;
          top_p: number | null;
          top_k: number | null;
          has_extra_body: boolean;
        }
      >;
      path: string;
      note: string;
    }>("/api/settings/llm"),
  saveLlmProxy: (http_proxy: string) =>
    request<{ ok: boolean; http_proxy: string; note?: string }>("/api/settings/llm", {
      method: "PUT",
      body: JSON.stringify({ http_proxy }),
    }),
  saveLlmSampling: (body: {
    profile: string;
    temperature: number | null;
    top_p: number | null;
    top_k: number | null;
  }) =>
    request<{
      ok: boolean;
      sampling?: {
        profile: string;
        temperature: number | null;
        top_p: number | null;
        top_k: number | null;
      };
      note?: string;
    }>("/api/settings/llm", {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  settingsAgent: (kind: string) =>
    request<{
      kind: string;
      path: string;
      is_project_override: boolean;
      content: string;
    }>(`/api/settings/agent/${encodeURIComponent(kind)}`),
  saveAgent: (kind: string, content: string) =>
    request<{ ok: boolean }>(`/api/settings/agent/${encodeURIComponent(kind)}`, {
      method: "PUT",
      body: JSON.stringify({ content }),
    }),
  compareProfiles: () =>
    request<{
      default: string;
      default_auditor: string;
      profiles: import("./types").CompareProfile[];
      min_generators: number;
      max_generators: number;
      default_chapter_no?: number;
      mode_default?: string;
      modes?: import("./types").CompareModeMeta[];
    }>("/api/compare/profiles"),
  compareCreate: (body: {
    prompt?: string;
    system?: string;
    generators: string[];
    auditor: string;
    mode?: string;
    chapter_no?: number;
  }) =>
    request<{ run_id: string; mode?: string; chapter_no?: number | null }>(
      "/api/compare/runs",
      {
        method: "POST",
        body: JSON.stringify(body),
      },
    ),
  compareList: () =>
    request<import("./types").CompareRunListItem[]>("/api/compare/runs"),
  compareRun: (id: string) =>
    request<import("./types").CompareRunSnapshot>(
      `/api/compare/runs/${encodeURIComponent(id)}`,
    ),
  compareSave: (id: string) =>
    request<{ ok: boolean; output_id: string }>(
      `/api/compare/runs/${encodeURIComponent(id)}/save`,
      { method: "POST", body: "{}" },
    ),
  reviseSelection: async (
    chapterId: string,
    body: import("./types").SelectionReviseRequest,
    opts?: {
      signal?: AbortSignal;
      onMeta?: (meta: { routed_agent: string }) => void;
      onDelta?: (text: string) => void;
    },
  ): Promise<import("./types").SelectionReviseDone> => {
    const res = await fetch(
      `/api/chapters/${encodeURIComponent(chapterId)}/revise-selection`,
      {
        method: "POST",
        headers: {
          Accept: "text/event-stream",
          "Content-Type": "application/json",
        },
        body: JSON.stringify(body),
        signal: opts?.signal,
      },
    );
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        /* ignore */
      }
      throw new Error(msg);
    }
    if (!res.body) throw new Error("无响应流");
    return readReviseSelectionSse(res.body, opts);
  },
};

async function readReviseSelectionSse(
  body: ReadableStream<Uint8Array>,
  opts?: {
    onMeta?: (meta: { routed_agent: string }) => void;
    onDelta?: (text: string) => void;
  },
): Promise<import("./types").SelectionReviseDone> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buf = "";
  let done: import("./types").SelectionReviseDone | null = null;
  let errorMsg: string | null = null;

  const flushBlock = (block: string) => {
    const lines = block.split(/\r?\n/);
    let event = "message";
    const dataLines: string[] = [];
    for (const line of lines) {
      if (line.startsWith("event:")) event = line.slice(6).trim();
      else if (line.startsWith("data:")) dataLines.push(line.slice(5).trimStart());
    }
    if (dataLines.length === 0) return;
    const data = dataLines.join("\n");
    try {
      const j = JSON.parse(data);
      if (event === "meta") opts?.onMeta?.(j);
      else if (event === "delta" && typeof j.text === "string") opts?.onDelta?.(j.text);
      else if (event === "done") done = j as import("./types").SelectionReviseDone;
      else if (event === "error") errorMsg = j.error ?? data;
    } catch {
      /* keep-alive / partial */
    }
  };

  while (true) {
    const { value, done: eof } = await reader.read();
    if (eof) break;
    buf += decoder.decode(value, { stream: true });
    let idx: number;
    while ((idx = buf.indexOf("\n\n")) >= 0) {
      const block = buf.slice(0, idx);
      buf = buf.slice(idx + 2);
      flushBlock(block);
    }
    if (errorMsg) throw new Error(errorMsg);
    if (done) return done;
  }
  if (buf.trim()) flushBlock(buf);
  if (errorMsg) throw new Error(errorMsg);
  if (!done) throw new Error("选区改写未完成");
  return done;
}

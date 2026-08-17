import { useCallback, useEffect, useState } from "react";
import { api } from "../api/client";
import {
  globalCraftLabel,
  type GlobalCraftDomain,
} from "../globalCraftDomains";
import type {
  CompareProfile,
  EffectsMergeCluster,
  GlobalEffectDetail,
  GlobalEffectListItem,
  GlobalExtractJob,
  GlobalVariant,
} from "../types";

type Props = {
  domain: GlobalCraftDomain;
  selectedId: string | null;
  onSelect: (id: string) => void;
};

export function GlobalCraftsPane({ domain, selectedId, onSelect }: Props) {
  const [q, setQ] = useState("");
  const [list, setList] = useState<GlobalEffectListItem[]>([]);
  const [total, setTotal] = useState(0);
  const [detail, setDetail] = useState<GlobalEffectDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [exportMsg, setExportMsg] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState({
    name: "",
    when_to_use: "",
    prompt_block: "",
  });

  const [novels, setNovels] = useState<{ name: string; path: string }[]>([]);
  const [extractFile, setExtractFile] = useState("");
  const [extractChapters, setExtractChapters] = useState("");
  const [extractChunks, setExtractChunks] = useState("");
  const [extractCharacter, setExtractCharacter] = useState("");
  const [extractParallel, setExtractParallel] = useState(true);
  const [jobId, setJobId] = useState<string | null>(null);
  const [job, setJob] = useState<GlobalExtractJob | null>(null);

  const [profiles, setProfiles] = useState<CompareProfile[]>([]);
  const [mergeProfile, setMergeProfile] = useState("");
  const [mergeClusters, setMergeClusters] = useState<
    (EffectsMergeCluster & { selected: boolean })[]
  >([]);
  const [mergeWarnings, setMergeWarnings] = useState<string[]>([]);
  const [mergeBusy, setMergeBusy] = useState(false);

  const allowSmartMerge = domain !== "worldview" && domain !== "writing_style";
  const label = globalCraftLabel(domain);

  const refreshList = useCallback(async () => {
    const res = await api.globalEffects({
      q: q || undefined,
      domain,
      limit: 100,
    });
    setList(res.effects);
    setTotal(res.total);
  }, [q, domain]);

  const refreshDetail = useCallback(async (id: string) => {
    const d = await api.globalEffect(id);
    setDetail(d);
    setDraft({
      name: d.name,
      when_to_use: d.when_to_use,
      prompt_block: d.prompt_block ?? "",
    });
    setEditing(false);
  }, []);

  useEffect(() => {
    setJobId(null);
    setJob(null);
    setMergeClusters([]);
    setMergeWarnings([]);
    setQ("");
    setExtractCharacter("");
  }, [domain]);

  // 搜索防抖：避免每键击立刻拉 100 条
  const [debouncedQ, setDebouncedQ] = useState(q);
  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedQ(q), 250);
    return () => window.clearTimeout(t);
  }, [q]);

  const refreshListDebounced = useCallback(async () => {
    const res = await api.globalEffects({
      q: debouncedQ || undefined,
      domain,
      limit: 100,
    });
    setList(res.effects);
    setTotal(res.total);
  }, [debouncedQ, domain]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        setError(null);
        await refreshListDebounced();
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [refreshListDebounced]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const res = await api.globalExtractorNovels();
        if (!cancelled) {
          setNovels(res.novels);
          if (res.novels.length === 1) setExtractFile(res.novels[0].name);
        }
      } catch {
        /* ignore empty extractor */
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const r = await api.compareProfiles();
        if (cancelled) return;
        setProfiles(r.profiles ?? []);
        const def =
          r.default_auditor || r.default || r.profiles?.[0]?.name || "";
        setMergeProfile(def);
      } catch {
        /* ignore */
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        setError(null);
        await refreshDetail(selectedId);
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedId, refreshDetail]);

  useEffect(() => {
    if (!jobId) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      try {
        const j = await api.globalExtractJob(jobId);
        if (cancelled) return;
        setJob(j);
        if (j.status === "running") {
          timer = setTimeout(tick, 1500);
        } else if (j.status === "committed" || j.status === "failed") {
          await refreshList();
        }
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      }
    };
    void tick();
    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
    };
  }, [jobId, refreshList]);

  async function saveEffect() {
    if (!selectedId) return;
    try {
      setError(null);
      await api.updateGlobalEffect(selectedId, draft);
      await refreshDetail(selectedId);
      await refreshList();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function createEffect() {
    const name = window.prompt("新效果卡名称");
    if (!name?.trim()) return;
    try {
      setError(null);
      const created = await api.createGlobalEffect({
        name: name.trim(),
        domain,
      });
      const id =
        (created as { id?: string }).id ||
        (created as { effect?: { id?: string } }).effect?.id;
      await refreshList();
      if (id) onSelect(id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function deleteEffect() {
    if (!selectedId || !detail) return;
    if (!window.confirm(`删除效果卡「${detail.name}」及其全部 variants？`)) return;
    try {
      setError(null);
      await api.deleteGlobalEffect(selectedId);
      setDetail(null);
      await refreshList();
      // 清空选中：选空字符串由 hash 处理；若父组件要求 string，点列表即可
      onSelect("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function addVariant() {
    if (!selectedId) return;
    const label = window.prompt("新 variant 标签", "组合");
    if (label == null) return;
    try {
      setError(null);
      await api.createGlobalVariant(selectedId, { label });
      await refreshDetail(selectedId);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function saveVariant(v: GlobalVariant, patch: Partial<GlobalVariant>) {
    try {
      setError(null);
      await api.updateGlobalVariant(v.id, {
        label: patch.label,
        structure: patch.structure,
        example_anon: patch.example_anon,
        fit: patch.fit,
        avoid: patch.avoid,
        source_refs: patch.source_refs,
      });
      if (selectedId) await refreshDetail(selectedId);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function deleteVariant(v: GlobalVariant) {
    if (!window.confirm(`删除 variant「${v.label || v.id}」？`)) return;
    try {
      setError(null);
      await api.deleteGlobalVariant(v.id);
      if (selectedId) await refreshDetail(selectedId);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function startExtract(kindOverride?: string, parallel = false) {
    if (!extractFile) {
      setError("请选择参考小说");
      return;
    }
    try {
      setError(null);
      setJob(null);
      const res = await api.startGlobalExtract({
        file: extractFile,
        chapters: extractChapters.trim() || undefined,
        chunks: extractChunks.trim() || undefined,
        kind: kindOverride ?? domain,
        character: extractCharacter.trim() || undefined,
        parallel: kindOverride === "all" ? parallel : undefined,
      });
      setJobId(res.job_id);
      const j = await api.globalExtractJob(res.job_id);
      setJob(j);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function confirmExtract() {
    if (!jobId) return;
    try {
      setError(null);
      const r = await api.confirmGlobalExtract(jobId);
      setExportMsg(
        `已写入：效果 ${r.effects_upserted} · variants +${r.variants_inserted}/~${r.variants_updated}`,
      );
      const j = await api.globalExtractJob(jobId);
      setJob(j);
      await refreshList();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function discardExtract() {
    if (!jobId) return;
    try {
      setError(null);
      await api.discardGlobalExtract(jobId);
      const j = await api.globalExtractJob(jobId);
      setJob(j);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function runMergePropose() {
    if (!mergeProfile) {
      setError("请选择合并所用模型");
      return;
    }
    setMergeBusy(true);
    setError(null);
    setMergeWarnings([]);
    try {
      const res = await api.globalEffectsMergePropose({
        profile: mergeProfile,
        domain,
      });
      setMergeClusters(
        (res.clusters ?? []).map((c) => ({ ...c, selected: true })),
      );
      setMergeWarnings(res.warnings ?? []);
      if (!(res.clusters ?? []).length) {
        setExportMsg("未发现可合并的相似簇");
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setMergeBusy(false);
    }
  }

  async function applyMergeSelected() {
    const chosen = mergeClusters.filter((c) => c.selected && c.merge_ids.length);
    if (!chosen.length) {
      setError("请至少勾选一个合并簇");
      return;
    }
    if (
      !window.confirm(
        `确认合并 ${chosen.length} 组？并入卡将被删除，variants 迁到保留卡。`,
      )
    ) {
      return;
    }
    setMergeBusy(true);
    setError(null);
    try {
      const res = await api.globalEffectsMergeApply({
        clusters: chosen.map(({ selected: _s, ...c }) => c),
      });
      setExportMsg(
        `已合并 ${res.applied} 组，删除 ${res.deleted_effect_ids?.length ?? 0} 张卡`,
      );
      setMergeWarnings(res.warnings ?? []);
      setMergeClusters([]);
      await refreshList();
      if (selectedId && res.deleted_effect_ids?.includes(selectedId)) {
        onSelect("");
        setDetail(null);
      } else if (selectedId) {
        await refreshDetail(selectedId);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setMergeBusy(false);
    }
  }

  const nameById = (id: string) =>
    list.find((e) => e.id === id)?.name || id.slice(0, 8);

  return (
    <div className="global-crafts pane">
      <div className="pane-header">
        <h2>{label}</h2>
        <p className="muted">
          本机 ~/.xujing/global_crafts.db · domain={domain}（可编辑；网页提取 = /api/global-crafts，同 CLI /gc）
        </p>
        <div className="row gap">
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="搜索效果名 / 用法…"
          />
          <button type="button" onClick={() => createEffect()}>
            新建
          </button>
          <button
            type="button"
            onClick={async () => {
              try {
                setExportMsg(null);
                await api.exportGlobalCrafts(domain);
                setExportMsg("已导出全局技法 JSON");
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e));
              }
            }}
          >
            导出
          </button>
        </div>
        {exportMsg && <p className="ok">{exportMsg}</p>}
        {error && <p className="error">{error}</p>}
      </div>

      <section className="global-extract-box">
        <h3>从参考小说提取（{label}）</h3>
        <div className="row gap wrap">
          <select
            value={extractFile}
            onChange={(e) => setExtractFile(e.target.value)}
          >
            <option value="">选择 extractor/ 小说…</option>
            {novels.map((n) => (
              <option key={n.name} value={n.name}>
                {n.name}
              </option>
            ))}
          </select>
          <input
            value={extractChapters}
            onChange={(e) => setExtractChapters(e.target.value)}
            placeholder="按章：5 / 2-5 / *；与 chunks 互斥"
            title="对应 CLI --chapter[=]；填了则按章切分"
          />
          <input
            value={extractChunks}
            onChange={(e) => setExtractChunks(e.target.value)}
            placeholder="按token装箱：1- / 2-5 / *；与 chapters 互斥"
            title="对应 CLI --chunk[=]；填了则按 chunk_tokens 装箱"
          />
          {domain === "character_case" && (
            <input
              value={extractCharacter}
              onChange={(e) => setExtractCharacter(e.target.value)}
              placeholder="聚焦角色名（可选，只提取该角色）"
              title="对应 CLI --character=名字；留空提取全书角色"
            />
          )}
          <button
            type="button"
            className="primary"
            disabled={job?.status === "running"}
            onClick={() => startExtract()}
          >
            开始分析
          </button>
          <label className="row gap" title="默认开启；对应 CLI /gc run all（默认并行）/ --sequential；并发数见 xujing.toml [extractor].max_parallel">
            <input
              type="checkbox"
              checked={extractParallel}
              onChange={(e) => setExtractParallel(e.target.checked)}
            />
            全量并行
          </label>
          <button
            type="button"
            disabled={job?.status === "running"}
            title="八类默认并行全量提取；默认按 token 装箱；先点名主角+4；各域全书同款切窗"
            onClick={() => startExtract("all", extractParallel)}
          >
            提取全部
          </button>
        </div>
        {job && (
          <div className="extract-job">
            <p>
              <strong>状态：</strong>
              {job.status} · {job.progress}
            </p>
            {job.error && <p className="error">{job.error}</p>}
            {job.summary && (
              <p className="muted">
                {job.summary.chapters_analyzed} 章 · {job.summary.effects} 效果 ·{" "}
                {job.summary.variants} variants · {job.summary.paragraphs} 段
              </p>
            )}
            {job.status === "committed" && (
              <p className="muted">已按章自动写入全局库，列表已刷新。</p>
            )}
            {job.status === "awaiting_confirm" && (
              <div className="row gap">
                <button type="button" className="primary" onClick={() => confirmExtract()}>
                  确认写入全局库
                </button>
                <button type="button" onClick={() => discardExtract()}>
                  丢弃
                </button>
              </div>
            )}
          </div>
        )}
      </section>

      {allowSmartMerge && (
      <section className="global-extract-box global-merge-box">
        <h3>智能合并</h3>
        <p className="muted">
          用选定模型浏览全部效果卡，提出相似簇草案；确认后再写库（保留一张、迁入
          variants、删除其余）。
        </p>
        <div className="row gap wrap">
          <label className="merge-model-label">
            模型
            <select
              value={mergeProfile}
              onChange={(e) => setMergeProfile(e.target.value)}
              disabled={mergeBusy}
            >
              <option value="">选择 profile…</option>
              {profiles.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} · {p.model}
                  {!p.has_api_key && p.provider !== "stub" ? "（缺 key）" : ""}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            className="primary"
            disabled={mergeBusy || !mergeProfile}
            onClick={() => void runMergePropose()}
          >
            {mergeBusy ? "分析中…" : "分析相似条目"}
          </button>
          {mergeClusters.length > 0 && (
            <button
              type="button"
              disabled={mergeBusy}
              onClick={() => void applyMergeSelected()}
            >
              确认合并选中簇
            </button>
          )}
        </div>
        {mergeWarnings.length > 0 && (
          <ul className="merge-warnings muted">
            {mergeWarnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        )}
        {mergeClusters.length > 0 && (
          <ul className="merge-clusters">
            {mergeClusters.map((c, i) => (
              <li key={`${c.keep_id}-${i}`}>
                <label>
                  <input
                    type="checkbox"
                    checked={c.selected}
                    disabled={mergeBusy}
                    onChange={(e) => {
                      const on = e.target.checked;
                      setMergeClusters((prev) =>
                        prev.map((x, j) =>
                          j === i ? { ...x, selected: on } : x,
                        ),
                      );
                    }}
                  />
                  <span>
                    保留「{nameById(c.keep_id)}」← 并入{" "}
                    {c.merge_ids.map((id) => nameById(id)).join("、")}
                    {c.reason ? ` · ${c.reason}` : ""}
                    {c.name ? ` · 新名「${c.name}」` : ""}
                  </span>
                </label>
              </li>
            ))}
          </ul>
        )}
      </section>
      )}

      <div className="global-crafts-body">
        <aside className="global-list">
          <div className="muted">共 {total} 条</div>
          <ul>
            {list.map((e) => (
              <li key={e.id}>
                <button
                  type="button"
                  className={selectedId === e.id ? "active" : ""}
                  onClick={() => onSelect(e.id)}
                >
                  <strong>{e.name}</strong>
                  <span className="muted">{e.when_to_use || e.slug}</span>
                </button>
              </li>
            ))}
            {list.length === 0 && (
              <li className="muted">
                {`暂无效果卡。上方选书提取，或 CLI：/gc run ${domain === "paragraph_effect" ? "pe" : domain === "chapter_outline" ? "co" : domain === "character_case" ? "cc" : domain === "shuangdian" ? "sd" : domain === "volume_outline" ? "vo" : domain === "writing_style" ? "ws" : domain === "foreshadowing" ? "fh" : "wv"} …`}

              </li>
            )}
          </ul>
        </aside>
        <section className="global-detail">
          {!detail && <p className="muted">选择左侧效果卡查看 / 编辑</p>}
          {detail && (
            <>
              <div className="row gap">
                {!editing ? (
                  <>
                    <button type="button" onClick={() => setEditing(true)}>
                      编辑
                    </button>
                    <button type="button" className="danger" onClick={() => deleteEffect()}>
                      删除
                    </button>
                  </>
                ) : (
                  <>
                    <button type="button" className="primary" onClick={() => saveEffect()}>
                      保存
                    </button>
                    <button type="button" onClick={() => setEditing(false)}>
                      取消
                    </button>
                  </>
                )}
              </div>
              {!editing ? (
                <>
                  <h3>{detail.name}</h3>
                  <p>
                    <code>{detail.slug}</code> · v{detail.version} · {detail.domain}
                  </p>
                  {detail.when_to_use && (
                    <p>
                      <strong>何时用：</strong>
                      {detail.when_to_use}
                    </p>
                  )}
                  {detail.prompt_block && (
                    <pre className="prompt-block">{detail.prompt_block}</pre>
                  )}
                  {(domain === "worldview" ||
                    domain === "character_case" ||
                    domain === "shuangdian" ||
                    domain === "volume_outline" ||
                    domain === "writing_style" ||
                    domain === "foreshadowing") &&
                    detail.profile_json && (
                      <details open>
                        <summary>
                          {domain === "character_case"
                            ? "角色档案（profile_json）"
                            : domain === "shuangdian"
                              ? "爽点参数（profile_json）"
                              : domain === "volume_outline"
                                ? "卷结构卡（profile_json）"
                                : domain === "writing_style"
                                  ? "文风九维（profile_json）"
                                  : domain === "foreshadowing"
                                    ? "伏笔节奏卡（profile_json）"
                                : "结构化设定（profile_json）"}
                        </summary>
                        <pre className="prompt-block">
                          {(() => {
                            try {
                              return JSON.stringify(
                                JSON.parse(detail.profile_json),
                                null,
                                2,
                              );
                            } catch {
                              return detail.profile_json;
                            }
                          })()}
                        </pre>
                      </details>
                    )}
                </>
              ) : (
                <div className="edit-form">
                  <label>
                    名称
                    <input
                      value={draft.name}
                      onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                    />
                  </label>
                  <label>
                    何时用
                    <textarea
                      value={draft.when_to_use}
                      onChange={(e) =>
                        setDraft({ ...draft, when_to_use: e.target.value })
                      }
                      rows={2}
                    />
                  </label>
                  <label>
                    prompt_block
                    <textarea
                      value={draft.prompt_block}
                      onChange={(e) =>
                        setDraft({ ...draft, prompt_block: e.target.value })
                      }
                      rows={6}
                    />
                  </label>
                </div>
              )}
              <div className="row gap">
                <h4>表达组合（{detail.variants.length}）</h4>
                <button type="button" onClick={() => addVariant()}>
                  加 variant
                </button>
              </div>
              {detail.variants.map((v) => (
                <VariantEditor
                  key={v.id}
                  variant={v}
                  onSave={(patch) => saveVariant(v, patch)}
                  onDelete={() => deleteVariant(v)}
                />
              ))}
            </>
          )}
        </section>
      </div>
    </div>
  );
}

function VariantEditor({
  variant,
  onSave,
  onDelete,
}: {
  variant: GlobalVariant;
  onSave: (patch: Partial<GlobalVariant>) => void;
  onDelete: () => void;
}) {
  const [edit, setEdit] = useState(false);
  const [d, setD] = useState(variant);
  useEffect(() => {
    setD(variant);
    setEdit(false);
  }, [variant]);

  return (
    <article className="variant-card">
      {!edit ? (
        <>
          <div className="row gap">
            <h5>{variant.label || "未命名组合"}</h5>
            <button type="button" onClick={() => setEdit(true)}>
              改
            </button>
            <button type="button" className="danger" onClick={onDelete}>
              删
            </button>
          </div>
          <p>
            <strong>结构：</strong>
            {variant.structure || "—"}
          </p>
          <p>
            <strong>因素：</strong>
            {variant.factors_json}
          </p>
          {variant.example_anon && (
            <p>
              <strong>匿名例：</strong>
              {variant.example_anon}
            </p>
          )}
          {variant.fit && (
            <p>
              <strong>适合：</strong>
              {variant.fit}
            </p>
          )}
          {variant.avoid && (
            <p>
              <strong>避免：</strong>
              {variant.avoid}
            </p>
          )}
        </>
      ) : (
        <div className="edit-form">
          <label>
            标签
            <input
              value={d.label}
              onChange={(e) => setD({ ...d, label: e.target.value })}
            />
          </label>
          <label>
            结构
            <input
              value={d.structure}
              onChange={(e) => setD({ ...d, structure: e.target.value })}
            />
          </label>
          <label>
            匿名例
            <textarea
              value={d.example_anon}
              onChange={(e) => setD({ ...d, example_anon: e.target.value })}
              rows={3}
            />
          </label>
          <label>
            适合
            <input value={d.fit} onChange={(e) => setD({ ...d, fit: e.target.value })} />
          </label>
          <label>
            避免
            <input
              value={d.avoid}
              onChange={(e) => setD({ ...d, avoid: e.target.value })}
            />
          </label>
          <div className="row gap">
            <button
              type="button"
              className="primary"
              onClick={() => {
                onSave(d);
                setEdit(false);
              }}
            >
              保存
            </button>
            <button type="button" onClick={() => setEdit(false)}>
              取消
            </button>
          </div>
        </div>
      )}
    </article>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, getProjectPath } from "../api/client";
import { AgentChat } from "../components/AgentChat";
import { ChapterTree } from "../components/ChapterTree";
import { EditorPane } from "../components/EditorPane";
import { ProposalCard } from "../components/ProposalCard";
import type { GoalItem, RightPaneSection } from "../types";

const CHAT_H_KEY = "xujing.chatH";

type Props = {
  leftOpen: boolean;
  rightOpen: boolean;
  onCloseDrawers: () => void;
};

export function WriteDesk({ leftOpen, rightOpen, onCloseDrawers }: Props) {
  const { chapterId } = useParams();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const [editorMode, setEditorMode] = useState<"edit" | "preview">("edit");
  const [draft, setDraft] = useState("");
  const [title, setTitle] = useState("");
  const [saving, setSaving] = useState(false);
  const [rightSection, setRightSection] = useState<RightPaneSection>("proposals");
  const [goals, setGoals] = useState<GoalItem[]>([]);
  const [chatH, setChatH] = useState(
    () => Number(localStorage.getItem(CHAT_H_KEY)) || 220,
  );
  const dragChat = useRef(false);
  const chatHRef = useRef(chatH);

  const metaQ = useQuery({ queryKey: ["meta"], queryFn: () => api.meta() });
  const outlineQ = useQuery({
    queryKey: ["outline"],
    queryFn: async () => {
      try {
        return await api.outlineTree();
      } catch {
        return null;
      }
    },
  });
  const chaptersQ = useQuery({
    queryKey: ["chapters"],
    queryFn: () => api.chapters(),
  });
  const chapterQ = useQuery({
    queryKey: ["chapter", chapterId],
    queryFn: () => api.chapter(chapterId!),
    enabled: !!chapterId,
  });
  const proposalsQ = useQuery({
    queryKey: ["proposals"],
    queryFn: () => api.proposals(),
    refetchInterval: 15_000,
  });

  useEffect(() => {
    if (chapterQ.data) {
      setDraft(chapterQ.data.body ?? "");
      setTitle(chapterQ.data.title ?? "");
      setRightSection("meta");
    } else if (!chapterId) {
      setDraft("");
      setTitle("");
    }
  }, [chapterQ.data, chapterId]);

  useEffect(() => {
    chatHRef.current = chatH;
  }, [chatH]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!dragChat.current) return;
      const h = Math.min(Math.max(window.innerHeight - e.clientY, 120), window.innerHeight * 0.55);
      chatHRef.current = h;
      document.documentElement.style.setProperty("--chat-h", `${h}px`);
      setChatH(h);
    };
    const onUp = () => {
      if (!dragChat.current) return;
      dragChat.current = false;
      localStorage.setItem(CHAT_H_KEY, String(chatHRef.current));
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  const selectChapter = useCallback(
    (id: string, chapterNo?: number, bodyChapterId?: string | null) => {
      const list = chaptersQ.data ?? [];
      const byBody = bodyChapterId
        ? list.find((c) => c.id === bodyChapterId)
        : undefined;
      const byNo =
        chapterNo != null
          ? list.find((c) => Number(c.chapter_no) === Number(chapterNo))
          : undefined;
      const byId = list.find((c) => c.id === id);
      const target = byBody?.id ?? byNo?.id ?? byId?.id ?? bodyChapterId ?? id;
      navigate(`/write/${encodeURIComponent(target)}`);
      onCloseDrawers();
    },
    [navigate, onCloseDrawers, chaptersQ.data],
  );

  const saveDraft = async () => {
    if (!chapterId) return;
    setSaving(true);
    try {
      await api.saveDraft(chapterId, { title, body: draft, note: "draft" });
      await qc.invalidateQueries({ queryKey: ["chapter", chapterId] });
      await qc.invalidateQueries({ queryKey: ["chapters"] });
      await qc.invalidateQueries({ queryKey: ["outline"] });
    } finally {
      setSaving(false);
    }
  };

  const commit = async () => {
    if (!chapterId) return;
    setSaving(true);
    try {
      await api.saveDraft(chapterId, { title, body: draft, note: "pre-commit" });
      await api.commitChapter(chapterId);
      await qc.invalidateQueries({ queryKey: ["chapter", chapterId] });
      await qc.invalidateQueries({ queryKey: ["chapters"] });
      await qc.invalidateQueries({ queryKey: ["outline"] });
      await qc.invalidateQueries({ queryKey: ["proposals"] });
    } finally {
      setSaving(false);
    }
  };

  const pending = (proposalsQ.data ?? []).filter((p) => p.status === "pending");
  const projectPath = getProjectPath() || metaQ.data?.project || "";

  return (
    <div className="write-desk" style={{ ["--chat-h" as string]: `${chatH}px` }}>
      <div className="write-main">
        <div
          className={`drawer-overlay${leftOpen || rightOpen ? " open" : ""}`}
          onClick={onCloseDrawers}
        />
        <aside className={`rail${leftOpen ? " open" : ""}`}>
          <div className="rail-path" title={projectPath}>
            {projectPath || "项目路径未设置"}
          </div>
          <ChapterTree
            tree={outlineQ.data ?? null}
            chapters={chaptersQ.data ?? []}
            activeChapterId={chapterId}
            onSelectChapter={selectChapter}
            onOpenLore={() => {
              setRightSection("lore");
            }}
            onOpenCharacters={() => {
              setRightSection("characters");
            }}
          />
        </aside>

        <EditorPane
          chapter={chapterQ.data ?? null}
          loading={!!chapterId && chapterQ.isLoading}
          mode={editorMode}
          draft={draft}
          title={title}
          saving={saving}
          onModeChange={setEditorMode}
          onDraftChange={setDraft}
          onTitleChange={setTitle}
          onSaveDraft={() => void saveDraft()}
          onCommit={() => void commit()}
        />

        <aside className={`rail rail-right${rightOpen ? " open" : ""}`}>
          <p className="rail-section-title">
            {rightSection === "proposals" && "待审提案"}
            {rightSection === "goals" && "目标清单"}
            {rightSection === "meta" && "章节信息"}
            {rightSection === "lore" && "设定"}
            {rightSection === "characters" && "角色"}
          </p>

          {(rightSection === "proposals" || rightSection === "goals") && (
            <>
              <div className="toolbar-row">
                <button
                  type="button"
                  className={rightSection === "proposals" ? "active" : "ghost"}
                  onClick={() => setRightSection("proposals")}
                >
                  提案
                </button>
                <button
                  type="button"
                  className={rightSection === "goals" ? "active" : "ghost"}
                  onClick={() => setRightSection("goals")}
                >
                  目标
                </button>
                <button
                  type="button"
                  className="ghost"
                  onClick={() => setRightSection("meta")}
                >
                  元数据
                </button>
              </div>
            </>
          )}

          {rightSection === "proposals" && (
            <div className="proposal-list">
              {pending.length === 0 && <p className="muted">暂无待审提案</p>}
              {pending.map((p) => (
                <ProposalCard
                  key={p.id}
                  proposal={p}
                  onChanged={() => void qc.invalidateQueries({ queryKey: ["proposals"] })}
                />
              ))}
            </div>
          )}

          {rightSection === "goals" && (
            <ul className="goal-list">
              {goals.length === 0 && <li className="muted">目标清单占位 — 对话后更新</li>}
              {goals.map((g) => (
                <li key={g.id}>
                  <span className="status-light grey" />
                  <span>
                    [{g.status}] {g.title}
                  </span>
                </li>
              ))}
            </ul>
          )}

          {rightSection === "meta" && (
            <div className="chapter-meta">
              {chapterQ.data ? (
                <dl>
                  <dt>编号</dt>
                  <dd>第 {chapterQ.data.chapter_no} 章</dd>
                  <dt>状态</dt>
                  <dd>{chapterQ.data.status}</dd>
                  <dt>字数</dt>
                  <dd>{chapterQ.data.word_count}</dd>
                  <dt>版本</dt>
                  <dd>{chapterQ.data.version ?? "—"}</dd>
                </dl>
              ) : (
                <p className="muted">未选择章节</p>
              )}
              <div className="toolbar-row" style={{ marginTop: "var(--space-3)" }}>
                <button type="button" className="ghost" onClick={() => setRightSection("proposals")}>
                  查看提案
                </button>
              </div>
            </div>
          )}

          {rightSection === "lore" && (
            <p className="muted">设定条目将在此展示（从项目库筛选）。当前为占位。</p>
          )}
          {rightSection === "characters" && (
            <p className="muted">角色列表将在此展示。当前为占位。</p>
          )}
        </aside>
      </div>

      <AgentChat
        chapterNo={chapterQ.data?.chapter_no}
        height={chatH}
        onResizeStart={() => {
          dragChat.current = true;
        }}
        onProposalEvent={() => void qc.invalidateQueries({ queryKey: ["proposals"] })}
        onGoals={(items) => {
          setGoals(items);
          setRightSection("goals");
        }}
      />
    </div>
  );
}

import { useEffect, useRef, useState, type MouseEvent } from "react";
import { api, streamChat } from "../api/client";
import { ProposalCard } from "./ProposalCard";
import { StageBar } from "./StageBar";
import type { AgentKind, ChatEvent, GoalItem, Proposal } from "../types";

const AGENTS: { id: AgentKind; label: string }[] = [
  { id: "director", label: "导演" },
  { id: "setting", label: "设定" },
  { id: "outline", label: "大纲" },
  { id: "writer", label: "写手" },
  { id: "curator", label: "策展" },
];

type ChatLine = {
  id: string;
  role: "assistant" | "system" | "error";
  text: string;
};

type Props = {
  chapterNo?: number;
  height: number;
  onResizeStart: (e: MouseEvent) => void;
  onProposalEvent?: () => void;
  onGoals?: (items: GoalItem[]) => void;
};

export function AgentChat({
  chapterNo,
  height,
  onResizeStart,
  onProposalEvent,
  onGoals,
}: Props) {
  const [agent, setAgent] = useState<AgentKind>("writer");
  const [input, setInput] = useState("");
  const [lines, setLines] = useState<ChatLine[]>([]);
  const [streaming, setStreaming] = useState(false);
  const [stage, setStage] = useState<string | null>(null);
  const [showStage, setShowStage] = useState(false);
  const [liveProposals, setLiveProposals] = useState<Proposal[]>([]);
  const abortRef = useRef<AbortController | null>(null);
  const streamEl = useRef<HTMLDivElement>(null);

  useEffect(() => {
    streamEl.current?.scrollTo({ top: streamEl.current.scrollHeight });
  }, [lines, liveProposals]);

  const send = async () => {
    const message = input.trim();
    if (!message || streaming) return;
    setInput("");
    setLines((prev) => [
      ...prev,
      { id: crypto.randomUUID(), role: "system", text: `你 → ${AGENTS.find((a) => a.id === agent)?.label}: ${message}` },
    ]);
    setStreaming(true);
    setShowStage(agent === "writer");
    setStage(null);
    setLiveProposals([]);
    const ac = new AbortController();
    abortRef.current = ac;
    let deltaBuf = "";

    try {
      await streamChat(
        { message, agent, chapterNo },
        {
          signal: ac.signal,
          onEvent: (ev: ChatEvent) => {
            if (ev.type === "stage_changed" && "stage" in ev) {
              setStage(String(ev.stage));
              setShowStage(true);
            } else if (ev.type === "content_delta" && "text" in ev) {
              deltaBuf += String(ev.text);
              const text = deltaBuf;
              setLines((prev) => {
                const last = prev[prev.length - 1];
                if (last?.role === "assistant" && last.id.startsWith("delta-")) {
                  return [...prev.slice(0, -1), { ...last, text }];
                }
                return [
                  ...prev,
                  { id: `delta-${crypto.randomUUID()}`, role: "assistant", text },
                ];
              });
            } else if (ev.type === "proposal_ready" && "proposalId" in ev) {
              const p: Proposal = {
                id: String(ev.proposalId),
                project_id: "",
                session_id: "",
                agent_id: agent,
                status: String(ev.status ?? "pending"),
                created_at: new Date().toISOString(),
                updated_at: new Date().toISOString(),
              };
              setLiveProposals((prev) => [p, ...prev]);
              onProposalEvent?.();
            } else if (ev.type === "goal_updated" && "items" in ev) {
              onGoals?.(ev.items as GoalItem[]);
            } else if (ev.type === "error" && "message" in ev) {
              setLines((prev) => [
                ...prev,
                {
                  id: crypto.randomUUID(),
                  role: "error",
                  text: String(ev.message),
                },
              ]);
            } else if (ev.type === "done") {
              setStage("done");
            } else if (
              ev.type === "generated" ||
              ev.type === "fixed" ||
              ev.type === "submitted" ||
              ev.type === "start" ||
              ev.type === "audited"
            ) {
              /* informational lifecycle — ignore or soft-log */
            }
          },
        },
      );
    } catch (e) {
      if ((e as Error).name !== "AbortError") {
        setLines((prev) => [
          ...prev,
          {
            id: crypto.randomUUID(),
            role: "error",
            text: e instanceof Error ? e.message : String(e),
          },
        ]);
      }
    } finally {
      setStreaming(false);
      abortRef.current = null;
    }
  };

  return (
    <section className="agent-chat" style={{ height }}>
      <div className="chat-resize" onMouseDown={onResizeStart} title="拖动调整高度" />
      <div className="chat-header">
        <label className="muted" htmlFor="agent-select">
          Agent
        </label>
        <select
          id="agent-select"
          value={agent}
          onChange={(e) => setAgent(e.target.value as AgentKind)}
          disabled={streaming}
        >
          {AGENTS.map((a) => (
            <option key={a.id} value={a.id}>
              {a.label}
            </option>
          ))}
        </select>
        {streaming && (
          <button
            type="button"
            className="ghost"
            onClick={() => abortRef.current?.abort()}
          >
            停止
          </button>
        )}
        <span className="muted" style={{ marginLeft: "auto", fontSize: "0.8rem" }}>
          {streaming ? "流式输出中…" : "就绪"}
        </span>
      </div>
      <StageBar stage={stage} visible={showStage} />
      <div className="chat-stream" ref={streamEl}>
        {lines.length === 0 && (
          <p className="muted">向 Agent 发送指令，例如「写第 3 章开场」。</p>
        )}
        {lines.map((l) => (
          <div key={l.id} className={`chat-msg ${l.role}`}>
            {l.text}
          </div>
        ))}
        {liveProposals.length > 0 && (
          <div className="proposal-list" style={{ marginTop: "var(--space-3)" }}>
            {liveProposals.map((p) => (
              <ProposalCard
                key={p.id}
                proposal={p}
                onChanged={() => {
                  void api.proposals().then(() => onProposalEvent?.());
                }}
              />
            ))}
          </div>
        )}
      </div>
      <div className="chat-compose">
        <textarea
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="输入消息…"
          rows={2}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              void send();
            }
          }}
        />
        <button type="button" className="primary" disabled={streaming || !input.trim()} onClick={() => void send()}>
          发送
        </button>
      </div>
    </section>
  );
}

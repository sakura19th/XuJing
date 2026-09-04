import type { WriterStage } from "../types";

const STAGES: { id: WriterStage; label: string }[] = [
  { id: "generate", label: "生成" },
  { id: "audit", label: "审计" },
  { id: "fix", label: "修订" },
  { id: "pending", label: "待批" },
  { id: "done", label: "完成" },
];

const ORDER = STAGES.map((s) => s.id);

function normalize(stage: string | null | undefined): WriterStage | null {
  if (!stage) return null;
  const s = stage.toLowerCase();
  if (s === "generate" || s === "generating") return "generate";
  if (s === "audit" || s === "auditing") return "audit";
  if (s === "fix" || s === "fixing") return "fix";
  if (s === "pending" || s === "submit" || s === "submitted") return "pending";
  if (s === "done" || s === "complete") return "done";
  return stage;
}

type Props = {
  stage: string | null;
  visible?: boolean;
};

export function StageBar({ stage, visible }: Props) {
  if (!visible) return null;
  const current = normalize(stage);
  const idx = current ? ORDER.indexOf(current as WriterStage) : -1;

  return (
    <div className="stage-bar" aria-label="writer.loop 阶段">
      {STAGES.map((s, i) => {
        let cls = "stage-step";
        if (idx >= 0 && i < idx) cls += " done";
        if (idx >= 0 && i === idx) cls += " active";
        if (current === "done" && s.id === "done") cls = "stage-step done active";
        return (
          <div key={s.id} className={cls}>
            {s.label}
          </div>
        );
      })}
    </div>
  );
}

import type { LockInfo } from "../types";

export function LockBadge({ lock }: { lock: LockInfo | null }) {
  if (!lock) return <span className="lock-badge">…</span>;
  return (
    <span className={`lock-badge ${lock.held ? "held" : "idle"}`}>
      {lock.message}
      {!lock.held ? " · 可编辑" : ""}
    </span>
  );
}

import { api } from "../api/client";
import type { Proposal } from "../types";

type Props = {
  proposal: Proposal;
  onChanged?: () => void;
};

export function ProposalCard({ proposal, onChanged }: Props) {
  const pending = proposal.status === "pending";

  const approve = async () => {
    await api.approveProposal(proposal.id);
    onChanged?.();
  };
  const reject = async () => {
    await api.rejectProposal(proposal.id);
    onChanged?.();
  };

  return (
    <article className="proposal-card">
      <header>
        <span className="id">{proposal.id.slice(0, 8)}</span>
        <span className="status">{proposal.status}</span>
      </header>
      <div className="muted" style={{ fontSize: "0.8rem" }}>
        {proposal.agent_id || "agent"} · {proposal.updated_at || proposal.created_at}
      </div>
      {pending && (
        <div className="actions">
          <button type="button" className="primary" onClick={() => void approve()}>
            批准
          </button>
          <button type="button" className="danger" onClick={() => void reject()}>
            拒绝
          </button>
        </div>
      )}
    </article>
  );
}

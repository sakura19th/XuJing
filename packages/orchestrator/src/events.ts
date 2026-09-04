import { EventEmitter } from 'node:events';

/** SSE-oriented orchestrator events. */
export type OrchestratorEvent =
  | {
      type: 'stage_changed';
      stage: string;
      chapterNo?: number;
      agentId?: string;
    }
  | { type: 'content_delta'; text: string; role?: 'assistant' | 'narrative' }
  | {
      type: 'proposal_ready';
      proposalId: string;
      status: string;
      chapterNo?: number;
    }
  | {
      type: 'goal_updated';
      phase: string;
      items: Array<{ id: string; status: string; title: string }>;
    }
  | { type: 'error'; message: string }
  | { type: 'done' };

type Listener = (event: OrchestratorEvent) => void;

/**
 * Small event bus: subscribe via on/off, or consume as AsyncIterable for SSE.
 */
export class OrchestratorBus {
  private readonly ee = new EventEmitter();
  private closed = false;

  emit(event: OrchestratorEvent): void {
    if (this.closed) return;
    this.ee.emit('event', event);
  }

  on(listener: Listener): () => void {
    this.ee.on('event', listener);
    return () => this.ee.off('event', listener);
  }

  close(): void {
    this.closed = true;
    this.ee.removeAllListeners('event');
  }

  async *events(): AsyncIterable<OrchestratorEvent> {
    const queue: OrchestratorEvent[] = [];
    let wake: (() => void) | null = null;
    let ended = false;

    const unsub = this.on((ev) => {
      queue.push(ev);
      if (ev.type === 'done' || ev.type === 'error') ended = true;
      wake?.();
      wake = null;
    });

    try {
      while (!ended || queue.length > 0) {
        if (queue.length === 0) {
          await new Promise<void>((resolve) => {
            wake = resolve;
          });
        }
        const next = queue.shift();
        if (next) yield next;
        if (next?.type === 'done' || next?.type === 'error') break;
      }
    } finally {
      unsub();
    }
  }
}

/** Format one SSE data line (caller adds event: / id: as needed). */
export function toSseData(event: OrchestratorEvent): string {
  return `data: ${JSON.stringify(event)}\n\n`;
}

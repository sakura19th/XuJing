/**
 * Per-project write queue (mutex) — replaces cli.lock for TS server writes.
 */
export class WriteQueue {
  private chain: Promise<void> = Promise.resolve();

  run<T>(fn: () => Promise<T> | T): Promise<T> {
    const run = this.chain.then(() => fn());
    this.chain = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }
}

const queues = new Map<string, WriteQueue>();

export function projectWriteQueue(projectKey: string): WriteQueue {
  let q = queues.get(projectKey);
  if (!q) {
    q = new WriteQueue();
    queues.set(projectKey, q);
  }
  return q;
}

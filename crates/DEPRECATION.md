# Rust crates are **legacy / frozen** during the TypeScript rewrite.

- Primary implementation: `packages/*` (Node 22 + pnpm).
- Do **not** delete this tree yet — remaining CLI/Web/parity work may still
  reference Rust sources for behavior notes and format compatibility
  (e.g. `credentials.enc`, migrations, compare snapshots).
- New features and bugfixes should land in TypeScript packages unless a
  task explicitly says otherwise.
- When the TS path reaches feature parity, crates may be archived or removed
  in a dedicated follow-up (not this rewrite branch's job).

#!/usr/bin/env bash
# Package the TypeScript monorepo for local use.
# Builds all packages; optionally bundles CLI entry to dist/xujing.mjs.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "[xujing] pnpm install (if needed)…"
pnpm install --frozen-lockfile 2>/dev/null || pnpm install

echo "[xujing] building workspace…"
pnpm -r run build

mkdir -p dist
CLI_ENTRY="$ROOT/packages/cli/dist/bin.js"
if [[ ! -f "$CLI_ENTRY" ]]; then
  echo "[xujing] missing $CLI_ENTRY after build" >&2
  exit 1
fi

# Simple runnable shim (no bundler required). Prefer: node packages/cli/dist/bin.js
cat > dist/xujing.mjs <<'EOF'
#!/usr/bin/env node
/**
 * Thin launcher → @xujing/cli.
 * For a single-file bundle, install esbuild and re-run with BUNDLE=1:
 *   BUNDLE=1 ./scripts/package-node.sh
 */
import { pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const bin = path.resolve(__dirname, '../packages/cli/dist/bin.js');
await import(pathToFileURL(bin).href);
EOF
chmod +x dist/xujing.mjs

if [[ "${BUNDLE:-}" == "1" ]]; then
  if ! command -v pnpm >/dev/null; then
    echo "pnpm required for BUNDLE=1" >&2
    exit 1
  fi
  echo "[xujing] esbuild bundle → dist/xujing.mjs …"
  pnpm dlx esbuild packages/cli/src/bin.ts \
    --bundle \
    --platform=node \
    --format=esm \
    --target=node22 \
    --packages=external \
    --outfile=dist/xujing.mjs
fi

echo "[xujing] packaged."
echo "  Run:  node packages/cli/dist/bin.js --help"
echo "  Or:   node dist/xujing.mjs --help"
echo "  Serve: pnpm serve  (or xujing serve --project <dir>)"

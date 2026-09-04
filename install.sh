#!/usr/bin/env bash
# Unix install: build TypeScript monorepo and link `xujing` onto PATH.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

if ! command -v pnpm >/dev/null 2>&1; then
  echo "[xujing] pnpm not found. Install: https://pnpm.io/installation" >&2
  exit 1
fi

if ! command -v node >/dev/null 2>&1; then
  echo "[xujing] Node.js ≥ 22 required." >&2
  exit 1
fi

echo "[xujing] installing deps…"
pnpm install

echo "[xujing] building…"
pnpm -r run build

DEST="${XUJING_BIN_DIR:-$HOME/.local/bin}"
mkdir -p "$DEST"
WRAPPER="$DEST/xujing"

cat > "$WRAPPER" <<EOF
#!/usr/bin/env bash
exec node "$ROOT/packages/cli/dist/bin.js" "\$@"
EOF
chmod +x "$WRAPPER"

echo "[xujing] linked → $WRAPPER"
if ! command -v xujing >/dev/null 2>&1; then
  echo "[xujing] tip: add $DEST to PATH, e.g. export PATH=\"$DEST:\$PATH\""
fi
xujing --version || node "$ROOT/packages/cli/dist/bin.js" --version
echo "[xujing] done. Try: xujing serve --project <小说目录>"

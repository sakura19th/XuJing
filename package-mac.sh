#!/usr/bin/env bash
# 虚静 macOS 免依赖打包（须在 macOS 本机或 macOS CI 上运行）
# 可选环境变量 TARGET=x86_64-apple-darwin|aarch64-apple-darwin（CI 交叉本机架构时用）
set -euo pipefail
cd "$(dirname "$0")"

echo "===== 虚静 macOS 打包 ====="
echo "用法：在仓库根目录运行 ./package-mac.sh"
echo "      TARGET=x86_64-apple-darwin ./package-mac.sh   # Intel 包（可在 Apple Silicon CI 上编）"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "[xujing] 当前不是 macOS（$(uname -s)）。请在 Mac 或 macos CI 上运行本脚本。"
  echo "         Windows 请用 package.bat。"
  exit 1
fi

# 1) workspace 版本号
VERSION="$(
  awk '/^\[workspace\.package\]/{p=1;next} p&&/^version[[:space:]]*=/{gsub(/"/,"");print $3;exit}' Cargo.toml
)"
if [[ -z "${VERSION}" ]]; then
  VERSION="$(grep -E '^version[[:space:]]*=' Cargo.toml | head -1 | awk '{print $3}' | tr -d '"')"
fi
if [[ -z "${VERSION}" ]]; then
  echo "[xujing] 读取版本失败，请确认 Cargo.toml 有 workspace 的 version 字段。"
  exit 1
fi
echo "[xujing] version = ${VERSION}"

# 2) 目标三元组 → 产物后缀
TARGET="${TARGET:-}"
if [[ -n "${TARGET}" ]]; then
  case "${TARGET}" in
    aarch64-apple-darwin) SUFFIX="macos-arm64" ;;
    x86_64-apple-darwin)  SUFFIX="macos-x64" ;;
    *)
      echo "[xujing] 不支持的 TARGET=${TARGET}（仅 aarch64-apple-darwin / x86_64-apple-darwin）"
      exit 1
      ;;
  esac
  echo "[xujing] TARGET=${TARGET} → ${SUFFIX}"
  rustup target add "${TARGET}"
  echo "[xujing] building release (--target ${TARGET})..."
  cargo build --release -p xujing-cli --target "${TARGET}"
  BIN="target/${TARGET}/release/xujing"
else
  ARCH="$(uname -m)"
  case "${ARCH}" in
    arm64)  SUFFIX="macos-arm64" ;;
    x86_64) SUFFIX="macos-x64" ;;
    *)
      echo "[xujing] 未知架构：${ARCH}"
      exit 1
      ;;
  esac
  echo "[xujing] arch = ${ARCH} → ${SUFFIX}"
  echo "[xujing] building release..."
  cargo build --release -p xujing-cli
  BIN="target/release/xujing"
fi

if [[ ! -f "${BIN}" ]]; then
  echo "[xujing] 未找到 ${BIN}"
  exit 1
fi

# 3) 组装 dist
STAGE="dist/xujing-v${VERSION}-${SUFFIX}"
ZIP="dist/xujing-v${VERSION}-${SUFFIX}.zip"
rm -rf "${STAGE}"
mkdir -p "${STAGE}"
cp "${BIN}" "${STAGE}/xujing"
chmod +x "${STAGE}/xujing"
if [[ -f "packaging/安装说明-macOS.txt" ]]; then
  cp "packaging/安装说明-macOS.txt" "${STAGE}/安装说明.txt"
else
  cp "packaging/安装说明.txt" "${STAGE}/安装说明.txt"
fi

# 4) zip
mkdir -p dist
rm -f "${ZIP}"
(
  cd dist
  zip -r -q "$(basename "${ZIP}")" "$(basename "${STAGE}")"
)

echo "[xujing] done: ${ZIP}"
echo "产物在 dist/：含 xujing 与 安装说明.txt。"
echo "若 Gatekeeper 拦截：右键打开一次，或 xattr -dr com.apple.quarantine ./xujing"
exit 0

#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TARGET="${1:-}"
VERSION="$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$VERSION" ]]; then
  echo "Failed to read version from Cargo.toml" >&2
  exit 1
fi

if [[ -n "$TARGET" ]]; then
  cargo build --release -p trivia-app --target "$TARGET"
  BIN_PATH="target/${TARGET}/release/quizbreaker"
  case "$TARGET" in
    aarch64-apple-darwin) ARCH_LABEL="arm64" ;;
    x86_64-apple-darwin) ARCH_LABEL="x86_64" ;;
    *) ARCH_LABEL="$TARGET" ;;
  esac
else
  cargo build --release -p trivia-app
  BIN_PATH="target/release/quizbreaker"
  ARCH_LABEL="$(uname -m)"
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Binary not found: $BIN_PATH" >&2
  exit 1
fi

APP_NAME="QuizBreaker"
APP_DIR="dist/${APP_NAME}.app"
ZIP_PATH="dist/${APP_NAME}-${VERSION}-macos-${ARCH_LABEL}.zip"

rm -rf "$APP_DIR" "$ZIP_PATH"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

cp "$BIN_PATH" "${APP_DIR}/Contents/MacOS/quizbreaker"
chmod +x "${APP_DIR}/Contents/MacOS/quizbreaker"

if [[ -f "assets/QuizBreaker.icns" ]]; then
  cp "assets/QuizBreaker.icns" "${APP_DIR}/Contents/Resources/QuizBreaker.icns"
fi

cat > "${APP_DIR}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>QuizBreaker</string>
  <key>CFBundleDisplayName</key>
  <string>QuizBreaker</string>
  <key>CFBundleIdentifier</key>
  <string>com.shiyanalex.quizbreaker</string>
  <key>CFBundleExecutable</key>
  <string>quizbreaker</string>
  <key>CFBundleIconFile</key>
  <string>QuizBreaker</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSCameraUsageDescription</key>
  <string>QuizBreaker uses your camera to capture trivia questions for local OCR and AI answers.</string>
  <key>NSScreenCaptureUsageDescription</key>
  <string>QuizBreaker captures a selected screen region to read trivia questions locally with Apple Vision OCR.</string>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$APP_DIR"
ditto -c -k --sequesterRsrc --keepParent "$APP_DIR" "$ZIP_PATH"

echo "Built app: $APP_DIR ($(du -sh "$APP_DIR" | cut -f1))"
echo "Built zip: $ZIP_PATH ($(du -sh "$ZIP_PATH" | cut -f1))"

#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
cd "$TMP"
npm init -y >/dev/null
npm install @wterm/dom@0.6.1 @wterm/markdown@0.6.1 >/dev/null
cat > entry.js <<'JS'
import { WTerm } from "@wterm/dom";
import { MarkdownRenderer } from "@wterm/markdown";
window.WTerm = WTerm;
window.MarkdownRenderer = MarkdownRenderer;
JS
npx --yes esbuild entry.js --bundle --format=iife --outfile="$ROOT/web/vendor/wterm.js"
cp node_modules/@wterm/dom/src/terminal.css "$ROOT/web/vendor/wterm.css"
cp node_modules/@wterm/dom/LICENSE "$ROOT/web/vendor/wterm.LICENSE"
rm -rf "$TMP"

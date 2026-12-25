#!/bin/sh
set -eu
npm ci --offline --ignore-scripts --no-fund --no-audit
node imports.mjs
node node_modules/typescript/bin/tsc --noEmit
node node_modules/vite/bin/vite.js build

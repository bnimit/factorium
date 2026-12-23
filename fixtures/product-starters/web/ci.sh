#!/bin/sh
set -eu
npm ci --offline --ignore-scripts --no-fund --no-audit
node --test tests/store.test.mjs
node node_modules/vite/bin/vite.js build

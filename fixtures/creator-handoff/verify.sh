#!/bin/sh
set -eu
# Use an empty, disposable filesystem with a preloaded offline npm cache.
test ! -e app/dist
(cd app && sh ci.sh)
node serve.mjs --check

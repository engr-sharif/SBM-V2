#!/usr/bin/env bash
# The hosted build, put where GitHub Pages serves it from: the folder app/ at
# the root of the default branch (https://<owner>.github.io/<repository>/app/).
#
#   v2/publish.sh        copies v2/app/dist/hosted, as it was last built and tested, to app/
#
# The pack's files are named by what is in them, so a build that changes no
# data changes only the page, the engine and the pack's index.
set -euo pipefail
cd "$(dirname "$0")/.."
from=v2/app/dist/hosted
[ -s "$from/index.html" ] && [ -s "$from/shell.json" ] || { echo "no hosted build: cd v2/app && npm run build"; exit 1; }
# protected records are never published: nothing in the build may be of them
if grep -rliE "cultural|T22_0762|Elem Indian" "$from" --include='*.js' --include='*.json' --include='*.html' | grep -q .; then
  grep -rliE "cultural|T22_0762|Elem Indian" "$from" --include='*.js' --include='*.json' --include='*.html'
  echo "the build names protected records: not published"; exit 1
fi
mkdir -p app
if command -v rsync >/dev/null; then rsync -a --delete "$from/" app/; else rm -rf app && cp -r "$from" app; fi
echo "app/  $(du -sm app | cut -f1) MB, $(find app -type f | wc -l) files"

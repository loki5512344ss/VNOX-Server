#!/usr/bin/env bash
# Max lines per Rust source file (project rule: 350).
# Mode: warn (default) prints GitHub annotations and exits 0.
#       error (VNOX_FILE_SIZE_MODE=error) fails the build.
set -euo pipefail

MAX="${VNOX_MAX_FILE_LINES:-350}"
MODE="${VNOX_FILE_SIZE_MODE:-warn}"
cd "$(dirname "$0")/.."

status=0
while IFS= read -r file; do
    lines=$(wc -l < "$file")
    if [ "$lines" -gt "$MAX" ]; then
        msg="$file has $lines lines (max $MAX)"
        if [ "$MODE" = error ]; then
            echo "::error file=$file::$msg"
            status=1
        else
            echo "::warning file=$file::$msg"
        fi
    fi
done < <(find . -name '*.rs' -not -path '*/target/*' | sort)

if [ "$status" -ne 0 ]; then
    echo "file size check failed (mode=$MODE, max=$MAX)" >&2
fi
exit "$status"

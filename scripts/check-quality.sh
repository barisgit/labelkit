#!/bin/sh
# Holds what Clippy cannot: tracked Rust files stay at or under 600 lines, and the
# function-length and complexity limits are never suppressed.
set -eu

status=0
for path in $(git ls-files --cached --others --exclude-standard -- '*.rs'); do
    [ -f "$path" ] || continue
    lines=$(wc -l <"$path")
    if [ "$lines" -gt 600 ]; then
        printf '%s: %s lines, allowed 600\n' "$path" "$lines"
        status=1
    fi
done
suppressed=$(git grep -nE '(allow|expect)\(.*clippy::(too_many_lines|cognitive_complexity)' -- '*.rs' || :)
if [ -n "$suppressed" ]; then
    printf '%s\nSplit the function instead of suppressing the length or complexity limit.\n' "$suppressed"
    status=1
fi
exit "$status"

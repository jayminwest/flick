#!/usr/bin/env bash
# Gate check:size: file-size ratchet for src/**/*.rs and tests/**/*.rs. Production files
# count SLOC (non-blank, non-comment lines outside inline #[cfg(test)] items); test files
# count raw lines. Limits and per-file budgets live in scripts/file-size-budgets.json.
# The counting and the verdict are scripts/checks/sloc.rs, built here with plain rustc;
# its unit tests run whenever it is rebuilt.
set -euo pipefail
cd "$(dirname "$0")/../.."

BUDGETS=scripts/file-size-budgets.json
SRC=scripts/checks/sloc.rs
out="${CARGO_TARGET_DIR:-target}/checks"
bin="$out/sloc"

invalid=$(jq -r '
  def posint: type == "number" and . > 0 and . == floor;
  (["limit", "hard_cap", "test_limit"][] as $k
    | select(.[$k] | posint | not) | "`\($k)` must be a positive integer"),
  (select((.limit | posint) and (.hard_cap | posint) and .hard_cap < .limit)
    | "`hard_cap` (\(.hard_cap)) must be >= `limit` (\(.limit))"),
  (if (.budgets | type) != "object" then "`budgets` must be an object"
   else .budgets | to_entries[]
     | if (.value | type) != "object" or (.value.limit | posint | not)
       then "`\(.key)` needs a positive integer `limit`"
       elif (.value.reason | type) != "string" or (.value.reason | test("^\\s*$"))
       then "`\(.key)` needs a non-empty `reason`"
       else empty end
   end)' "$BUDGETS")
if [ -n "$invalid" ]; then
  echo "$invalid" | sed "s|^|error: $BUDGETS: |"
  exit 1
fi

mkdir -p "$out"
if [ ! -x "$bin" ] || [ "$SRC" -nt "$bin" ]; then
  rustc --edition 2024 -D warnings --test "$SRC" -o "$bin-test"
  "$bin-test" --quiet >"$out/sloc-test.log" 2>&1 || { cat "$out/sloc-test.log"; exit 1; }
  rustc --edition 2024 -D warnings -O "$SRC" -o "$bin"
fi

jq -r '"limit\t\(.limit)", "hard_cap\t\(.hard_cap)", "test_limit\t\(.test_limit)",
  (.budgets | to_entries[] | "budget\t\(.key)\t\(.value.limit)")' "$BUDGETS" >"$out/sloc-config"
find src tests -name '*.rs' -type f 2>/dev/null | sort | "$bin" "$out/sloc-config"

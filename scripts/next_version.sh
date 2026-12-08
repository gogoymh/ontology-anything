#!/usr/bin/env bash
# Ships the next extraction-strategy version, and only a better one.
#
# A candidate (say grounded_v7) becomes the default only when it beats the current default
# on BOTH benchmarks: the synthetic gold set (datasets/gold) and the public set
# (datasets/open: Re-DocRED + KLUE-NER + CrossRE + RED-FM). Winning a benchmark means a strictly higher mean
# per-category F1, no category F1 lower, and no more unsupported facts. See `gate` in
# src/bin/ontology_bench/gold_suite.rs.
#
#   scripts/next_version.sh gate <candidate> [incumbent]   exit 0 only when the candidate wins both
#   scripts/next_version.sh promote <candidate>            gate, make it the default, rewrite bench records
#   scripts/next_version.sh verify [previous]              the default beats the previous version; docs,
#                                                          tables and figure match it
#   scripts/next_version.sh start                          new git worktree for a next-version attempt
#   scripts/next_version.sh finish                         verify that worktree; merge it on success,
#                                                          throw it away otherwise
#
# Everything replays recorded model responses offline. Only recording cassettes for a new
# candidate needs OPENROUTER_API_KEY:
#   target/release/ontology_bench --live --candidate grounded_v7 --budget-usd 2 \
#     --gold datasets/open/manifest.json --cassettes datasets/open/cassettes
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
bench="target/release/ontology_bench"
registry="src/pipeline/mod.rs"
wt_dir=".worktrees/next-version"

log() { echo "next_version: $*" >&2; }
die() { log "$*"; exit 1; }

build() { cargo build --release --quiet --bin ontology_bench >&2; }

default_strategy() {
  sed -n 's/^pub const DEFAULT_STRATEGY: &str = "\(.*\)";/\1/p' "$registry"
}

# grounded_v6 -> grounded_v5
previous_of() {
  local name="$1" n
  n="${name##*_v}"
  [[ "$n" =~ ^[0-9]+$ && "$n" -gt 1 ]] || die "cannot tell the version before $name; pass it explicitly"
  echo "${name%_v*}_v$((n - 1))"
}

open_bench=(--gold datasets/open/manifest.json --cassettes datasets/open/cassettes)

cmd_gate() {
  local candidate="${1:?usage: gate <candidate> [incumbent]}" incumbent="${2:-}"
  build
  local args=(--gate --candidate "$candidate")
  [[ -n "$incumbent" ]] && args+=(--incumbent "$incumbent")
  log "gate: $candidate vs ${incumbent:-$(default_strategy)} on the synthetic and public benchmarks"
  "$bench" "${args[@]}"
}

cmd_promote() {
  local candidate="${1:?usage: promote <candidate>}" current
  current="$(default_strategy)"
  [[ "$candidate" != "$current" ]] || die "$candidate is already the default"
  grep -q "\"$candidate\"" src/bin/ontology_bench/gold_suite.rs ||
    die "$candidate is not in COMPARE_STRATEGIES (src/bin/ontology_bench/gold_suite.rs)"
  cmd_gate "$candidate" "$current" || die "rejected: $candidate does not beat $current on both benchmarks; the default stays $current"
  log "promote: default $current -> $candidate"
  sed -i.bak "s/^pub const DEFAULT_STRATEGY: &str = \"$current\";/pub const DEFAULT_STRATEGY: \&str = \"$candidate\";/" "$registry"
  rm -f "$registry.bak"
  [[ "$(default_strategy)" == "$candidate" ]] || die "could not rewrite DEFAULT_STRATEGY in $registry"
  build
  "$bench" --accuracy --efficiency --strategy "$candidate" --check >&2
  "$bench" --compare --write "${open_bench[@]}" >&2
  cat >&2 <<EOF
next_version: $candidate is the default. Bench records rewritten:
  bench/results/$candidate.json, docs/open-benchmark.json
Now update by hand, then run 'scripts/next_version.sh verify':
  - README.md: Highlights, How It Works text, benchmark tables, examples
  - docs/benchmark-results.md sections 0 and 0-open
  - skills/ontology-anything/SKILL.md
  - docs/how-it-works.html, then scripts/render_how_it_works.sh
  - tests/docs_sync.rs: the stages the new default must show
EOF
}

cmd_verify() {
  local current previous
  current="$(default_strategy)"
  previous="${1:-$(previous_of "$current")}"
  log "verify: default $current against $previous"
  cmd_gate "$current" "$previous"
  "$bench" --accuracy --efficiency --strategy "$current" --check >/dev/null 2>&1 ||
    die "gold verdict for $current fails: run $bench --accuracy --efficiency --strategy $current --check"
  "$bench" --compare --check "${open_bench[@]}" >/dev/null 2>&1 ||
    die "docs/open-benchmark.json is stale: run 'scripts/next_version.sh promote' or --compare --write"
  python3 scripts/check_open_bench_readme.py >&2
  [[ "$(shasum -a 256 docs/how-it-works.html | cut -d' ' -f1)" == "$(cat docs/assets/how-it-works.sha256 2>/dev/null)" ]] ||
    die "docs/assets/how-it-works-*.png were not rendered from the current docs/how-it-works.html: run scripts/render_how_it_works.sh"
  cargo test --quiet --test docs_sync >&2 || die "README, skill, figure or results page does not match $current"
  log "verify: PASS ($current beats $previous; docs, tables and figure match)"
}

cmd_start() {
  local branch="next-version-$(date +%Y%m%d-%H%M%S)"
  if [[ -d "$wt_dir" ]]; then
    git worktree remove --force "$wt_dir"
  fi
  mkdir -p "$(dirname "$wt_dir")"
  git worktree add -q -b "$branch" "$wt_dir" HEAD
  git rev-parse HEAD >"$wt_dir.base"
  log "start: $wt_dir on branch $branch (default is $(default_strategy))"
  echo "$root/$wt_dir"
}

cmd_finish() {
  [[ -d "$wt_dir" ]] || die "finish: no attempt at $wt_dir; run 'start' first"
  local branch base before after ok=0
  branch="$(git -C "$wt_dir" rev-parse --abbrev-ref HEAD)"
  base="$(cat "$wt_dir.base")"
  before="$(default_strategy)"
  after="$(sed -n 's/^pub const DEFAULT_STRATEGY: &str = "\(.*\)";/\1/p' "$wt_dir/$registry")"
  if [[ "$after" == "$before" ]]; then
    log "finish: the attempt left the default at $before: nothing to accept"
  elif [[ -n "$(git -C "$wt_dir" status --porcelain)" ]]; then
    log "finish: the attempt has uncommitted changes: rejected"
  elif [[ "$(git -C "$wt_dir" rev-parse HEAD)" == "$base" ]]; then
    log "finish: the attempt made no commit: rejected"
  elif (cd "$wt_dir" && scripts/next_version.sh verify "$before"); then
    ok=1
  fi
  if [[ $ok -eq 1 ]]; then
    git merge --no-ff --no-edit -m "Merge $branch: $after becomes the default" "$branch"
    log "finish: accepted $after and merged $branch"
  fi
  git worktree remove --force "$wt_dir"
  rm -f "$wt_dir.base"
  git branch -D "$branch" >/dev/null 2>&1 || true
  [[ $ok -eq 1 ]] || die "finish: rejected; the default stays $before"
}

case "${1:-}" in
  gate) shift; cmd_gate "$@" ;;
  promote) shift; cmd_promote "$@" ;;
  verify) shift; cmd_verify "$@" ;;
  start) shift; cmd_start "$@" ;;
  finish) shift; cmd_finish "$@" ;;
  *) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac

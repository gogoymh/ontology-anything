#!/usr/bin/env bash
# Reproduce the OntologyBench T1 (11-metric objective) evaluation of ontology-anything.
#
#   scripts/ontologybench/run_t1.sh            # units from scripts/ontologybench/units.txt
#   UNITS_FILE=my_units.txt scripts/ontologybench/run_t1.sh
#
# Everything external (harness, gold data, masked lake, Python env, scores) goes to
# $OB_WORK (default: .ontologybench/, git-ignored). Nothing large is committed.
# Requires: git, cargo, uv (or python3.11+ as $PYTHON), network for the first run.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OB_WORK="${OB_WORK:-$ROOT/.ontologybench}"
UNITS_FILE="${UNITS_FILE:-$ROOT/scripts/ontologybench/units.txt}"
JOBS="${JOBS:-8}"
# Pinned upstream revisions, so a rerun scores against the same harness and gold.
HARNESS_REPO="https://github.com/HKUST-KnowComp/OntologyBench"
HARNESS_COMMIT="6988e1e03417bf6290d4aa7c195387dc3e5504b5"
HF_DATASET="Eason-nuo/OntologyBench"
HF_REVISION="2b50d1abd235491502f916e8b410dfbfe0c04961"
CONFIG="ontology_anything-offline"   # method-model: deterministic profiler, zero model calls

log() { printf '[ontologybench] %s\n' "$*" >&2; }
mkdir -p "$OB_WORK"
cd "$OB_WORK"

UNITS=()
while read -r ds unit _; do
  [[ -z "${ds:-}" || "$ds" == \#* ]] && continue
  UNITS+=("$ds/$unit")
done < "$UNITS_FILE"
log "units: ${#UNITS[@]}"

# 1. Harness at the pinned commit
if [[ ! -d OntologyBench/.git ]]; then
  log "cloning harness"
  git clone -q "$HARNESS_REPO" OntologyBench
fi
git -C OntologyBench fetch -q origin "$HARNESS_COMMIT" 2>/dev/null || true
git -C OntologyBench checkout -q "$HARNESS_COMMIT"

# 2. Python env (pyarrow/duckdb/scipy for the scorer, jsonschema/sqlglot for the Ossie validator)
if [[ ! -x venv/bin/python ]]; then
  log "creating Python env"
  if command -v uv >/dev/null; then
    uv venv -q -p 3.12 venv
    VIRTUAL_ENV="$OB_WORK/venv" uv pip install -q pyarrow numpy pandas openpyxl pyyaml scipy duckdb jsonschema sqlglot huggingface_hub
  else
    "${PYTHON:-python3}" -m venv venv
    venv/bin/pip install -q pyarrow numpy pandas openpyxl pyyaml scipy duckdb jsonschema sqlglot huggingface_hub
  fi
fi
PY="$OB_WORK/venv/bin/python"

# 3. Gold ontologies, evaluation metadata and the paper's predicted ontologies for these units
log "fetching gold data (HF $HF_REVISION)"
"$PY" - "$HF_DATASET" "$HF_REVISION" "${UNITS[@]}" <<'PYEOF'
import sys
from huggingface_hub import snapshot_download
repo, rev, units = sys.argv[1], sys.argv[2], sys.argv[3:]
pats = ["evaluation/*", "predicted-ontologies/t1/summary.csv"]
for u in units:
    d, n = u.split("/", 1)
    pats += [f"gold-ontology/{d}/{n}/*", f"predicted-ontologies/t1/runs/*/{d}-{n}/eob/*"]
snapshot_download(repo, repo_type="dataset", revision=rev, allow_patterns=pats, local_dir="data")
PYEOF

# 4. Masked lake, rebuilt from upstream and verified by sha256
LAKE_UNITS=()
for u in "${UNITS[@]}"; do LAKE_UNITS+=("${u#*/}"); done
log "building masked lake for ${#LAKE_UNITS[@]} units"
(cd OntologyBench/lake_build && "$PY" build_lake.py --out "$OB_WORK/eob-lake" --units "${LAKE_UNITS[@]}" | tail -n 2)

# 5. Build every unit with ontology-anything and run the four official checks
log "building ontologies"
cargo build -q --release --manifest-path "$ROOT/Cargo.toml"
BIN="$ROOT/target/release/ontology-anything"
G="$OB_WORK/OntologyBench/harness/guide"
T1="$OB_WORK/t1"
rm -rf "$T1" && mkdir -p "$T1/runs"
echo "method,model,dataset,unit,status,audit_clean,eob_dir,check_eob" > "$T1/summary.csv"
fail=0
for u in "${UNITS[@]}"; do
  ds="${u%%/*}"; unit="${u#*/}"
  out="$T1/runs/$CONFIG/$ds-$unit/eob"
  "$BIN" ossie "$OB_WORK/eob-lake/$ds/$unit" --unit "$unit" --dataset "$ds" -o "$out" >/dev/null
  "$PY" "$G/ossie/validation/validate.py" "$out/$unit.semantic_model.yaml" >/dev/null || { log "FAIL ossie semantic model: $u"; fail=1; }
  "$PY" "$G/ossie/validation/validate.py" --schema "$G/ossie/ontology/ontology.json" "$out/$unit.ontology.yaml" >/dev/null || { log "FAIL ossie ontology: $u"; fail=1; }
  "$PY" "$G/ossie/validation/validate.py" --schema "$G/ossie/ontology/mapping.json" "$out/$unit.mapping.yaml" >/dev/null || { log "FAIL ossie mapping: $u"; fail=1; }
  check="$("$PY" "$G/check_eob.py" "$out" "$unit" | tail -n 1)" || { log "FAIL check_eob: $u"; fail=1; }
  log "ok $u  ($check)"
  echo "ontology_anything,offline,$ds,$unit,ok,,eob,\"$check\"" >> "$T1/summary.csv"
  grep ",$ds,$unit," data/predicted-ontologies/t1/summary.csv >> "$T1/summary.csv" || true
done
[[ $fail == 0 ]] || { log "official validation failed"; exit 1; }
for c in data/predicted-ontologies/t1/runs/*; do ln -sfn "$OB_WORK/$c" "$T1/runs/$(basename "$c")"; done

# 6. Official 11-metric objective scorer + report (our config next to the paper's 12 baselines)
export EOB_DATA_DIR="$OB_WORK/data" EOB_GOLD_DIR="$OB_WORK/data/gold-ontology" \
       EOB_EVAL_META_DIR="$OB_WORK/data/evaluation" EOB_LAKE_DIR="$OB_WORK/eob-lake"
(cd OntologyBench/harness && "$PY" scripts/score_t1.py --t1-dir "$T1" --gold-dir "$EOB_GOLD_DIR" \
   --lake-dir "$EOB_LAKE_DIR" --meta-dir "$EOB_EVAL_META_DIR" --jobs "$JOBS" --units "${UNITS[@]}" | tail -n 1 \
 && "$PY" scripts/score_report_11metrics.py --in-dir "$T1/scores-11metrics" >/dev/null)
log "report: $T1/scores-11metrics/scores_11metrics.md"
grep -E "^\| (Config|$CONFIG|claude-claude|codex-gpt|ogda-gpt|auto_ontology-gpt) " "$T1/scores-11metrics/scores_11metrics.md" | head -n 6

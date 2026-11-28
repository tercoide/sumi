#!/usr/bin/env bash
# Compare a Gambas estru3D build with the Rust port on .ce5 files.
#
#   tools/compare-gambas.sh <gambas-project-dir> [--rust-flags "..."] [file.ce5 ...]
#
# The Gambas project must contain Comparar.module and the --dump hook in
# main() (see docs/COMPARISON.md). It is run on a virtual X screen (xvfb-run),
# no window appears. Default files: ../Examples/*.ce5. Outputs go to
# target/compare/<name>-{g,r}-{model,results}.txt
#
# Rust flags, e.g.:
#   ""                  fixed reader + fixed solver (default; shows Gambas bugs)
#   "--gambas-compat"   reproduce the 2025 Gambas (reader and solver)
#   "--compat-solver"   fixed reader + Gambas solver (2024 program on v5 files)
#
# Note: Gambas projects stored under /tmp fail to start here ("Circular
# reference" loading FMain); keep the project under $HOME.
set -u
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
here=$(cd "$(dirname "$0")/.." && pwd)
gambas=$(realpath "$1"); shift
rflags=""
if [ "${1:-}" = "--rust-flags" ]; then rflags=$2; shift 2; fi
files=("$@")
[ ${#files[@]} -eq 0 ] && files=("$here"/../Examples/*.ce5)

out="$here/target/compare"; mkdir -p "$out"
(cd "$here" && cargo build -q --release -p e3d-cli) || exit 1
e3d="$here/target/release/e3d"
cmp="$here/tools/compare.py"

for f in "${files[@]}"; do
    f=$(realpath "$f")
    n=$(basename "$f" .ce5 | tr ' ' _)
    printf '%-30s ' "$n"
    if ! (cd "$out" && timeout 900 xvfb-run -a gbx3 "$gambas" -- --dump "$f" "$out/$n-g-model.txt" "$out/$n-g-results.txt" >"$out/$n-gambas.log" 2>&1); then
        echo "gambas failed: $(grep -v '^\[' "$out/$n-gambas.log" | grep -i -m1 error)"
        continue
    fi
    # shellcheck disable=SC2086
    "$e3d" dump "$f" $rflags >"$out/$n-r-model.txt" 2>/dev/null
    # shellcheck disable=SC2086
    "$e3d" calc "$f" $rflags >"$out/$n-r-results.txt" 2>"$out/$n-rust.log"
    m=$(python3 "$cmp" "$out/$n-g-model.txt" "$out/$n-r-model.txt" --max 0 | tail -1)
    r=$(python3 "$cmp" "$out/$n-g-results.txt" "$out/$n-r-results.txt" --max 0 | tail -1)
    echo "model: ${m/ lines compared,/} | results: ${r/ lines compared,/}"
done
echo "details: python3 tools/compare.py $out/<name>-g-results.txt $out/<name>-r-results.txt"

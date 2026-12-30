#!/bin/sh
# Everything CI checks, with the independent parts at the same time. About a minute on a laptop.
set -u
cd "$(dirname "$0")/.." || exit 1
export WEIR_NO_LOGIN_PATH=1
out=$(mktemp -d)
part() { name=$1; shift; if "$@" >"$out/$name" 2>&1; then echo "ok    $name"; else echo "FAIL  $name"; touch "$out/failed"; tail -60 "$out/$name"; fi; }

part format cargo fmt --all -- --check
part clippy cargo clippy -q --workspace --all-targets -- -D warnings
part build cargo test -q -p weir-core -p weir-cli --no-run
part binary cargo build -q -p weir-cli
part unit cargo test -q -p weir-core --lib &
for t in app flow harness outside talk claude access back again reach host parallel walls quiet several; do part "$t" cargo test -q -p weir-core --test "$t" & done
part crash cargo test -q -p weir-cli &
part extensions node --test extensions/tests/*.test.mjs &
(
  cd apps/desktop || exit 1
  part types npx tsc --noEmit
  part words npm test
  part style npx prettier --check src e2e "../../extensions/**/*.mjs" "../../templates/scaffold/**/*.mjs"
  part window npx vite build
)
wait
(cd apps/desktop && part browser npm run -s e2e)
[ ! -e "$out/failed" ]

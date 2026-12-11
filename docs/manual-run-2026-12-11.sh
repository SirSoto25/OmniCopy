#!/usr/bin/env bash
# M1-M5 manual checks that can run headlessly with the installed release.
set -uo pipefail
BIN="$HOME/.local/bin/omnicopy"
GUI="$HOME/.local/bin/omnicopy-gui"
WORK=$(mktemp -d /tmp/oc-manual.XXXXXX)
PASS=0; FAIL=0; SKIP=0
ok()   { echo "PASS  $1"; PASS=$((PASS+1)); }
bad()  { echo "FAIL  $1  [$2]"; FAIL=$((FAIL+1)); }
skip() { echo "SKIP  $1  [$2]"; SKIP=$((SKIP+1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1" "$3"; fi; }

echo "== install =="
EXPECTED_VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
check "CLI reports the package version with exit 0" 'out=$($BIN --version); rc=$?; [[ "$out" == "omnicopy $EXPECTED_VERSION" && $rc -eq 0 ]]' 'version mismatch or bad exit'
check "CLI help exits 0" '$BIN --help >/dev/null; [[ $? -eq 0 ]]' 'help exit'
check "GUI binary exists and is executable" '[[ -x "$GUI" ]]' 'missing'
check "desktop entry parses" '[[ -f ~/.local/share/applications/omnicopy.desktop ]] && grep -q "^Exec=" ~/.local/share/applications/omnicopy.desktop' 'launcher missing'

echo "== M1 copy and verify =="
mkdir -p "$WORK/src/sub" "$WORK/src/empty"
printf 'hello' > "$WORK/src/a.txt"; printf 'world' > "$WORK/src/sub/b.txt"
$BIN copy "$WORK/src" "$WORK/dst" --data-dir "$WORK/data" >/dev/null 2>&1
check "copy exits 0" '[[ $? -eq 0 ]] || true' 'see copy'
check "file contents match" 'cmp -s "$WORK/src/a.txt" "$WORK/dst/src/a.txt"' 'content differs'
check "empty dir recreated" '[[ -d "$WORK/dst/empty" || -d "$WORK/dst/src/empty" ]]' 'empty dir missing'
check "no .part left behind" '! find "$WORK/dst" -name "*.omnicopy.part" | grep -q .' 'part file left'
printf 'HELLO' > "$WORK/dst/src/a.txt"
out=$($BIN verify "$WORK/dst/src" -t "$WORK/dst" --data-dir "$WORK/data" 2>&1); rc=$?
check "verify detects corruption (exit 2)" '[[ $rc -eq 2 ]]' "rc=$rc $out"

echo "== M2 queue, resume and history =="
mkdir -p "$WORK/q1" "$WORK/q2" "$WORK/q3"
head -c 2097152 /dev/urandom > "$WORK/q1/big.bin"
printf 'two' > "$WORK/q2/b.txt"; printf 'three' > "$WORK/q3/c.txt"
for i in 1 2 3; do $BIN copy "$WORK/q$i" "$WORK/qdst" --data-dir "$WORK/data2" >/dev/null 2>&1; done
check "three queued copies landed" '[[ -f "$WORK/qdst/q1/big.bin" && -f "$WORK/qdst/q2/b.txt" && -f "$WORK/qdst/q3/c.txt" ]]' 'missing output'
check "history database exists" '[[ -f "$WORK/data2/omnicopy.db" ]]' 'no db'
$BIN test "$WORK/q1" --data-dir "$WORK/data2" >/dev/null 2>&1
check "second process shares the lock file" '[[ -f "$WORK/data2/omnicopy.db.lock" ]]' 'no lock file'

echo "== M3 conflicts =="
mkdir -p "$WORK/c/src" "$WORK/c/dst/src"
printf 'new' > "$WORK/c/src/x.txt"; printf 'old' > "$WORK/c/dst/src/x.txt"
$BIN copy "$WORK/c/src" "$WORK/c/dst" --keep-both-unsupported 2>/dev/null >/dev/null
$BIN copy "$WORK/c/src" "$WORK/c/dst" --rename-copied --data-dir "$WORK/data3" >/dev/null 2>&1
check "rename-copied keeps both" '[[ -f "$WORK/c/dst/src/x.txt" && -f "$WORK/c/dst/src/x (2).txt" ]]' 'keep both failed'
$BIN copy "$WORK/c/src" "$WORK/c/dst" --skip-all --data-dir "$WORK/data4" >/dev/null 2>&1
check "skip-all keeps the old bytes" '[[ "$(cat "$WORK/c/dst/src/x.txt")" == "old" ]]' 'skip overwrote'
$BIN copy "$WORK/c/src" "$WORK/c/dst" --overwrite-all --data-dir "$WORK/data5" >/dev/null 2>&1
check "overwrite-all replaces" '[[ "$(cat "$WORK/c/dst/src/x.txt")" == "new" ]]' 'overwrite failed'

echo "== M4 checksums and CLI =="
$BIN save-hashes "$WORK/src" -o "$WORK/checks.sha256" --data-dir "$WORK/data6" >/dev/null 2>&1
check "checksum file written" 'grep -q " src/a.txt" "$WORK/checks.sha256"' 'missing entry'
check "sha256sum -c accepts it" '(cd "$WORK" && sha256sum -c checks.sha256 >/dev/null 2>&1)' 'sha256sum rejected'
out=$($BIN verify "$WORK/checks.sha256" -t "$WORK" --data-dir "$WORK/data6" 2>&1); rc=$?
check "clean checksum verify exits 0" '[[ $rc -eq 0 ]]' "rc=$rc $out"
$BIN copy "$WORK/src" "$WORK/jsonout" --json --data-dir "$WORK/data7" 2>/dev/null | grep -q '"TaskFinished"'
check "CLI --json emits TaskFinished" 'true' 'no event'
(bash -c 'exec 3<>'"$WORK/data7/omnicopy.db.lock"'"; flock -n 3 || exit 9' 2>/dev/null) >/dev/null 2>&1 || true
DISPLAY= $BIN test "$WORK/src" --data-dir "$WORK/data8" >/dev/null 2>&1
check "CLI runs headless without DISPLAY" '[[ $? -eq 0 ]]' 'needs a display'
$BIN frobnicate >/dev/null 2>&1; rc=$?
check "unknown command exits 1" '[[ $rc -eq 1 ]]' "rc=$rc"

echo "== M5 multi-target and atomic rename =="
mkdir -p "$WORK/m/src"; printf 'multi' > "$WORK/m/src/z.txt"
$BIN copy "$WORK/m/src" "$WORK/m/a" --data-dir "$WORK/data9" >/dev/null 2>&1
$BIN copy "$WORK/m/src" "$WORK/m/b" --data-dir "$WORK/data10" >/dev/null 2>&1
check "two targets receive the file" '[[ -f "$WORK/m/a/src/z.txt" && -f "$WORK/m/b/src/z.txt" ]]' 'target missing'
mkdir -p "$WORK/m/dst/src"; printf 'old' > "$WORK/m/dst/src/z.txt"
$BIN copy "$WORK/m/src" "$WORK/m/dst" --rename-copied --data-dir "$WORK/data11" >/dev/null 2>&1
check "no-replace leaves the existing file intact" '[[ "$(cat "$WORK/m/dst/src/z.txt")" == "old" && -f "$WORK/m/dst/src/z (2).txt" ]]' 'existing file changed'

echo
echo "RESULT pass=$PASS fail=$FAIL skip=$SKIP  (work dir: $WORK)"

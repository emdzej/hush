#!/bin/bash
# Drives the management window end to end against REAL hushd processes and checks what the daemons say.
#
#   Tests/verify-window.sh [create-manage | join | restore | all]     (default: all)
#
# Everything lives under /tmp/hushmac-verify with file key stores. It never touches ~/Library/Application Support/Hush,
# the login Keychain, or /Applications/Hush.app. Screenshots are rendered from the app's own window (no desktop
# capture) into $OUT (default /tmp/hushmac-shots). The window appears on screen while it runs and the driver types
# with real key events, so leave the keyboard alone until it finishes (it refuses to type if Hush is not frontmost).
set -u
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
BIN=${HUSH_BIN_DIR:-$ROOT/target/release}
APP=${HUSHMAC_BIN:-$ROOT/apps/macos/.build/debug/HushMac}
OUT=${OUT:-/tmp/hushmac-shots}
W=/tmp/hushmac-verify
PIDS=()

for f in "$BIN/hushd" "$BIN/hush" "$APP"; do [ -x "$f" ] || { echo "missing $f (cargo build --release; swift build)"; exit 2; }; done
rm -rf "$W"; mkdir -p "$W" "$OUT"

cleanup() { [ ${#PIDS[@]} -gt 0 ] && kill "${PIDS[@]}" 2>/dev/null; wait 2>/dev/null; }
trap cleanup EXIT

start() { # dir name listen [hushd flags]
  local d=$1 name=$2 listen=$3; shift 3
  "$BIN/hushd" --data-dir "$W/$d" --name "$name" --listen "$listen" --keystore file --no-clipboard --no-lock "$@" >"$W/$d.log" 2>&1 &
  PIDS+=($!)
}
stop_all() { [ ${#PIDS[@]} -gt 0 ] && kill "${PIDS[@]}" 2>/dev/null; wait 2>/dev/null; PIDS=(); sleep 1; }
hush() { local d=$1; shift; "$BIN/hush" --data-dir "$W/$d" "$@"; }

cat > "$W/demo.csv" <<'CSV'
Title,URL,Username,Password,Notes,OTPAuth
GitHub,https://github.com,alex@example.com,Gh-demo-1,,
GitHub (work),https://github.com,alex.work,Gh-demo-2,,
Gitea,https://git.example.org,alex,Gt-demo-3,,
Fastmail,https://app.fastmail.com,alex@example.com,Fm-demo-4,,
Bank,https://bank.example.com,alex-4821,Bk-demo-5,,
Netflix,https://netflix.com,alex@example.com,Nf-demo-6,,
CSV
cp "$ROOT/site/public/icon-192.png" "$W/Screenshot.png"

run_app() { # home scenarios shotsdir [env...]
  local home=$1 sc=$2 shots=$3; shift 3
  env HUSH_HOME="$W/$home" HUSHMAC_CLI="$BIN/hush" HUSHMAC_DIR_B="$W/b" HUSHMAC_DIR_C="$W/c" \
      HUSHMAC_PORT_A=44601 HUSHMAC_PORT_B=44602 HUSHMAC_TEST_CSV="$W/demo.csv" HUSHMAC_TEST_PNG="$W/Screenshot.png" \
      HUSHMAC_TEST_BACKUP="$W/backup.hush" "$@" "$APP" --drive "$sc" --out "$shots" 2>>"$W/app.err"
}

rc=0
# Each scenario starts from clean data directories, whatever ran before it.
fresh() { for d in "$@"; do rm -rf "$W/$d"; done; }

scenario_create_manage() {
  echo "### create identity in the app, approve a device, then day-to-day"
  fresh a c
  start a "MacBook Pro" 127.0.0.1:44601 --no-mdns
  start c "iPad" 127.0.0.1:44603 --no-mdns
  sleep 2
  run_app a create,manage "$OUT" | tee "$W/create-manage.out"; [ "${PIPESTATUS[0]}" -eq 0 ] || rc=1
  stop_all
}
scenario_join() {
  echo "### join an existing network found by mDNS"
  fresh b d
  start b "iPad" 0.0.0.0:44602
  sleep 2; hush b init > "$W/b.init"
  start d "MacBook Pro" 0.0.0.0:44604
  sleep 3
  run_app d join "$OUT" | tee "$W/join.out"; [ "${PIPESTATUS[0]}" -eq 0 ] || rc=1
  stop_all
}
scenario_restore() {
  echo "### restore from the 24-word phrase"
  fresh b e
  start b "iPad" 127.0.0.1:44602 --no-mdns
  sleep 2; hush b init > "$W/b.init"
  start e "MacBook Pro" 127.0.0.1:44605 --no-mdns
  sleep 2
  local phrase; phrase=$(python3 - "$W/b.init" <<'PY'
import re,sys
print(" ".join(re.findall(r"\d+\.\s+([a-z]+)", open(sys.argv[1]).read())))
PY
)
  run_app e restore "$OUT" HUSHMAC_TEST_PHRASE="$phrase" | tee "$W/restore.out"; [ "${PIPESTATUS[0]}" -eq 0 ] || rc=1
  stop_all
}

case "${1:-all}" in
  create-manage) scenario_create_manage ;;
  join) scenario_join ;;
  restore) scenario_restore ;;
  all) scenario_create_manage; scenario_join; scenario_restore ;;
  *) echo "unknown scenario"; exit 2 ;;
esac
echo; grep -hE "^(FAIL|DRIVER)" "$W"/*.out 2>/dev/null
exit $rc

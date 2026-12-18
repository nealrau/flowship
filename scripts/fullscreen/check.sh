#!/bin/sh
# Checks on this Mac that FlowShip's surfaces stay above a native full-screen
# app, without screen control: a small test app (FSProbe, built here, opened
# through Launch Services so macOS lets it come forward) goes into full screen
# on the main display, the notch shows working and the companion shows, and
# `flowship --layers` reads the window server: first watching through the zoom
# into full screen, then once in full screen. About 13 seconds; then the test
# app leaves full screen and quits, and the notch and the companion go back to
# live. Exit 0 when the reading in full screen passes and the test app, not
# FlowShip, is in front. Usage: scripts/fullscreen/check.sh [path to flowship]
set -u
FLOWSHIP=${1:-"$HOME/Applications/FlowShip.app/Contents/MacOS/flowship"}
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/flowship-fullscreen.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
if ! pgrep -qf "$FLOWSHIP"; then echo "FlowShip is not running from $FLOWSHIP"; exit 2; fi
if "$FLOWSHIP" --layers | grep -q "^Frontmost app: loginwindow"; then echo "The screen is locked; try again once it is unlocked."; exit 2; fi
APP="$WORK/FSProbe.app"
mkdir -p "$APP/Contents/MacOS"
swiftc -O "$HERE/probe.swift" -o "$APP/Contents/MacOS/FSProbe" || exit 2
cp "$HERE/Info.plist" "$APP/Contents/Info.plist"
codesign -s - --force "$APP" 2>/dev/null
"$FLOWSHIP" --notch working
"$FLOWSHIP" --companion show
sleep 1
"$FLOWSHIP" --layers 4 > "$WORK/watch.txt" &
WATCH=$!
sleep 0.2
open -n "$APP" --args 8
wait $WATCH
"$FLOWSHIP" --layers > "$WORK/full.txt"
status=$?
grep -q "^Frontmost app: FSProbe" "$WORK/full.txt" || { echo "The test app was not in front in full screen."; status=1; }
echo "== Watching from before the zoom into full screen (the zoom itself is drawn over everything by macOS) =="
sed -n '1,/^$/p' "$WORK/watch.txt"
echo "== In full screen =="
cat "$WORK/full.txt"
while pgrep -qf "FSProbe.app/Contents/MacOS/FSProbe"; do sleep 0.5; done
sleep 1
"$FLOWSHIP" --notch off
"$FLOWSHIP" --companion hide
echo "== After leaving full screen =="
"$FLOWSHIP" --layers | tail -3
exit $status

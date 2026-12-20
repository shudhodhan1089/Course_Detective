#!/bin/sh
set -eu

probe_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_dir=$(CDPATH='' cd -- "$probe_dir/../.." && pwd)
output_dir="$repo_dir/.tmp/phase0"
app="$output_dir/CourseDetective Playback Probe.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$output_dir/modules"
cp "$probe_dir/player.html" "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>PlaybackProbe</string>
  <key>CFBundleIdentifier</key><string>com.hackthrough.cousredetective.probe</string>
  <key>CFBundleName</key><string>CourseDetective Playback Probe</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1</string>
</dict></plist>
PLIST
swiftc -parse-as-library -module-cache-path "$output_dir/modules" "$probe_dir/PlayerProbe.swift" \
  -o "$app/Contents/MacOS/PlaybackProbe"

if [ "${1:-}" = "--build-only" ]; then
  printf '%s\n' "$app"
else
  exec "$app/Contents/MacOS/PlaybackProbe" "$@"
fi

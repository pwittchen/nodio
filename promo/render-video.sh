#!/bin/sh
# Renders the promo film: real UI captures (src/capture.mjs: the app on its mock backend, with the real
# Rust renderer), then src/film.html frame by frame through headless Chrome, a synthesised soundtrack,
# muxed into nodio-your-rules.mp4 (1920x1080, 30 fps, H.264 + AAC).
# Needs Node 22+, Rust, Google Chrome, ffmpeg and `npm ci` (Playwright's Chromium) in the repo root.
set -e
cd "$(dirname "$0")"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK" src/shots' EXIT
CARGO_TARGET_DIR=../target/promo cargo build --release --quiet --manifest-path src/render-helper/Cargo.toml
node src/capture.mjs src/shots
node src/film-render.mjs "$WORK/frames"
node src/film-audio.mjs "$WORK/frames/cues.json" "$WORK/audio.wav"
ffmpeg -v error -y -framerate 30 -pattern_type glob -i "$WORK/frames/f*.jpg" -i "$WORK/audio.wav" \
  -c:v libx264 -preset slow -crf 16 -pix_fmt yuv420p -tune grain \
  -c:a aac -b:a 192k -shortest -movflags +faststart nodio-your-rules.mp4
ls -lh nodio-your-rules.mp4

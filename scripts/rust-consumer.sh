#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
revision=3c8ccd863bbde1faf9d68f953834073d466271fd
work=$(mktemp -d "${TMPDIR:-/tmp}/media-engine-consumer.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
echo "Testing media-engine $revision"
git archive "$revision" rust/src rust/Cargo.toml rust/Cargo.lock docs/rust-baseline.json |
  tar -x -C "$work"
node --permission --allow-fs-read=. scripts/rust-baseline.mjs
cmp docs/rust-baseline.json "$work/docs/rust-baseline.json"

# Reuse the public API tests. Their Node subprocesses run one level above Cargo.
mkdir -p "$work/scripts" "$work/node_modules/@media-engine"
cp scripts/rust-*.mjs "$work/scripts/"
for package in core providers; do
  dest="$work/packages/$package"
  mkdir -p "$dest"
  cp -R "packages/$package/"{dist,package.json} "$dest/"
done
ln -s ../../packages/core "$work/node_modules/@media-engine/core"
mkdir -p "$work/consumer/tests"
cp rust/tests/{identity,metadata,related,playback,runtime}.rs "$work/consumer/tests/"
cd "$work/consumer"
cat > Cargo.toml <<'TOML'
[package]
name = "consumer"
version = "0.0.0"
edition = "2024"

[dependencies]
media-engine = { path = "../rust", version = "=0.1.0" }

[dev-dependencies]
serde_json = "1"
tokio = { version = "1", features = ["macros", "rt", "test-util"] }
url = "2"
TOML
cp ../rust/Cargo.lock Cargo.lock
cat >> Cargo.lock <<'TOML'

[[package]]
name = "consumer"
version = "0.0.0"
dependencies = ["media-engine", "serde_json", "tokio", "url"]
TOML
export CARGO_TARGET_DIR="$work/target"
cargo build --offline --locked -p media-engine
cargo test --offline --locked --tests -- --include-ignored

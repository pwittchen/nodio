#!/usr/bin/env bash
# Sets the app version everywhere it is recorded: the [workspace.package] version in
# Cargo.toml (the crates and the app bundle take it from there), the workspace crates in
# Cargo.lock, package.json and package-lock.json. Needs no network; commits nothing.
#
#   scripts/set-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

version="${1:-}"
version="${version#v}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "usage: scripts/set-version.sh X.Y.Z" >&2
    exit 2
fi

# The [workspace.package] version is the only `version = "…"` at the start of a line.
sed -i.bak -E "s/^version = \"[^\"]*\"$/version = \"$version\"/" Cargo.toml && rm Cargo.toml.bak
grep -q "^version = \"$version\"$" Cargo.toml || {
    echo "error: could not set the version in Cargo.toml" >&2
    exit 1
}

# Workspace crates are the Cargo.lock packages named nodio or nodio-* without a `source`
# (registry crates always have one, and come after `version`, so check the block's end).
awk -v version="$version" '
    function flush() {
        if (block != "") {
            if (ours && !sourced) sub(/\nversion = "[^"]*"/, "\nversion = \"" version "\"", block)
            printf "%s", block
        }
        block = ""; ours = 0; sourced = 0
    }
    /^\[\[package\]\]$/ { flush() }
    { block = block $0 "\n" }
    /^name = "nodio(-[a-z]+)?"$/ { ours = 1 }
    /^source = / { sourced = 1 }
    END { flush() }
' Cargo.lock > Cargo.lock.new && mv Cargo.lock.new Cargo.lock

npm version "$version" --no-git-tag-version --allow-same-version >/dev/null

echo "version set to $version"

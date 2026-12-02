#!/usr/bin/env bash
# Prepares a release: sets the version (Cargo.toml workspace version, which the app bundle
# also takes, plus package.json), commits "Release X.Y.Z" and tags vX.Y.Z. Pushing is left to
# you; the tag starts .github/workflows/release.yml.
#
#   scripts/release.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

version="${1:-}"
version="${version#v}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "usage: scripts/release.sh X.Y.Z" >&2
    exit 2
fi
if [ -n "$(git status --porcelain)" ]; then
    echo "error: the working tree has uncommitted changes" >&2
    exit 1
fi
if [ "$(git branch --show-current)" != master ]; then
    echo "error: not on master" >&2
    exit 1
fi
if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
    echo "error: tag v$version already exists" >&2
    exit 1
fi

# The [workspace.package] version is the only `version = "…"` at the start of a line.
sed -i '' -E "s/^version = \"[^\"]*\"$/version = \"$version\"/" Cargo.toml
grep -q "^version = \"$version\"$" Cargo.toml || { echo "error: could not set the version in Cargo.toml" >&2; exit 1; }
npm version "$version" --no-git-tag-version --allow-same-version >/dev/null
cargo update --workspace --offline -q

git add Cargo.toml Cargo.lock package.json package-lock.json
git commit -q -m "Release $version"
git tag "v$version"

echo "Release $version committed and tagged v$version. To publish:"
echo "  git push && git push origin v$version"

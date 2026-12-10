#!/usr/bin/env bash
# Prepare a release: set the version, update Cargo.lock, and turn the
# "## [Unreleased]" changelog section into "## [<version>] - <today>".
# Pushing the result to main publishes the release automatically.
#
# Usage: scripts/bump-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

new="${1:-}"
if [[ ! "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  echo "usage: scripts/bump-version.sh <version>   (e.g. 0.2.0)" >&2
  exit 1
fi
old=$(sed -n '/^\[workspace.package\]/,/^\[/ s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)
if [ "$old" = "$new" ]; then
  echo "Version is already $new." >&2
  exit 1
fi

# Cargo.toml (workspace version, inherited by every crate) and Cargo.lock.
sed -i.bak "/^\[workspace.package\]/,/^\[/ s/^version *= *\"$old\"/version = \"$new\"/" Cargo.toml
rm -f Cargo.toml.bak
cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace

# CHANGELOG.md: date the Unreleased section and start a new empty one.
today=$(date +%Y-%m-%d)
if grep -q '^## \[Unreleased\]' CHANGELOG.md; then
  awk -v v="$new" -v d="$today" '
    /^## \[Unreleased\]/ && !done { print; print ""; print "## [" v "] - " d; done = 1; next }
    { print }
  ' CHANGELOG.md > CHANGELOG.md.tmp
else
  awk -v v="$new" -v d="$today" '
    /^## \[/ && !done { print "## [" v "] - " d; print ""; print "- Describe the changes here."; print ""; done = 1 }
    { print }
  ' CHANGELOG.md > CHANGELOG.md.tmp
fi
mv CHANGELOG.md.tmp CHANGELOG.md

# Link reference for the new version, based on the existing ones.
base=$(sed -n 's/^\[[^]]*\]: \(.*\)\/releases\/tag\/v.*/\1/p' CHANGELOG.md | head -n1)
if [ -n "$base" ] && ! grep -q "^\[$new\]:" CHANGELOG.md; then
  printf '[%s]: %s/releases/tag/v%s\n' "$new" "$base" "$new" >> CHANGELOG.md
fi

echo "Version $old -> $new."
echo "Next: review CHANGELOG.md, then"
echo "  git commit -am \"Release v$new\" && git push"
echo "and GitHub Actions builds and publishes v$new."

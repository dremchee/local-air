#!/bin/sh
# Bump the product version, commit it, tag it and push both to origin.
# The tag starts .github/workflows/release.yml, which signs and publishes.
#
#   sh tools/release.sh patch|minor|major|X.Y.Z [--dry-run] [--no-check] [--yes]
#
# The next version follows the newer of the Cargo version and the latest
# stable tag. --dry-run only prints it. --no-check skips `make check`.
# --yes pushes without asking.
set -eu
cd "$(dirname "$0")/.."

MANIFESTS="panel/Cargo.toml station/Cargo.toml tools/appliance/Cargo.toml"
LOCKS="panel/Cargo.lock station/Cargo.lock tools/Cargo.lock panel/tools/desktop/Cargo.lock"

die() {
    echo "release: $*" >&2
    exit 1
}

bump=${1:-}
shift || true
dry=0 check=1 yes=0
for arg in "$@"; do
    case $arg in
    --dry-run) dry=1 ;;
    --no-check) check=0 ;;
    --yes) yes=1 ;;
    *) die "unknown option $arg" ;;
    esac
done

cargo_version() {
    sed -n 's/^version = "\([^"]*\)"$/\1/p' "$1" | head -n 1
}

# Print the larger of two X.Y.Z versions.
newer() {
    printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1
}

current=$(cargo_version panel/Cargo.toml)
for m in $MANIFESTS; do
    [ "$(cargo_version "$m")" = "$current" ] || die "$m is not at $current"
done
git fetch -q origin main --tags
latest=$(git tag -l 'v*' | while read -r t; do
    sh tools/ota-release.sh sequence "$t" >/dev/null 2>&1 && echo "${t#v}"
done | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
base=$(newer "$current" "${latest:-0.0.0}")

IFS=. read -r major minor patch <<EOF
$base
EOF
case $bump in
major) next=$((major + 1)).0.0 ;;
minor) next=$major.$((minor + 1)).0 ;;
patch) next=$major.$minor.$((patch + 1)) ;;
[0-9]*.[0-9]*.[0-9]*) next=$bump ;;
*) sed -n '2,9p' "$0" >&2; exit 2 ;;
esac
tag=v$next
sequence=$(sh tools/ota-release.sh sequence "$tag") || die "$tag is not a valid release tag"
[ "$next" != "$base" ] && [ "$(newer "$next" "$base")" = "$next" ] ||
    die "$next is not newer than $base"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "$tag already exists"

echo "Version: $current -> $next (release $sequence, latest tag ${latest:+v}${latest:-none})"
[ $dry -eq 0 ] || exit 0

[ "$(git symbolic-ref --short HEAD)" = main ] || die "switch to main first"
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] ||
    die "main differs from origin/main; pull or push first"
# Other work may be staged in a shared checkout. Never sweep it in.
git diff --cached --quiet || die "the index has staged changes"
git diff --quiet -- $MANIFESTS $LOCKS || die "version files have uncommitted changes"

for m in $MANIFESTS; do
    # Only the first, [package] version line.
    perl -0pi -e "s/^version = \"\\Q$current\\E\"/version = \"$next\"/m" "$m"
done
# Rewrite only the workspace's own entries in the lock files.
for m in panel/Cargo.toml station/Cargo.toml tools/Cargo.toml; do
    cargo update --quiet --offline --workspace --manifest-path "$m"
done
# The desktop preview pins the panel as a path dependency.
cargo update --quiet --offline -p air-display --manifest-path panel/tools/desktop/Cargo.toml
changed=$(git diff --name-only -- $MANIFESTS $LOCKS | sort | tr '\n' ' ')
expected=$(echo $MANIFESTS $LOCKS | tr ' ' '\n' | sort | tr '\n' ' ')
[ "$changed" = "$expected" ] || die "unexpected changes: $changed"

if [ $check -eq 1 ]; then
    make check || { git checkout -- $MANIFESTS $LOCKS; die "make check failed, version restored"; }
fi

git commit -q -m "Release $tag" -- $MANIFESTS $LOCKS
git tag "$tag"
echo
echo "Release notes for $tag:"
sh tools/ota-release.sh notes "$tag"
echo

if [ $yes -eq 0 ]; then
    printf 'Push main and %s to origin? [y/N] ' "$tag"
    read -r answer
    case $answer in
    y | Y | yes) ;;
    *)
        echo "Not pushed. To undo: git tag -d $tag && git reset --soft HEAD~1"
        exit 1
        ;;
    esac
fi
git push -q origin main
git push -q origin "$tag"
echo "Pushed $tag. The release workflow signs and publishes it."

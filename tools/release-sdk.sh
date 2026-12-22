#!/bin/sh
# Release the add-on SDK apart from the firmware.
#
#   sh tools/release-sdk.sh patch|minor|major|X.Y.Z|current [--yes]
#   sh tools/release-sdk.sh check   print the version, fail if it is released
#   sh tools/release-sdk.sh notes   print the release notes
#
# Sets the version in sdk/Cargo.toml, commits and pushes it to main and starts
# .github/workflows/sdk.yml, which builds and publishes sdk-vX.Y.Z. `current`
# releases the version that is there. --yes does not ask before the push.
set -eu
cd "$(dirname "$0")/.."

MANIFEST=sdk/Cargo.toml

die() {
    echo "release-sdk: $*" >&2
    exit 1
}

# The first, [package] version line.
current=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' "$MANIFEST" | head -n 1)

released() {
    git rev-parse -q --verify "refs/tags/sdk-v$1" >/dev/null
}

notes() {
    # What the SDK is made of. Other changes belong to the firmware.
    previous=$(git tag --list 'sdk-v*' --sort=-v:refname | head -n 1)
    if [ -n "$previous" ]; then
        git log --no-merges --invert-grep --grep='^Release ' --format='- %s' \
            "$previous..HEAD" -- sdk extensions panel/tools/desktop
        echo
    fi
    cat <<'EOF'
For a Mac with Apple silicon. Read the [guide](https://dremchee.github.io/local-air/sdk). The SDK has no Apple developer signature, so allow the unpacked folder once:

```sh
xattr -dr com.apple.quarantine local-air-sdk
```
EOF
}

case ${1:-} in
check)
    released "$current" && die "sdk-v$current is already released: set a new version with tools/release-sdk.sh"
    echo "$current"
    exit 0
    ;;
notes)
    notes
    exit 0
    ;;
esac

IFS=. read -r major minor patch <<EOF
$current
EOF
case ${1:-} in
major) next=$((major + 1)).0.0 ;;
minor) next=$major.$((minor + 1)).0 ;;
patch) next=$major.$minor.$((patch + 1)) ;;
current) next=$current ;;
[0-9]*.[0-9]*.[0-9]*) next=$1 ;;
*) sed -n '2,10p' "$0" >&2; exit 2 ;;
esac
yes=0
case ${2:-} in
--yes) yes=1 ;;
"") ;;
*) die "unknown option $2" ;;
esac
echo "$next" | grep -Eqx '[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}' || die "$next is not a version"

command -v gh >/dev/null || die "gh is required"
[ "$(git symbolic-ref --short HEAD)" = main ] || die "switch to main first"
git fetch -q origin main --tags
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] ||
    die "main differs from origin/main; pull or push first"
released "$next" && die "sdk-v$next already exists"

echo "SDK version: $current -> $next"
echo
notes
echo
if [ $yes -eq 0 ]; then
    printf 'Release SDK %s from main? [y/N] ' "$next"
    read -r answer
    case $answer in
    y | Y | yes) ;;
    *) die "nothing changed" ;;
    esac
fi

if [ "$next" != "$current" ]; then
    # Other work may be staged in a shared checkout. Never sweep it in.
    git diff --quiet HEAD -- "$MANIFEST" Cargo.lock || die "version files have uncommitted changes"
    perl -0pi -e "s/^version = \"\\Q$current\\E\"/version = \"$next\"/m" "$MANIFEST"
    cargo update --quiet --offline --workspace
    git commit -q -m "Release SDK $next" -- "$MANIFEST" Cargo.lock
    git push -q origin main
fi
gh workflow run sdk.yml --ref main -f publish=true
echo "Started. The release appears as sdk-v$next: gh run list --workflow sdk.yml"

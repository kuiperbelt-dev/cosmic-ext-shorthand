#!/bin/sh
# Copies the typing service from its own repository, as committed there, into vendor/. Never edit the copy.
# usage: tools/sync-typing.sh [--check] PATH/TO/cosmic-ext-typing     --check: only say whether the copy is current
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
check=
if [ "${1:-}" = --check ]; then check=1; shift; fi
from=${1:?usage: sync-typing.sh [--check] PATH}
to=$repo/vendor/cosmic-ext-typing
commit=$(git -C "$from" rev-parse HEAD)
new=$(mktemp -d)
trap 'rm -rf "$new"' EXIT
git -C "$from" archive HEAD Cargo.toml LICENSE README.md rustfmt.toml src | tar -x -C "$new"
echo "cosmic-ext-typing $commit" > "$new/SOURCE"
# Here the logging crate is part of the app's copy of the shared parts.
sed -i 's|path = "vendor/cosmic-ext-log"|path = "../cosmic-ext-parts/log"|' "$new/Cargo.toml"
if [ -n "$check" ]; then
    diff -r "$new" "$to" && echo "current: $commit"
    exit
fi
if [ -d "$to" ] && ! diff -rq "$new/src" "$to/src" > /dev/null; then
    copy() { sed -n 's/^pub const COPY: u32 = \([0-9]*\);/\1/p' "$1/src/lib.rs"; }
    if [ "$(copy "$new")" -le "$(copy "$to")" ]; then
        echo "raise COPY in src/lib.rs first, or a running service is not replaced after an update" >&2
        exit 1
    fi
fi
rm -rf "$to"
cp -r "$new" "$to"
chmod 755 "$to"
echo "copied $commit"

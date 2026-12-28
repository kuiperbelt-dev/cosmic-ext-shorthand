#!/usr/bin/env bash
# Installs the package with apt in a fresh container, runs it, then removes it and checks that
# nothing is left. Usage: tools/check-deb.sh <folder with the .deb file> <image>
# (image: ubuntu:24.04, debian:13). DOCKER_CPUS limits the container's cores.
set -euo pipefail

dir=$(realpath "${1:?usage: check-deb.sh folder image}")
image=${2:?usage: check-deb.sh folder image}
cpus=()
[ -z "${DOCKER_CPUS:-}" ] || cpus=(--cpus "$DOCKER_CPUS")

docker run --rm "${cpus[@]}" -v "$dir":/dist:ro "$image" bash -euo pipefail -c '
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y --no-install-recommends /dist/cosmic-ext-shorthand_*.deb
echo "installed: $(dpkg-query -W -f="\${Version}" cosmic-ext-shorthand)"

echo "--- version and help"
cosmic-ext-shorthand --version
cosmic-ext-shorthand --help
# With no desktop to draw on, the program says so and exits.
if XDG_RUNTIME_DIR=$(mktemp -d) timeout 20 cosmic-ext-shorthand; then echo "the window opened with no desktop"; exit 1; fi
# The typing service needs a desktop too.
if XDG_RUNTIME_DIR=$(mktemp -d) timeout 20 /usr/lib/cosmic-ext-shorthand/typing; then echo "the typing service ran with no desktop"; exit 1; elif [ $? = 124 ]; then echo "the typing service hangs with no desktop"; exit 1; fi

echo "--- files"
dpkg -L cosmic-ext-shorthand | sort > /tmp/files
dpkg-query -W -f="\${Conffiles}" cosmic-ext-shorthand | awk "NF {print \$1}" > /tmp/conffiles
echo "conffiles: $(tr "\n" " " < /tmp/conffiles)"
for f in /usr/bin/cosmic-ext-shorthand \
    /usr/lib/cosmic-ext-shorthand/typing \
    /etc/xdg/autostart/dev.kuiperbelt.Shorthand.desktop \
    /usr/share/applications/dev.kuiperbelt.Shorthand.desktop \
    /usr/share/icons/hicolor/scalable/apps/dev.kuiperbelt.Shorthand.svg \
    /usr/share/icons/hicolor/symbolic/apps/dev.kuiperbelt.Shorthand-symbolic.svg \
    /usr/share/metainfo/dev.kuiperbelt.Shorthand.metainfo.xml \
    /usr/share/doc/cosmic-ext-shorthand/copyright; do
    test -e "$f" || { echo "missing $f"; exit 1; }
done
# Container images drop man pages and most docs from what dpkg unpacks, so these two
# are checked in the package itself.
for f in ./usr/share/man/man1/cosmic-ext-shorthand.1.gz \
    ./usr/share/doc/cosmic-ext-shorthand/THIRD-PARTY-LICENSES.md.gz; do
    dpkg-deb -c /dist/cosmic-ext-shorthand_*.deb | grep " $f\$" > /dev/null || { echo "not in the package: $f"; exit 1; }
done

echo "--- dependencies"
dpkg -s cosmic-ext-shorthand | grep -E "^(Depends|Recommends|Suggests):"
missing=$(ldd /usr/bin/cosmic-ext-shorthand /usr/lib/cosmic-ext-shorthand/typing | grep "not found" || true)
test -z "$missing" || { echo "unresolved libraries:"; echo "$missing"; exit 1; }

# Leftovers are files from the package that are still on disk. After remove only
# configuration files (conffiles) may stay; after purge nothing may.
leftovers() {
    while read -r f; do
        if [ -f "$f" ] || [ -L "$f" ]; then echo "$f"; fi
    done < /tmp/files
}

echo "--- remove"
apt-get remove -y cosmic-ext-shorthand
leftovers | sort > /tmp/left
hash -r
if ! command -v cosmic-ext-shorthand > /dev/null; then echo "binary gone"; else echo "still on PATH"; exit 1; fi
unexpected=$(grep -vxFf /tmp/conffiles /tmp/left || true)
test -z "$unexpected" || { echo "left behind after remove: $unexpected"; exit 1; }
echo "kept after remove (conffiles): $(tr "\n" " " < /tmp/left)"

echo "--- purge"
apt-get purge -y cosmic-ext-shorthand > /dev/null
left=$(leftovers)
test -z "$left" || { echo "left behind after purge: $left"; exit 1; }
echo "OK $(sed -n "s/^PRETTY_NAME=//p" /etc/os-release)"
'

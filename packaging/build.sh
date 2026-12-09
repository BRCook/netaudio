#!/bin/bash
# Build the brcook-netaudio Debian package for this machine's architecture:
#
#   packaging/build.sh VERSION WHEEL [OUTPUT_FOLDER]
#
# For example: packaging/build.sh 3.0.0 dist/netaudio-3.0.0-py3-none-manylinux_2_28_x86_64.whl dist
#
# WHEEL is the release workflow's netaudio wheel for this architecture. Run it on Debian 13, as root, on the
# architecture being built (amd64 or arm64): pip downloads the dependencies' wheels for this Python and this CPU.
# The release workflow (.github/workflows/release.yml) runs it in Debian 13 containers on GitHub's amd64 and
# arm64 machines.
#
# For testing away from Debian 13: PYTHON names a Python 3.13 to download the wheels with.
#
# Makes brcook-netaudio_VERSION_ARCH.deb in the output folder. The package holds every wheel it installs, so it
# installs without a network.

set -euo pipefail
# A cache is no use to a one-off build (and in GitHub's container, its folder belongs to another user).
export PIP_NO_CACHE_DIR=1

die() { printf 'build.sh: %s\n' "$*" >&2; exit 1; }

[[ $# -ge 2 ]] || die "usage: packaging/build.sh VERSION WHEEL [OUTPUT_FOLDER]"
VERSION=$1
WHEEL=$(realpath "$2")
OUT=$(realpath -m "${3:-dist}")
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
ARCH=$(dpkg --print-architecture)
PACKAGE=brcook-netaudio
PREFIX=/opt/$PACKAGE

[[ $EUID -eq 0 ]] || die "run this as root"
[[ $ARCH == amd64 || $ARCH == arm64 ]] || die "brcook-netaudio is built for amd64 and arm64, and this is $ARCH"
[[ -f $WHEEL ]] || die "no wheel at $WHEEL"
PYTHON=${PYTHON:-python3}
"$PYTHON" -c 'import sys; sys.exit(sys.version_info[:2] != (3, 13))' \
    || die "this needs Debian 13's Python 3.13, and this is $("$PYTHON" --version)"

declared=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$REPO/pyproject.toml" | head -1)
[[ $declared == "$VERSION" ]] || die "pyproject.toml says version $declared, but this is being built as $VERSION"
[[ $(basename "$WHEEL") == netaudio-"$VERSION"-*.whl ]] || die "$(basename "$WHEEL") isn't netaudio $VERSION's wheel"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
ROOT=$WORK/root
WHEELS=$ROOT$PREFIX/wheels
mkdir -p "$OUT" "$WHEELS"

echo "==> Downloading netaudio's dependencies, checking each against requirements.txt's hashes"
# requirements.txt starts with "-e .", netaudio itself, which comes from WHEEL instead.
grep -v '^-e ' "$REPO/requirements.txt" > "$WORK/requirements.txt"
"$PYTHON" -m venv "$WORK/venv"
"$WORK/venv/bin/pip" download --quiet --only-binary=:all: --no-deps --require-hashes \
    -r "$WORK/requirements.txt" -d "$WHEELS"
cp "$WHEEL" "$WHEELS/"

echo "==> Pinning them for installing offline"
python3 "$REPO/packaging/pin_wheels.py" "$WHEELS" --except netaudio > "$ROOT$PREFIX/requirements.lock"
python3 "$REPO/packaging/pin_wheels.py" "$WHEELS" --only netaudio > "$ROOT$PREFIX/netaudio.lock"

echo "==> Laying out the package"
install -d "$ROOT/usr/lib/systemd/system" "$ROOT/usr/bin" "$ROOT/etc/$PACKAGE" \
    "$ROOT/usr/share/doc/$PACKAGE" "$ROOT/usr/share/lintian/overrides" "$ROOT/DEBIAN"
install -m 644 "$REPO/systemd/$PACKAGE.service" "$ROOT/usr/lib/systemd/system/"
install -m 644 "$REPO/packaging/config.toml" "$ROOT/etc/$PACKAGE/config.toml"
ln -s "$PREFIX/venv/bin/netaudio" "$ROOT/usr/bin/$PACKAGE"
install -m 644 "$REPO/LICENSE" "$ROOT/usr/share/doc/$PACKAGE/copyright"
install -m 644 "$REPO/README.md" "$ROOT/usr/share/doc/$PACKAGE/README.md"
install -m 644 "$REPO/packaging/debian/lintian-overrides" "$ROOT/usr/share/lintian/overrides/$PACKAGE"
MAINTAINER=$(sed -n 's/^Maintainer: //p' "$REPO/packaging/debian/control")
printf '%s (%s) unstable; urgency=medium\n\n  * netaudio %s: see https://github.com/BRCook/netaudio/releases\n\n -- %s  %s\n' \
    "$PACKAGE" "$VERSION" "$VERSION" "$MAINTAINER" "$(date -R)" | gzip -9n > "$ROOT/usr/share/doc/$PACKAGE/changelog.gz"
for script in postinst prerm postrm; do
    install -m 755 "$REPO/packaging/debian/$script" "$ROOT/DEBIAN/$script"
done
install -m 644 "$REPO/packaging/debian/conffiles" "$ROOT/DEBIAN/conffiles"
sed -e "s/@VERSION@/$VERSION/" -e "s/@ARCH@/$ARCH/" -e "s/@SIZE@/$(du -sk --exclude=DEBIAN "$ROOT" | cut -f1)/" \
    "$REPO/packaging/debian/control" > "$ROOT/DEBIAN/control"
# dpkg-deb refuses a control file without a final newline, which an editor can easily drop.
[[ -z $(tail -c 1 "$ROOT/DEBIAN/control") ]] || echo >> "$ROOT/DEBIAN/control"

DEB=$OUT/${PACKAGE}_${VERSION}_${ARCH}.deb
dpkg-deb --root-owner-group -Zxz --build "$ROOT" "$DEB" >/dev/null
echo "    $DEB"

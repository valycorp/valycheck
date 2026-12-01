#!/usr/bin/env bash
# Builds valycheck's .deb around a built binary: the binary, the systemd unit,
# the settings in /etc/valycheck (dpkg conffiles) and the maintainer scripts
# that create the valycheck user. No compiler is involved, so the release
# workflow packages the binaries dist already built, for every architecture.
#
# Usage: packaging/deb/build.sh <binary> <version> <amd64|arm64> <out-dir>
# Prints the path of the .deb it wrote.
set -euo pipefail
# Directories in the package come out 0755 whatever the caller's umask.
umask 022

if [ $# -ne 4 ]; then
    echo "usage: $0 <binary> <version> <amd64|arm64> <out-dir>" >&2
    exit 2
fi
binary=$1
version=${2#v}
arch=$3
out=$4
case $arch in
amd64 | arm64) ;;
*)
    echo "$0: unsupported architecture: $arch" >&2
    exit 2
    ;;
esac

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
# mktemp makes it 0700, and it becomes the package's root directory.
chmod 0755 "$stage"

install -d -m 0755 "$stage/DEBIAN" "$stage/usr/bin" "$stage/etc/valycheck" \
    "$stage/usr/lib/systemd/system" "$stage/usr/share/doc/valycheck"
install -m 0755 "$binary" "$stage/usr/bin/valycheck"
install -m 0640 "$here/valycheck.env" "$stage/etc/valycheck/valycheck.env"
install -m 0640 "$here/valycheck.toml" "$stage/etc/valycheck/valycheck.toml"
install -m 0644 "$here/valycheck.service" "$stage/usr/lib/systemd/system/valycheck.service"
install -m 0644 "$root/README.md" "$root/LICENSE" "$stage/usr/share/doc/valycheck/"
install -m 0644 "$root/examples/valycheck.toml" "$stage/usr/share/doc/valycheck/valycheck.toml.example"
install -m 0644 "$here/conffiles" "$stage/DEBIAN/conffiles"
install -m 0755 "$here/postinst" "$here/prerm" "$here/postrm" "$stage/DEBIAN/"

# The binary links glibc dynamically: depend on the newest symbol version it
# uses, read with readelf, which reads any architecture's ELF.
glibc=$(readelf --version-info "$binary" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1 || true)
depends="adduser, ca-certificates, libc6${glibc:+ (>= $glibc)}"
size=$(du -sk --exclude=DEBIAN "$stage" | cut -f1)
sed -e "s/@VERSION@/$version/" -e "s/@ARCH@/$arch/" -e "s/@DEPENDS@/$depends/" -e "s/@SIZE@/$size/" \
    "$here/control.in" >"$stage/DEBIAN/control"

mkdir -p "$out"
deb="$out/valycheck_${version}_${arch}.deb"
dpkg-deb --root-owner-group --build "$stage" "$deb" >/dev/null
echo "$deb"

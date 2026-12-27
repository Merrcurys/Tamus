#!/usr/bin/env bash
# Run in target/packages after verifying all checksums. Keep the two
# choices independently downloadable and verifiable on Windows and Linux.
set -euo pipefail

case "$RUNNER_OS" in
    Windows)
        install=(Tamus-*-setup.exe)
        portable=(Tamus-*.zip)
        ;;
    Linux)
        install=(Tamus-*.deb)
        portable=(Tamus-*.tar.gz)
        ;;
    *) echo "Unsupported runner: $RUNNER_OS" >&2; exit 1 ;;
esac
for kind in install portable; do
    declare -n paths="$kind"
    if (( ${#paths[@]} != 1 )) || [[ ! -s "${paths[0]}" ]]; then
        echo "Expected exactly one $kind package" >&2
        exit 1
    fi
done
if [[ $RUNNER_OS = Linux ]]; then
    # Compare everything a user will install, including desktop resources
    # and docs. No root privileges or package installation are needed.
    check=$(mktemp -d "$RUNNER_TEMP/tamus-verify.XXXXXX")
    dpkg-deb -x "${install[0]}" "$check/deb"
    mkdir "$check/archive"
    tar -xzf "${portable[0]}" --strip-components=1 -C "$check/archive"
    diff -qr "$check/deb/usr" "$check/archive/usr"
    # Both Linux downloads should work with the same baseline. Check the
    # installed binary as well as the dependency seen by apt.
    minimum=$(bash "$(dirname "$0")/linux-glibc.sh" "$check/deb/usr/bin/tamus")
    declared=$(dpkg-deb -f "${install[0]}" Depends)
    test "$(cat "$check/archive/usr/share/doc/tamus/GLIBC")" = "$minimum"
    if [[ ", $declared," != *", libc6 (>= $minimum),"* ]]; then
        echo "Wrong libc6 dependency in DEB: $declared" >&2
        exit 1
    fi
    if ! dpkg --compare-versions "$minimum" le 2.35; then
        echo "The Linux download requires glibc $minimum, expected at most 2.35" >&2
        exit 1
    fi
    echo "Verified glibc $minimum in ELF, DEB dependencies and tar archive"
    for package in deb archive; do
        test -x "$check/$package/usr/bin/tamus"
    done
    "$check/archive/usr/bin/tamus" check "$check/archive/usr/share/doc/tamus/Example.rsf"
fi
mkdir ../portable
mv "${portable[0]}" ../portable/
sha256sum "${install[0]}" >SHA256SUMS
sha256sum -c SHA256SUMS
cd ../portable
sha256sum "${portable[0]}" >SHA256SUMS
sha256sum -c SHA256SUMS

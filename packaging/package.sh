#!/usr/bin/env bash
# Build the native package on the destination OS. No signing or upload credentials.
set -euo pipefail
# All distribution directories and docs must be readable after installation,
# even when the builder starts with a private umask (e.g. 0077).
umask 022
cd "$(dirname "$0")/.."
system="$(uname -s)"
arch="$(uname -m)"
other=""
if [[ $# == 1 && "$1" == --universal && "$system" == Darwin ]]; then
    case "$arch" in
        x86_64) other=aarch64-apple-darwin ;;
        arm64) other=x86_64-apple-darwin ;;
        *) echo "Unsupported macOS architecture: $arch" >&2; exit 2 ;;
    esac
elif [[ $# != 0 ]]; then
    echo "Usage: bash packaging/package.sh [--universal (macOS only)]" >&2
    exit 2
fi
if [[ "$system" == Darwin ]]; then
    export MACOSX_DEPLOYMENT_TARGET=11.0
fi
cargo build --locked --release --bin tamus
version="$(target/release/tamus --version | awk '{print $2}')"
out="$PWD/target/packages"
if [[ -n "$other" ]]; then
    # Link both slices against the current SDK. This works even when the
    # other architecture's native test runner is waiting for capacity.
    cargo build --locked --release --bin tamus --target "$other"
    out="$PWD/target/universal"
    arch=universal
fi
mkdir -p "$out"
work="$(mktemp -d "$PWD/target/package.XXXXXXXX")"

copy_docs() {
    mkdir -p "$1"
    install -m644 LICENSE "$1/LICENSE"
    install -m644 RUST.md "$1/RUST.md"
    install -m644 rust/fonts/LICENSE.txt "$1/Liberation-OFL.txt"
    install -m644 rust/fonts/Golos-OFL.txt "$1/Golos-OFL.txt"
    target/release/tamus demo "$1/Example.rsf"
    chmod 644 "$1/Example.rsf"
}

case "$system" in
    Linux)
        name="Tamus-$version-linux-$arch"
        tree="$work/$name"
        install -D -m755 target/release/tamus "$tree/usr/bin/tamus"
        install -D -m644 packaging/tamus.png "$tree/usr/share/icons/hicolor/512x512/apps/org.tamus.Tamus.png"
        install -D -m644 packaging/org.tamus.Tamus.desktop "$tree/usr/share/applications/org.tamus.Tamus.desktop"
        install -D -m644 packaging/org.tamus.Tamus.xml "$tree/usr/share/mime/packages/org.tamus.Tamus.xml"
        copy_docs "$tree/usr/share/doc/tamus"
        minimum=$(bash packaging/linux-glibc.sh "$tree/usr/bin/tamus")
        printf '%s\n' "$minimum" >"$tree/usr/share/doc/tamus/GLIBC"
        echo "Minimum glibc · $minimum ($arch)"
        "$tree/usr/bin/tamus" check "$tree/usr/share/doc/tamus/Example.rsf"
        tar -C "$work" -czf "$out/$name.tar.gz" "$name"
        if command -v dpkg-deb >/dev/null; then
            mkdir -p "$tree/DEBIAN"
            cat > "$tree/DEBIAN/control" <<CONTROL
Package: tamus
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: Tamus contributors <36565723+Sareff@users.noreply.github.com>
Description: Native IDEF0 and DFD modeller for Ramus projects
Section: graphics
Priority: optional
Depends: libc6 (>= $minimum), libgcc-s1, libgl1, libegl1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: xdg-desktop-portal, zenity, cups-client
CONTROL
            dpkg-deb --root-owner-group --build "$tree" "$out/$name.deb"
        fi
        ;;
    Darwin)
        app="$work/Tamus.app"
        mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
        executable="$app/Contents/MacOS/tamus"
        if [[ -n "$other" ]]; then
            lipo -create target/release/tamus "target/$other/release/tamus" -output "$executable"
            chmod 755 "$executable"
            lipo "$executable" -verify_arch x86_64 arm64
            lipo -info "$executable"
        else
            install -m755 target/release/tamus "$executable"
        fi
        install -m644 packaging/tamus.icns "$app/Contents/Resources/tamus.icns"
        sed "s/@VERSION@/$version/g" packaging/macos.plist > "$app/Contents/Info.plist"
        plutil -lint "$app/Contents/Info.plist"
        copy_docs "$app/Contents/Resources"
        codesign --force --sign - "$app"
        codesign --verify --all-architectures --strict "$app"
        "$executable" check "$app/Contents/Resources/Example.rsf"
        ln -s /Applications "$work/Applications"
        image="$out/Tamus-$version-macos-$arch.dmg"
        # ULMO is readable since macOS 10.15, earlier than our 11.0
        # deployment target. Retain the existing zlib fallback. A busy
        # runner may take a few seconds to detach its staging image.
        for attempt in 1 2 3; do
            format=ULMO
            if [[ "$attempt" == 3 ]]; then format=UDZO; fi
            if hdiutil create -fs HFS+ -volname Tamus -srcfolder "$work" -format "$format" -ov "$image" \
                && hdiutil verify "$image"; then
                echo "Verified $format image: $image"
                break
            fi
            if [[ "$attempt" == 3 ]]; then exit 1; fi
            echo "Retrying DMG packaging (attempt $((attempt+1)))" >&2
            sleep "$((attempt*3))"
        done
        ;;
    *) echo "Use package.ps1 for Windows" >&2; exit 1 ;;
esac
chmod 644 "$out"/*
ls -lh "$out"

#!/usr/bin/env bash
# Build the native package on the destination OS. No signing or upload credentials.
set -euo pipefail
# All distribution directories and docs must be readable after installation,
# even when the builder starts with a private umask (e.g. 0077).
umask 022
cd "$(dirname "$0")/.."
system="$(uname -s)"
arch="$(uname -m)"
if [[ "$system" == Darwin ]]; then
    export MACOSX_DEPLOYMENT_TARGET=11.0
fi
cargo build --locked --release --bin tamus
version="$(target/release/tamus --version | awk '{print $2}')"
mkdir -p target/packages
out="$PWD/target/packages"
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
Depends: libc6, libgcc-s1, libgl1, libegl1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: xdg-desktop-portal, zenity
CONTROL
            dpkg-deb --root-owner-group --build "$tree" "$out/$name.deb"
        fi
        ;;
    Darwin)
        app="$work/Tamus.app"
        mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
        install -m755 target/release/tamus "$app/Contents/MacOS/tamus"
        install -m644 packaging/tamus.icns "$app/Contents/Resources/tamus.icns"
        sed "s/@VERSION@/$version/g" packaging/macos.plist > "$app/Contents/Info.plist"
        plutil -lint "$app/Contents/Info.plist"
        copy_docs "$app/Contents/Resources"
        codesign --force --sign - "$app"
        codesign --verify --strict "$app"
        "$app/Contents/MacOS/tamus" check "$app/Contents/Resources/Example.rsf"
        ln -s /Applications "$work/Applications"
        image="$out/Tamus-$version-macos-$arch.dmg"
        # hdiutil may fail to detach its temporary image on a busy runner.
        # Use a fresh staging directory, surface diagnostics and only ship
        # a verified UDZO image. Do not mount or eject unrelated volumes.
        for attempt in 1 2 3; do
            if hdiutil create -fs HFS+ -volname Tamus -srcfolder "$work" -format UDZO -ov "$image"; then
                break
            fi
            if [[ "$attempt" == 3 ]]; then exit 1; fi
            echo "Retrying DMG packaging (attempt $((attempt+1)))" >&2
            sleep "$((attempt*3))"
        done
        hdiutil verify "$image"
        ;;
    *) echo "Use package.ps1 for Windows" >&2; exit 1 ;;
esac
chmod 644 "$out"/*
ls -lh "$out"

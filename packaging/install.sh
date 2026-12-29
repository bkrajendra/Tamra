#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Installs the newest Tamra on Linux for one user, or updates it:
#   curl -fsSL https://github.com/bkrajendra/Tamra/releases/latest/download/install.sh | sh
# It puts the program into ~/.local/bin and an entry into the menu. To remove it:
#   curl -fsSL https://github.com/bkrajendra/Tamra/releases/latest/download/install.sh | sh -s -- --remove
set -eu

releases=${TAMRA_RELEASES:-https://github.com/bkrajendra/Tamra/releases}
bin=$HOME/.local/bin
share=${XDG_DATA_HOME:-$HOME/.local/share}
entry=$share/applications/tamra.desktop
icon=$share/icons/hicolor/256x256/apps/tamra.png

fail() {
    echo "install.sh: $*" >&2
    exit 1
}

if [ "${1:-}" = --remove ]; then
    [ ! -x "$bin/tamra" ] || "$bin/tamra" quit || true
    rm -f "$bin/tamra" "$bin/.tamra.old" "$entry" "$icon"
    echo "Tamra is removed. Its settings are still in ~/.local/state/tamra."
    exit 0
fi

[ "$(uname -s)" = Linux ] || fail "this is for Linux; see $releases for other systems"
case $(uname -m) in
    x86_64 | amd64) platform=linux-x64 ;;
    aarch64 | arm64) platform=linux-arm64 ;;
    *) fail "there is no Tamra for $(uname -m)" ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/latest.json" "$releases/latest/download/latest.json" || fail "could not look for the newest version"
version=$(sed -n 's/^ *"version": "\([0-9A-Za-z.-]*\)".*/\1/p' "$work/latest.json")
[ -n "$version" ] || fail "the list of the release names no version"
name=tamra-v$version-$platform
sum=$(sed -n "/\"name\": \"$name\.tar\.gz\"/,/}/s/.*\"sha256\": \"\([0-9a-f]*\)\".*/\1/p" "$work/latest.json")
[ -n "$sum" ] || fail "Tamra $version has no $platform archive"

echo "Downloading Tamra $version"
curl -fsSL -o "$work/$name.tar.gz" "$releases/download/v$version/$name.tar.gz" || fail "the download failed"
echo "$sum  $work/$name.tar.gz" | sha256sum -c --quiet - || fail "the download does not match its checksum"
tar -xzf "$work/$name.tar.gz" -C "$work"

mkdir -p "$bin" "$(dirname "$entry")" "$(dirname "$icon")"
# Beside it and then renamed: a Tamra that is running keeps its file.
cp "$work/$name/tamra" "$bin/.tamra.new"
chmod 755 "$bin/.tamra.new"
mv -f "$bin/.tamra.new" "$bin/tamra"
cp "$work/$name/tamra.png" "$icon"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Tamra
Comment=Viewer and AI editor for KiCad projects
Exec="$bin/tamra"
Icon=$icon
Terminal=false
Categories=Development;Electronics;Engineering;
Keywords=KiCad;PCB;schematic;
EOF
echo "Tamra $version is in $bin/tamra and in the menu of your desktop."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "To start it from a terminal, add $bin to your PATH." ;;
esac

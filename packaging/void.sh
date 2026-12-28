#!/bin/sh
# Baut ein Paket für Void Linux nach target/paket. Installiert und veröffentlicht nichts.
set -eu
cd "$(dirname "$0")/.."

if [ -n "$(git status --porcelain)" ]; then
	echo "Erst alles einchecken, sonst passt die Nummer nicht zum Inhalt" >&2
	exit 1
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
# Mit der Zahl der Stände, damit jeder neue Bau als Aktualisierung gilt
name=stralar-studio-$version.$(git rev-list --count HEAD)_1
arch=$(xbps-uhelper arch)
out=$PWD/target/paket
root=$out/inhalt

# Ein eigener Ordner: Die Pfade dieses Rechners gehören nicht ins Paket
RUSTFLAGS="--remap-path-prefix=$PWD=/stralar --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
	cargo build --release --locked -p stralar-studio --target-dir "$out/bau"

rm -rf "$root"
install -Dm755 "$out/bau/release/stralar-studio" "$root/usr/bin/stralar-studio"
strip "$root/usr/bin/stralar-studio"
install -Dm644 packaging/de.stralar.Studio.desktop -t "$root/usr/share/applications"
install -Dm644 packaging/de.stralar.Studio.svg -t "$root/usr/share/icons/hicolor/scalable/apps"
install -Dm644 LICENSE assets/AdwaitaSans-LICENSE -t "$root/usr/share/licenses/stralar-studio"
desktop-file-validate "$root/usr/share/applications/de.stralar.Studio.desktop"
if grep -qF "$HOME" "$root/usr/bin/stralar-studio"; then
	echo "Im Programm steht noch der Pfad des eigenen Ordners" >&2
	exit 1
fi

cd "$out"
rm -f stralar-studio-*.xbps
# Fenster und Grafik lädt das Programm erst beim Start, das sieht man ihm nicht an
xbps-create -q -A "$arch" -n "$name" -s "Slicer für 3D-Drucker" -l AGPL-3.0-only \
	-D "glibc>=2.39_1 libgcc>=4.4.0_1 wayland>=1.20.0_1 libxkbcommon>=1.0.0_1 vulkan-loader>=1.3.0_1 libglvnd>=1.3.0_1 xdg-desktop-portal>=1.14.0_1 hicolor-icon-theme>=0_1" \
	"$root"
xbps-rindex -a "$name.$arch.xbps"
echo
echo "Fertig: $out/$name.$arch.xbps"
echo "Einrichten: sudo xbps-install -S -R $out stralar-studio"

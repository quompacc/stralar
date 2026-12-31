#!/bin/sh
# Baut ein Paket für Arch Linux nach target/paket-arch, in einem Container mit
# aktuellem Arch. Installiert und veröffentlicht nichts.
set -eu
cd "$(dirname "$0")/.."
if [ -n "$(git status --porcelain)" ]; then
	echo "Erst alles einchecken, sonst passt die Nummer nicht zum Inhalt" >&2
	exit 1
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
# Mit der Zahl der Stände, damit jeder neue Bau als Aktualisierung gilt
version=$version.$(git rev-list --count HEAD)
out=$PWD/target/paket-arch
mkdir -p "$out/quelle" "$out/cargo"
git archive HEAD | tar -x -C "$out/quelle"
podman run --rm --security-opt label=disable -v "$out:/arbeit" -e VERSION="$version" \
	docker.io/library/archlinux:base-devel sh -euc '
	pacman -Syu --noconfirm --needed rustup clang cmake desktop-file-utils >/dev/null
	useradd -M -d /arbeit bau
	# Im Container ohne root gehört der Ordner root; das ist der eigene Benutzer
	cp /arbeit/quelle/packaging/PKGBUILD /arbeit/PKGBUILD
	chown -R bau /arbeit
	trap "chown -R root:root /arbeit" EXIT
	cd /arbeit
	als_bau() { runuser -u bau -- env HOME=/arbeit CARGO_HOME=/arbeit/cargo RUSTUP_HOME=/arbeit/rustup VERSION="$VERSION" "$@"; }
	als_bau rustup -q toolchain install stable --profile minimal
	als_bau rustup -q default stable
	als_bau makepkg -f --nodeps
'
ls "$out"/stralar-studio-"$version"-*.pkg.tar.zst

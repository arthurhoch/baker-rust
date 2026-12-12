# Maintainer: Arthur Hoch <arthur.j.h96@gmail.com>
pkgname=baker-rust
pkgver=0.1.0
pkgrel=0
pkgdesc="Rust implementation of BakerCM"
url="https://github.com/arthurhoch/baker-rust"
arch="x86_64 aarch64"
license="BSD-3-Clause"
makedepends="cargo"
source="$pkgname-$pkgver.tar.gz"
builddir="$srcdir"

prepare() {
	default_prepare
	cargo fetch --locked
}

build() {
	cargo build --release --frozen
}

check() {
	cargo test --release --frozen --all-targets
}

package() {
	install -Dm755 target/release/baker-rust "$pkgdir/usr/bin/baker-rust"
	install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
	install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}

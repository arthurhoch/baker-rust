#!/bin/sh
# Run in Alpine as root from a clean checkout. Build in an isolated directory.
set -eu
apk add --no-cache alpine-sdk cargo doas openssl
if ! id builder >/dev/null 2>&1; then
    adduser -D builder
    addgroup builder abuild
fi
key=/home/builder/.abuild/packager.rsa
mkdir -p /home/builder/.abuild
if [ -f /signing.rsa ]; then
    install -m600 /signing.rsa "$key"
elif [ ! -f "$key" ]; then
    openssl genrsa -out "$key" 4096
fi
openssl rsa -in "$key" -pubout -out "$key.pub"
chown -R builder:abuild /home/builder/.abuild
install -m644 "$key.pub" /etc/apk/keys/
version=$(sed -n 's/^pkgver=//p' APKBUILD)
dir=$(mktemp -d)
mkdir -p "$dir/baker-rust/baker-rust"
cp APKBUILD "$dir/baker-rust/baker-rust/"
tar -czf "$dir/baker-rust/baker-rust/baker-rust-$version.tar.gz" \
    Cargo.toml Cargo.lock src tests examples README.md LICENSE
chown -R builder:abuild "$dir"
su builder -c "set -e; cd $dir/baker-rust/baker-rust; export PACKAGER_PRIVKEY=$key; abuild checksum; abuild -P /home/builder/packages -r"
echo "Packages in /home/builder/packages/baker-rust/$(apk --print-arch)"

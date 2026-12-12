#!/bin/sh
set -eu
case "$1" in
    alpine) image=alpine:3.25; key=packager ;;
    wolfi) image=cgr.dev/chainguard/wolfi-base; key=melange ;;
    *) exit 1 ;;
esac
version=$2
if [ -n "${3:-}" ]; then
    repo=/packages
    pub="$3/$(uname -m)/$key.rsa.pub"
    set -- -v "$3:/packages:ro"
    if [ "$image" = alpine:3.25 ]; then
        output="$PWD/publish/binaries/$(uname -m)"
        mkdir -p "$output"
        set -- "$@" -v "$output:/export"
    fi
else
    repo="https://arthurhoch.github.io/baker-rust/$1/baker-rust"
    pub="$PWD/root-69263073.rsa.pub"
    set --
fi
docker run --rm "$@" -v "$pub:/etc/apk/keys/$key.rsa.pub:ro" \
    -e REPO="$repo" -e VERSION="$version" "$image" sh -ec '
      apk add --no-cache --repository "$REPO" "baker-rust=$VERSION-r0"
      if command -v python || command -v python3; then
          echo "Expected a Python-free runtime" >&2
          exit 1
      fi
      baker-rust --version
      test "$(baker-rust --version)" = "baker-rust $VERSION"
      cd /tmp
      printf "[demo:template]\ntemplate=test.tpl\n[demo:variables]\nname=world\n" > test.cfg
      echo "hello {{ name }}" > test.tpl
      baker-rust run --path test.cfg
      test "$(cat test)" = "hello world"
      if [ -d /export ]; then cp /usr/bin/baker-rust /export/; fi
    '

#!/bin/sh
set -eu

fail() { printf 'manifest: %s\n' "$*" >&2; exit 1; }

[ $# -eq 2 ] || fail "usage: PORTER_SIGNING_KEY=<pem file> sh scripts/manifest.sh <version> <folder with the release files>"
version="${1#P}"
dir="$2"
key="${PORTER_SIGNING_KEY:-}"
[ -n "$key" ] && [ -f "$key" ] || fail "set PORTER_SIGNING_KEY to the path of Porter's ed25519 private key"
command -v openssl >/dev/null 2>&1 || fail "openssl is required"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

entries=""
for arch in x86_64 aarch64; do
  file="porter-linux-$arch"
  [ -f "$dir/$file" ] || fail "missing $dir/$file"
  sha="$(sha256sum "$dir/$file" | cut -d ' ' -f 1)"
  printf '%s  %s\n' "$sha" "$file" >"$dir/$file.sha256"
  printf 'porter %s %s %s' "$version" "$arch" "$sha" >"$tmp/message"
  openssl pkeyutl -sign -rawin -inkey "$key" -in "$tmp/message" -out "$tmp/signature"
  signature="$(od -An -v -tx1 "$tmp/signature" | tr -d ' \n')"
  [ -n "$entries" ] && entries="$entries,"
  entries="$entries\"$arch\":{\"name\":\"$file\",\"sha256\":\"$sha\",\"signature\":\"$signature\"}"
done

printf '{"product":"porter","version":"%s","files":{%s}}\n' "$version" "$entries" >"$dir/latest.json"
printf 'Wrote %s/latest.json for P%s\n' "$dir" "$version"

#!/bin/bash
# Test authority for the private, loopback-only kokoro-check image. Never install it.
# OpenSSL >= 3.4. The publicly known server key is already in the TLS test suite.
set -euo pipefail
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cert() {
    local subject=$1 key=$2 usage=$3 output=$4
    shift 4
    openssl req -new -key "$key" -subj "/CN=$subject" -out "$work/request"
    printf '%b\n' "$usage" >"$work/extensions"
    openssl x509 -req -in "$work/request" -extfile "$work/extensions" \
        -not_before 20200101000000Z -not_after 22000101000000Z "$@" -out "$output"
}
openssl genpkey -quiet -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$work/key"
cert 'Kokoro loopback fixture' "$work/key" 'basicConstraints=critical,CA:TRUE' ca.pem -signkey "$work/key"
cert 'Kokoro test' '../../sumi-tls/tests/certs/server.key' \
    'basicConstraints=CA:FALSE\nsubjectAltName=DNS:page.example,DNS:other.example,DNS:html.duckduckgo.com' \
    server.pem -CA ca.pem -CAkey "$work/key"

#!/bin/sh
# Her ölçüm beş kez koşar, en kısa süre (ms) yazılır. Başlama süresi dahil değildir.
set -e
cd "$(dirname "$0")"
cargo build --release -q -p hece-komut
rustc -O --edition 2024 -o ../target/kiyas kiyas.rs
en_kisa() {
  sonuc=""
  for _ in 1 2 3 4 5; do sonuc="$sonuc$("$@")
"; done
  printf '%s' "$sonuc" | sort -k2 -n | head -1 | awk '{ printf "%8s (%s)", $2, $1 }'
}
for is in fib elek sozluk; do
  printf '%-7s hece/wasmtime %s\n' "$is" "$(en_kisa ../target/release/hece "$is.hece")"
  printf '%-7s hece/V8       %s\n' "$is" "$(en_kisa node tarayici.ts "$is.hece")"
  printf '%-7s Rust          %s\n' "$is" "$(en_kisa ../target/kiyas "$is")"
  printf '%-7s JavaScript    %s\n' "$is" "$(en_kisa node kiyas.js "$is")"
  printf '%-7s Python        %s\n' "$is" "$(en_kisa python kiyas.py "$is")"
done

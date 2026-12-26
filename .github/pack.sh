#!/usr/bin/env bash
# Builds volund and packs it with its licenses: .github/pack.sh <name> <target>...   With two targets (macOS), both go into one file
set -euo pipefail
name=$1; shift
exe=; [[ $name == windows-* ]] && exe=.exe
out=target/pack/$name
rm -rf "$out" && mkdir -p "$out/licenses" dist

made=()
for target in "$@"; do
  cargo build --release --bin volund --target "$target"
  made+=("target/$target/release/volund$exe")
done
if [ ${#made[@]} -gt 1 ]; then lipo -create "${made[@]}" -output "$out/volund"; else cp "${made[0]}" "$out/volund$exe"; fi

cp LICENSE NOTICE README.md README.ja.md "$out/"
for from in third_party/*/*; do cp "$from" "$out/licenses/$(basename "$(dirname "$from")").txt"; done
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$out/licenses/rust-standard-library.html"
[ "$(find "$out/licenses" -type f | wc -l)" -eq 4 ] || { echo "a license is missing"; ls -la "$out/licenses"; exit 1; }

if [[ $name == linux-* ]]; then # the newest glibc the program asks for
  newest=$(objdump -T "$out/volund" | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tail -1)
  echo "$newest"
  [ "$(printf '%s\nGLIBC_2.28\n' "$newest" | sort -V | tail -1)" = GLIBC_2.28 ] || { echo "needs a newer Linux than promised"; exit 1; }
fi

here=$PWD
cd "$out" # packed without "./" in front, so that one file can be taken out by its name
if [ -n "$exe" ]; then 7z a -bso0 "$here/dist/volund-$name.zip" -- *; else tar czf "$here/dist/volund-$name.tar.gz" -- *; fi
cd "$here"
ls -l "$out" dist

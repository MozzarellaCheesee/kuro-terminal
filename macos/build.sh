#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
swift build -c release --disable-automatic-resolution
app="${1:-$PWD/.build/Kuro.app}"
contents="$app/Contents"
res="$contents/Resources"
mkdir -p "$contents/MacOS" "$res"
cp .build/release/Kuro "$contents/MacOS/Kuro"
cp Info.plist "$contents/"
mkdir -p "$res/Profile"
cp Profile/.zshrc Profile/bashrc Profile/starship.toml Profile/fastfetch.jsonc "$res/Profile/"
python3 avatar.py "$res/Profile/avatar.ansi"
cp ../LICENSE "$res/LICENSE-Kuro"
mkdir -p "$res/Licenses"
for dep in SwiftTerm h swift-argument-parser swift-png; do
  for name in LICENSE LICENSE.txt NOTICE; do
    file=".build/checkouts/$dep/$name"
    if [[ -f "$file" ]]; then cp "$file" "$res/Licenses/$dep-$name"; fi
  done
done
icons=.build/Kuro.iconset
mkdir -p "$icons"
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" ../assets/kuro-icon-256.png --out "$icons/icon_${n}x${n}.png" >/dev/null
  sips -z $((2*n)) $((2*n)) ../assets/kuro-icon-256.png --out "$icons/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$res/Kuro.icns"
swiftc -parse-as-library -application-extension -O -framework FinderSync -Xlinker -e -Xlinker _NSExtensionMain Finder/Finder.swift -o .build/FinderK2
bash Finder/package.sh "$app"

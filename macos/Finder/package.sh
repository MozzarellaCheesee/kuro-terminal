set -e
app="$1"
ext="$app/Contents/PlugIns/KuroFinder.appex"
mkdir -p "$ext/Contents/MacOS"
cp .build/FinderK2 "$ext/Contents/MacOS/KuroFinder"
cat > "$ext/Contents/Info.plist" <<'PL'
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.kirill.KuroTerminal.Finder</string>
<key>CFBundleExecutable</key><string>KuroFinder</string>
<key>CFBundlePackageType</key><string>XPC!</string>
<key>CFBundleName</key><string>Kuro Finder</string>
<key>CFBundleShortVersionString</key><string>0.2.1</string>
<key>CFBundleVersion</key><string>3</string>
<key>NSExtension</key><dict>
<key>NSExtensionPointIdentifier</key><string>com.apple.FinderSync</string>
<key>NSExtensionPrincipalClass</key><string>KuroFinderSync</string>
</dict></dict></plist>
PL
echo '<plist version="1.0"><dict><key>com.apple.security.app-sandbox</key><true/></dict></plist>' > .build/ent.plist
codesign --force -s - --entitlements .build/ent.plist "$ext"
codesign --force -s - "$app"
codesign --verify --deep --strict "$app"

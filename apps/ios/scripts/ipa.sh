#!/bin/bash
# Range l'app compilée par `build.sh iphone` dans un .ipa sans signature, à signer avec son compte Apple (Sideloadly…).
# Un compte gratuit et une signature refaite changent les identifiants : widgets, notifications et montre, qui partagent
# un groupe avec l'app, n'y survivraient pas. L'app part donc seule et garde tout chez elle.
set -euo pipefail
cd "$(dirname "$0")/.."
app=build/derived/Build/Products/Release-iphoneos/Merja.app
[ -d "$app" ] || { echo "Lancez d'abord : bash apps/ios/scripts/build.sh iphone" >&2; exit 1; }
rm -rf build/ipa && mkdir -p build/ipa/Payload
cp -R "$app" build/ipa/Payload/
app=build/ipa/Payload/Merja.app
rm -rf "$app/PlugIns" "$app/Extensions" "$app/Watch"
/usr/libexec/PlistBuddy -c "Set :MerjaGroup ''" "$app/Info.plist"
[ -z "$(/usr/libexec/PlistBuddy -c "Print :MerjaGroup" "$app/Info.plist")" ] || { echo "Le groupe est resté dans l'app" >&2; exit 1; }
(cd build/ipa && zip -qry Merja.ipa Payload)
ls -lh build/ipa/Merja.ipa

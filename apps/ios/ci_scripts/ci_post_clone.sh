#!/bin/sh
# Lancé par Xcode Cloud après le clonage, jamais ailleurs : une machine jetable, sans personne pour répondre.
set -eu
[ -n "${CI_XCODE_CLOUD:-}" ] || { echo "Ce script ne sert qu'à Xcode Cloud." >&2; exit 1; }
cd "$(dirname "$0")"

# L'équipe Apple n'est pas dans le dépôt : elle vient du compte qui lance la compilation.
printf 'DEVELOPMENT_TEAM = %s\n' "$CI_TEAM_ID" > ../Config/Local.xcconfig

# L'identifiant est celui de la fiche App Store Connect, qui ne peut plus en changer : l'app installée se met à jour sur place.
[ -z "${CI_BUNDLE_ID:-}" ] || printf 'MERJA_BUNDLE_ID = %s\n' "$CI_BUNDLE_ID" >> ../Config/Local.xcconfig

# SwiftTerm génère un fichier avec un petit programme, que Xcode fait approuver d'un clic. Sa version est figée dans
# Package.resolved. La faute de frappe dans le nom du réglage est d'Apple.
defaults write com.apple.dt.Xcode IDESkipPackagePluginFingerprintValidatation -bool YES

# Après un changement de nom du projet, App Store Connect demande encore l'ancien schéma et ne propose pas le nouveau, qu'il n'a
# jamais vu. Celui de l'app répond alors sous le nom demandé, sur cette machine seulement.
schemes=../Merja.xcodeproj/xcshareddata/xcschemes
[ -z "${CI_XCODE_SCHEME:-}" ] || [ -e "$schemes/$CI_XCODE_SCHEME.xcscheme" ] || cp "$schemes/Merja.xcscheme" "$schemes/$CI_XCODE_SCHEME.xcscheme"

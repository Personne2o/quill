#!/bin/sh
# Assemble Plume.app. Usage : macos/creer-app.sh <binaire> <dossier de sortie>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
app="$2/Plume.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cp "$1" "$app/MacOS/plume"
chmod 755 "$app/MacOS/plume"
cp "$here/Info.plist" "$app/Info.plist"
cp "$here/plume.icns" "$app/Resources/plume.icns"

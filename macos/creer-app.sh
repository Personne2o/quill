#!/bin/sh
# Assemble Quill.app. Usage : macos/creer-app.sh <binaire> <dossier de sortie>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
app="$2/Quill.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cp "$1" "$app/MacOS/quill"
chmod 755 "$app/MacOS/quill"
cp "$here/Info.plist" "$app/Info.plist"
cp "$here/quill.icns" "$app/Resources/quill.icns"

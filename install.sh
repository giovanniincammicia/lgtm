#!/bin/sh
# Builds lgtm from source and installs it for the current user:
# the binary in ~/.local/bin, a launcher entry in ~/.local/share/applications.
set -eu
cd "$(dirname "$0")"

pnpm install --frozen-lockfile
pnpm tauri build --no-bundle

bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/128x128/apps"
mkdir -p "$bin" "$apps" "$icons"
install -m 755 target/release/lgtm "$bin/lgtm"
install -m 644 src-tauri/icons/128x128.png "$icons/lgtm.png"

cat > "$apps/lgtm.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=lgtm
Comment=Review pull requests
Exec=$bin/lgtm
Icon=lgtm
Terminal=false
Categories=Development;
StartupWMClass=lgtm
EOF

update-desktop-database "$apps" 2>/dev/null || true
echo "Installed $bin/lgtm and $apps/lgtm.desktop"

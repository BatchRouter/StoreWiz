#!/usr/bin/env bash
# Runs install.sh against the files of this build, in a home folder of its own.
#   bash packaging/test-install.sh <version> <folder with the files> <archive>
# The network is used only to get ExeWiz.
set -euo pipefail
version=$1 files=$(cd -- "$2" && pwd) archive=$3
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
real_curl=$(command -v curl)
# A space and a sign that need care in a menu entry.
home="$stage/my \$home"
mkdir -p "$stage/web" "$stage/bin" "$home"
cp "$files/$archive" "$stage/web/"
sum() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
(cd "$stage/web" && sum "$archive" > SHA256SUMS)

# Gives install.sh this build's files. Everything else goes to the real curl.
cat > "$stage/bin/curl" <<SH
#!/bin/sh
last= out= url=
for word do
    if [ "\$last" = -o ]; then out=\$word; fi
    case "\$word" in https://github.com/BatchRouter/StoreWiz/releases/*) url=\$word ;; esac
    last=\$word
done
if [ -z "\$url" ]; then exec '$real_curl' "\$@"; fi
[ "\${url%/*}" = "https://github.com/BatchRouter/StoreWiz/releases/download/v$version" ] || exit 22
cp "$stage/web/\${url##*/}" "\$out"
SH
chmod +x "$stage/bin/curl"
run() { env -u XDG_DATA_HOME HOME="$home" PATH="$stage/bin:/usr/bin:/bin:/usr/sbin:/sbin" sh "$root/install.sh" --version "v$version"; }

run
if [[ "$(uname -s)" == Darwin ]]; then
    program="$home/Applications/StoreWiz.app/Contents/MacOS/storewiz"
    codesign --verify --deep --strict "$home/Applications/StoreWiz.app"
    ewiz="$home/Applications/ExeWiz.app/Contents/MacOS/ewiz"
else
    program="$home/.local/bin/storewiz"
    entry="$home/.local/share/applications/com.batchrouter.StoreWiz.desktop"
    desktop-file-validate "$entry"
    # The menu must read the same path from it.
    [[ "$(/usr/bin/python3 -c '
import sys
from gi.repository import Gio, GLib
command = Gio.DesktopAppInfo.new_from_filename(sys.argv[1]).get_commandline()
print(GLib.shell_parse_argv(command)[1][0])' "$entry")" == "$program" ]]
    ewiz="$home/.local/bin/ewiz"
fi
[[ "$("$program" --version)" == "storewiz $version" ]]
if [[ -e "$ewiz" || "$(uname -sm)" != 'Linux aarch64' ]]; then
    "$ewiz" --version
else
    # ExeWiz 0.5.1 for ARM64 needs a newer Linux than this one. StoreWiz has to say so and leave
    # nothing behind. Remove this branch when a newer ExeWiz is out.
    says=$(HOME="$home" "$program" --get-exewiz 2>&1) && exit 1
    [[ "$says" == *'does not run on this computer'* ]]
fi

# A second run updates in place, and a damaged download changes nothing.
run
echo damaged >> "$stage/web/$archive"
if run; then
    echo 'install.sh accepted a damaged download.' >&2
    exit 1
fi
[[ "$("$program" --version)" == "storewiz $version" ]]
echo 'install.sh passed.'

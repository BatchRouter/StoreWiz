#!/usr/bin/env bash
# BuildWiz runs this after install.sh, with the installed program and the home folder of the test.
# StoreWiz installs apps with ExeWiz, so install.sh gets that too.
set -euo pipefail
program=$1 home=$2
if [[ "$(uname -s)" == Darwin ]]; then
    ewiz="$home/Applications/ExeWiz.app/Contents/MacOS/ewiz"
else
    ewiz="$home/.local/bin/ewiz"
fi
if [[ -e "$ewiz" || "$(uname -sm)" != 'Linux aarch64' ]]; then
    "$ewiz" --version
else
    # ExeWiz 0.5.1 for ARM64 needs a newer Linux than this one. StoreWiz has to say so and leave
    # nothing behind. Remove this branch when a newer ExeWiz is out.
    says=$(HOME="$home" "$program" --get-exewiz 2>&1) && exit 1
    [[ "$says" == *'does not run on this computer'* ]]
fi

#!/usr/bin/env bash
# Checks the Linux files. It installs packages, so run it only on a computer for tests.
#   bash packaging/linux/test.sh <version> <x64|arm64> <folder with the files>
set -euo pipefail
version=$1 arch=$2 files=$(realpath "$3")
root=$(cd -- "$(dirname -- "$0")/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
icon=/usr/share/icons/hicolor/scalable/apps/com.batchrouter.StoreWiz.svg

installed() {
    [[ "$(/usr/bin/storewiz --version)" == "storewiz $version" ]]
    desktop-file-validate /usr/share/applications/com.batchrouter.StoreWiz.desktop
    cmp "$root/assets/storewiz.svg" "$icon"
    test -s /usr/share/doc/storewiz/THIRD-PARTY-NOTICES.txt
}

bash "$root/packaging/linux/test-appimage.sh" "$files/storewiz-linux-$arch.AppImage" storewiz \
    "storewiz $version" '^StoreWiz$'

sudo apt-get install -y --no-install-recommends "$files/storewiz-linux-$arch.deb"
installed
sudo dpkg -r storewiz
test ! -e "$icon"

# Ubuntu does not keep its own libraries in rpm's list.
sudo rpm -i --nodeps "$files/storewiz-linux-$arch.rpm"
installed
sudo rpm -e storewiz
test ! -e "$icon"

bash "$root/packaging/test-install.sh" "$version" "$files" "storewiz-linux-$arch.tar.gz"

#!/usr/bin/env bash
# Makes the Linux files: a portable archive, an AppImage, a DEB and an RPM.
#   bash packaging/linux/package.sh <version> <x64|arm64> <program> <documents> <output folder>
set -euo pipefail
version=$1 arch=$2 program=$(realpath "$3") documents=$(realpath "$4")
mkdir -p "$5"
output=$(realpath "$5")
root=$(cd -- "$(dirname -- "$0")/../.." && pwd)
name=com.batchrouter.StoreWiz
entry=$root/packaging/linux/$name.desktop
case "$arch" in
    x64) deb_arch=amd64 rpm_arch=x86_64 ;;
    arm64) deb_arch=arm64 rpm_arch=aarch64 ;;
    *) echo "Unknown architecture: $arch" >&2; exit 2 ;;
esac
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
[[ "$("$program" --version)" == "storewiz $version" ]]
desktop-file-validate "$entry"
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

kit=$stage/kit
mkdir "$kit"
install -m 755 "$program" "$kit/storewiz"
install -m 644 "$documents"/* "$kit/"
bash "$root/packaging/linux/appimage.sh" "$kit" "$entry" "$root/assets/storewiz.svg" storewiz "$arch" \
    "$version" StoreWiz "$output/storewiz-linux-$arch.AppImage"
# install.sh puts these two in place.
install -m 644 "$entry" "$kit/"
install -m 644 "$root/assets/storewiz.svg" "$kit/$name.svg"
tar -C "$kit" --owner=0 --group=0 --sort=name -czf "$output/storewiz-linux-$arch.tar.gz" .

tree=$stage/tree
install -Dm 755 "$program" "$tree/usr/bin/storewiz"
install -Dm 644 "$entry" "$tree/usr/share/applications/$name.desktop"
install -Dm 644 "$root/assets/storewiz.svg" "$tree/usr/share/icons/hicolor/scalable/apps/$name.svg"
install -d "$tree/usr/share/doc/storewiz"
install -m 644 "$documents"/* "$tree/usr/share/doc/storewiz/"

deb=$stage/deb
cp -a "$tree" "$deb"
ln -s LICENSE "$deb/usr/share/doc/storewiz/copyright"
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: storewiz
Version: $version
Architecture: $deb_arch
Maintainer: BatchRouter <hello@batchrouter.com>
Homepage: https://github.com/BatchRouter/StoreWiz
Section: admin
Priority: optional
Depends: libc6 (>= 2.35), curl, libegl1, libgl1, libwayland-client0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: desktop-file-utils, shared-mime-info, xdg-utils
Description: Find, install and update apps packed as .ewz files
 StoreWiz lists the apps of a library and checks each download before
 ExeWiz installs it for your account.
CONTROL
dpkg-deb --root-owner-group --build "$deb" "$output/storewiz-linux-$arch.deb"

cat > "$stage/storewiz.spec" <<SPEC
%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

Name: storewiz
Version: $version
Release: 1
Summary: Find, install and update apps packed as .ewz files
License: Apache-2.0
Vendor: BatchRouter
URL: https://github.com/BatchRouter/StoreWiz
BuildArch: $rpm_arch
Requires: curl, xdg-utils
Requires: libEGL.so.1()(64bit), libGL.so.1()(64bit), libwayland-client.so.0()(64bit)
Requires: libX11.so.6()(64bit), libX11-xcb.so.1()(64bit), libXcursor.so.1()(64bit), libXi.so.6()(64bit)
Requires: libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit)
Recommends: mesa-dri-drivers

%description
StoreWiz lists the apps of a library and checks each download before ExeWiz
installs it for your account.

%install
mkdir -p "%{buildroot}"
cp -a "$tree/usr" "%{buildroot}/"

%files
%{_bindir}/storewiz
%{_datadir}/applications/$name.desktop
%{_datadir}/icons/hicolor/scalable/apps/$name.svg
%{_datadir}/doc/storewiz
SPEC
rpmbuild --define "_topdir $stage/rpm" -bb "$stage/storewiz.spec"
cp "$stage"/rpm/RPMS/*/storewiz-*.rpm "$output/storewiz-linux-$arch.rpm"

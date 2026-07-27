#!/bin/bash

# Based on original script by Julian Fairfax:
# https://gitlab.com/julianfairfax/scripts/-/blob/main/update-aur-package.sh?ref_type=heads

version="$1"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Version ${version} seems to be a beta or pre-release version, and will not be pushed to AUR - exiting..."
  exit 0
fi

if ! git clone ssh://aur@aur.archlinux.org/flare.git; then
  echo "Failed to clone AUR package repository - exiting..."
  exit 1
fi
cd flare || exit 1

previous_version=$(grep pkgver= ./PKGBUILD | sed 's/pkgver=//')
if [[ "${version}" == "${previous_version}" ]]; then
  echo "Version ${version} has not changed - exiting..."
  exit 1
fi

echo "Updating AUR to version ${version}..."

# update version
sed -i "s/pkgver=.*/pkgver=${version}/" ./PKGBUILD

# new version: reset pkgrel to 0
sed -i "s/pkgrel=.*/pkgrel=0/" ./PKGBUILD

# update shasums
sha256sum="$(curl -s -L "https://gitlab.com/schmiddi-on-mobile/flare/-/archive/${version}/flare-${version}.tar.gz" -o "flare-${version}.tar.gz" && sha256sum "flare-${version}.tar.gz" | sed 's/\ .*//' && rm "flare-${version}.tar.gz")"
previous_sha256sum="$(curl -s -L "https://gitlab.com/schmiddi-on-mobile/flare/-/archive/${previous_version}/flare-${previous_version}.tar.gz" -o "flare-${previous_version}.tar.gz" && sha256sum "flare-${previous_version}.tar.gz" | sed 's/\ .*//' && rm "flare-${previous_version}.tar.gz")"

sed -i "s/${previous_sha256sum}/${sha256sum}/" ./PKGBUILD

# generate .SRCINFO
echo "Generating .SRCINFO..."
makepkg --printsrcinfo >./.SRCINFO

if [ -z "$(git status --porcelain)" ]; then
  echo "Nothing has changed - exiting..."
  exit 1
fi

# make sure the package still builds
echo "Building and installing new version ${version}..."
if ! makepkg --noconfirm -srcCLfi; then
  echo "Failed to build new AUR package version ${version} - exiting..."
  exit 1
fi

# commit and push the new version to AUR
echo "Committing new version ${version}..."
if ! git add ./PKGBUILD ./.SRCINFO; then
  echo "Failed to add changed AUR package files to git - exiting..."
  exit 1
fi
if ! git commit -m "Update to ${version}"; then
  echo "Failed to commit new AUR package version ${version} - exiting..."
  exit 1
fi
git show
echo "Pushing new version ${version} to AUR..."
if ! git push; then
  echo "Failed to push new AUR package version ${version} - exiting..."
  exit 1
fi

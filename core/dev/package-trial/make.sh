#!/bin/sh
# In a container: the packages of the trial, of a few lines each. One installed first (0.1.0), and those an update brings.
set -e
KEY=$(cat /trial/updater.key.pub)
tree() { # <folder> <version>
  mkdir -p "$1/usr/bin" "$1/usr/share/polkit-1/actions" "$1/usr/share/demido-trial"
  # Where /usr/bin/demido is the core in a real package: here it starts this computer's build, told of the development key.
  printf '#!/bin/sh\nDEMIDO_DEV_UPDATE_KEY=%s exec /trial/lib/%s --library-path /trial/lib /demido "$@"\n' "$KEY" "$(cd /trial/lib && ls ld-linux-*)" > "$1/usr/bin/demido"
  chmod 755 "$1/usr/bin/demido"
  cp /trial/studio.demido.desktop.policy "$1/usr/share/polkit-1/actions/"
  echo "$2" > "$1/usr/share/demido-trial/version"
}
if command -v dnf > /dev/null; then
  dnf install -y -q rpm-build > /dev/null
  make() { # <name> <version> <needs>
    tree "/work/$1" "$2"
    { printf 'Name: demido-studio\nVersion: %s\nRelease: 1\nSummary: A trial\nLicense: GPL-3.0-or-later\nBuildArch: noarch\nAutoReqProv: no\n' "$2"
      [ -z "$3" ] || echo "Requires: $3"
      printf '%%description\nA trial.\n%%install\ncp -a /work/%s/. %%{buildroot}/\n%%files\n/usr/bin/demido\n/usr/share/polkit-1/actions/studio.demido.desktop.policy\n/usr/share/demido-trial\n' "$1"; } > "/work/$1.spec"
    rpmbuild -bb --quiet --define "_rpmdir /work/out/$1" "/work/$1.spec"
    cp /work/out/"$1"/noarch/*.rpm "/made/$1.pkg"
  }
else
  make() {
    tree "/work/$1" "$2"; mkdir "/work/$1/DEBIAN"
    { printf 'Package: demido-studio\nVersion: %s\nArchitecture: all\nMaintainer: A trial <trial@example.org>\nDescription: A trial\n' "$2"; [ -z "$3" ] || echo "Depends: $3"; } > "/work/$1/DEBIAN/control"
    dpkg-deb --root-owner-group --build "/work/$1" "/made/$1.pkg" > /dev/null
  }
fi
make first 0.1.0 ""
make next 0.2.0 ""
make old 0.0.9 ""
make needs 0.2.0 figlet

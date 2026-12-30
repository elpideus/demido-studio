#!/bin/sh
# In a container: installs the first package as a person would, starts what asks for the password, and updates.
set -e
# What the system says while it is made ready is only of use when that fails.
exec 3>&1 4>&2 > /tmp/ready.log 2>&1
trap 'cat /tmp/ready.log >&4' EXIT
if command -v dnf > /dev/null; then
  dnf install -y -q polkit dbus-daemon python3 procps-ng > /dev/null
  cp /made/first.pkg /tmp/first.rpm; dnf install -y -q /tmp/first.rpm > /dev/null; admins=wheel
else
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq; apt-get install -y -qq polkitd pkexec dbus python3 > /dev/null 2>&1
  cp /made/first.pkg /tmp/first.deb; apt-get install -y -qq /tmp/first.deb > /dev/null 2>&1; admins=sudo
fi
useradd -m -G "$admins" person; echo person:trial-password | chpasswd
mkdir -p /run/dbus; dbus-daemon --system --fork
for at in /usr/lib/polkit-1/polkitd /usr/libexec/polkitd; do [ -x "$at" ] && { "$at" --no-debug > /tmp/polkitd.log 2>&1 & break; }; done
sleep 2
trap - EXIT
exec python3 -I /trial/ask.py >&3 2>&4

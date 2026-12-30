#!/usr/bin/env bash
# Tries a Linux package on a bare system (DECISIONS R21): a container that holds the system and nothing else, so that what
# the package asks for has to be enough. A runner of GitHub's has hundreds of packages more than a person's computer.
#
#     scripts/try-in-container.sh <image> <deb or rpm> <folder of the files> <version> <platform> <folder for pictures>
#     scripts/try-in-container.sh fedora:45 rpm release 0.1.0 linux-x64 pictures
#
# UPDATES=<folder>: what a rehearsal signed for the trial of an update (scripts/update-trial.mjs), tried too when it is there.
#
# Demido does not run as root, so it is tried as an ordinary person who may use sudo. The container is gone at the end.
set -euo pipefail
[ $# -eq 6 ] || { echo "try-in-container: say the image, deb or rpm, the files' folder, the version, the platform and the pictures' folder" >&2; exit 1; }
image="$1" kind="$2" files="$(cd "$3" && pwd)" version="$4" platform="$5" pictures="$6"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "$kind" in
  deb) ready='apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends nodejs sudo > /dev/null' ;;
  rpm) ready='dnf install -y -q nodejs sudo > /dev/null' ;;
  *) echo "try-in-container: only a deb or an rpm is a package" >&2; exit 1 ;;
esac
# The person inside has another number than the one outside: they may write here all the same.
mkdir -p "$pictures"
updates=(); tried=""
if [ -n "${UPDATES:-}" ] && [ -d "$UPDATES" ]; then updates=(-v "$(cd "$UPDATES" && pwd):/updates:ro"); tried="--updates /updates"; fi
chmod 777 "$pictures"
docker run --rm --init \
  -v "$here/scripts:/demido/scripts:ro" -v "$here/tools:/demido/tools:ro" -v "$files:/files:ro" ${updates[@]+"${updates[@]}"} -v "$(cd "$pictures" && pwd):/pictures" \
  -e GITHUB_ACTIONS="${GITHUB_ACTIONS:-}" "$image" bash -euo pipefail -c "
    $ready
    useradd --create-home person
    echo 'person ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/person
    sudo -u person env HOME=/home/person GITHUB_ACTIONS=\"\$GITHUB_ACTIONS\" node /demido/scripts/try-download.mjs --in /files --version '$version' --platform '$platform' --only '$kind' --bare $tried --pictures /pictures --throw-away-machine"

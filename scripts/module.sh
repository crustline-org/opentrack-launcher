#!/bin/sh
# Downloads the OpenTrack module into FOLDER and stops unless it is exactly the
# one that module.sha256 names.
#
# Usage: scripts/module.sh FOLDER
#
# The source of the module is closed, so its files wait in a draft release that
# only members of the repository see. GH_TOKEN has to be allowed to write to it.
set -eu

folder=$1
sums=$(cd "$(dirname "$0")/.." && pwd)/module.sha256
name=module-$(sha256sum < "$sums" | cut -c1-12)
releases=repos/${GITHUB_REPOSITORY:-crustline-org/opentrack-launcher}/releases

mkdir -p "$folder"
assets=$(gh api "$releases?per_page=100" \
    --jq ".[] | select(.draft and .name == \"$name\") | .assets[] | \"\(.id) \(.name)\"")
while read -r _ file; do
    id=$(printf '%s\n' "$assets" | awk -v file="$file" '$2 == file { print $1; exit }')
    if [ -z "$id" ]; then
        echo "error: no draft release \"$name\" with the file $file" >&2
        exit 1
    fi
    gh api -H "Accept: application/octet-stream" "$releases/assets/$id" > "$folder/$file"
done < "$sums"
cd "$folder"
sha256sum --check --strict "$sums"

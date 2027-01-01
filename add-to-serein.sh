#!/bin/sh
# Adds the editor to a checkout of Serein: ./add-to-serein.sh path/to/Serein
set -eu
commit=5cd370d0c3d175e3d901e0c77ed3ee927c563498
here=$(cd "$(dirname "$0")" && pwd)
cd "${1:?Give the path of your Serein checkout}"
if [ -n "$(git status --porcelain)" ]; then
	echo "This checkout has changes of its own. Commit or remove them first." >&2
	exit 1
fi
git checkout --quiet --detach "$commit"
git apply "$here/serein.patch"
cp -R "$here/src/expanded_editor" crates/ui/src/
echo "Ready. Build it with: cargo run --release --locked"

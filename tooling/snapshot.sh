#!/usr/bin/env bash
# Packs source dumps `builder fetch` cannot get upstream into a release: BNE (Cloudflare),
# the CiNii crawl and static dumps (BNB 2018, Library of Congress 2016, Harvard behind a
# Dataverse guestbook) and the NDL literary books `tooling/ndl.py` filters.
# usage: tooling/snapshot.sh <bne dir> <cinii pages dir> <static dir> <out dir>
set -euo pipefail

[ $# -eq 4 ] || {
  echo "usage: $0 <bne dir> <cinii pages dir> <static dir> <out dir>" >&2
  exit 2
}
bne=$1
cinii=$2
static=$3
out=$4
tag="sources-$(date -u +%Y-%m)"
part=1900M

pack() {
  zstd -19 -T0 -q -c | split -b "$part" -d -a 2 - "$out/$1.zst.part"
}

mkdir -p "$out"
for name in monomodernas recelectronicos persona; do
  pack "bne-$name.mrc" < "$bne/$name-MARC.mrc"
done
cat "$cinii"/*.jsonl.gz | gzip -dc | pack cinii.jsonl
for file in "$static"/BNBLODBooks_201805_nt.zip "$static"/BooksAll.2016.part*.utf8.gz \
  "$static"/ndl.jsonl.gz; do
  ln -f "$file" "$out/"
done
for file in "$static"/*.bib.xml.gz; do
  ln -f "$file" "$out/harvard-$(basename "$file")"
done
(cd "$out" && sha256sum ./*.part* ./*.zip ./*.gz > SHA256SUMS)
ls -lh "$out"

upload=(gh release create "$tag" --latest=false --title "Sources $tag"
  --notes "BNE (CC0), CiNii Books (CC BY 4.0, NII), BNB (CC0), Harvard (CC0), NDL \
(NDL Public Data License 1.0) and Library of Congress (public domain) snapshots for the database workflow."
  "$out"/*)
printf 'Upload command:\n  %s\n' "${upload[*]}"
read -r -p "Upload now? [y/N] " answer
[ "$answer" = y ] && "${upload[@]}"

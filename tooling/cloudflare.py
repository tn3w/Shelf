#!/usr/bin/env python3
"""Download the newest file an index page behind a Cloudflare challenge links to.

cloudflare.py <index url> <file pattern> <directory>: keeps the file when it is there,
else resumes `<name>.part` with a range request and renames it once complete; older
files of the pattern are removed. Needs the cloudflare-skip package and Chrome.
"""

import re
import sys
from pathlib import Path
from urllib.parse import urljoin

import cloudflare_skip
from cloudflare_skip import get

CHUNK_BYTES = 1 << 20
TIMEOUT_SECONDS = 120

cloudflare_skip.sandbox_blocked = True


def newest(page, pattern):
    listing = get(page, timeout=TIMEOUT_SECONDS).text
    names = [found.group(0) for found in re.finditer(pattern, listing)]
    if not names:
        raise SystemExit(f"{page}: no file like {pattern}")
    return max(names)


def expected_size(response, start):
    total = response.headers.get("content-range", "").rpartition("/")[2]
    if total.isdigit():
        return int(total)
    return start + int(response.headers.get("content-length", 0))


def download(url, target):
    partial = target.with_name(target.name + ".part")
    start = partial.stat().st_size if partial.exists() else 0
    headers = {"Range": f"bytes={start}-"} if start else {}
    response = get(url, headers=headers, stream=True, timeout=TIMEOUT_SECONDS)
    if response.status_code not in (200, 206):
        raise SystemExit(f"{url}: HTTP {response.status_code}")
    if response.status_code == 200:
        start = 0
    size = expected_size(response, start)
    with partial.open("ab" if start else "wb") as output:
        for chunk in response.iter_content(CHUNK_BYTES):
            output.write(chunk)
    if partial.stat().st_size != size:
        raise SystemExit(f"{url}: {partial.stat().st_size} of {size} bytes, rerun to resume")
    partial.replace(target)


def main():
    page, pattern, directory = sys.argv[1], sys.argv[2], Path(sys.argv[3])
    name = newest(page, pattern)
    target = directory / name
    if not target.exists():
        directory.mkdir(parents=True, exist_ok=True)
        download(urljoin(page, name), target)
    older = [path for path in directory.iterdir() if re.fullmatch(pattern, path.name)]
    for path in older:
        if path != target:
            path.unlink()
    print(target)


if __name__ == "__main__":
    main()

"""Build Wiktionary dictionaries and add them to voices.json.

python dictionary.py voices.json OUT_FOLDER

Each language comes from its own Wiktionary edition as extracted by Wiktextract
(kaikki.org, CC BY-SA 4.0) and is written as an uncompressed StarDict pair whose index
is sorted the way the app searches it. Upload OUT_FOLDER's files to the release.
"""

import gzip
import hashlib
import html
import json
import sys
import urllib.request
from collections import defaultdict
from pathlib import Path

from manifest import DOWNLOAD, RELEASE

KAIKKI = "https://kaikki.org/dictionary"
LANGUAGES = ["de", "en", "es", "fr", "it", "nl", "pt"]
MAX_SENSES = 8


def source(language):
    if language == "en":
        return f"{KAIKKI}/raw-wiktextract-data.jsonl.gz"
    return f"{KAIKKI}/downloads/{language}/{language}-extract.jsonl.gz"


def entries(language):
    request = urllib.request.Request(source(language), headers={"User-Agent": "Shelf"})
    with urllib.request.urlopen(request, timeout=60) as response:
        for line in gzip.open(response, "rt", encoding="utf-8"):
            entry = json.loads(line)
            if entry.get("lang_code") == language and "word" in entry:
                yield entry


def definition(entry):
    glosses = [
        "; ".join(sense["glosses"])
        for sense in entry.get("senses", [])
        if sense.get("glosses")
    ][:MAX_SENSES]
    if not glosses:
        return None
    title = entry.get("pos_title") or entry.get("pos", "")
    lines = [f"{number}. {html.escape(gloss)}" for number, gloss in enumerate(glosses, 1)]
    return f"<b>{html.escape(title)}</b><br>" + "<br>".join(lines)


def folded(word):
    return bytes(byte + 32 if 65 <= byte <= 90 else byte for byte in word.encode())


def collect(language):
    words = defaultdict(list)
    for entry in entries(language):
        word = entry["word"].strip()
        text = definition(entry)
        if word and "\0" not in word and text and text not in words[word]:
            words[word].append(text)
    merged = defaultdict(list)
    for word in sorted(words):
        merged[folded(word)].append((word, words[word]))
    return merged


def write(language, folder):
    name = f"shelf-dictionary-{language}"
    index = bytearray()
    offset = 0
    with open(folder / f"{name}.dict", "wb") as definitions:
        for key, spellings in sorted(collect(language).items()):
            texts = [text for _, texts in spellings for text in texts]
            body = "<br><br>".join(dict.fromkeys(texts)).encode()
            definitions.write(body)
            index += spellings[0][0].encode() + b"\0"
            index += offset.to_bytes(4, "big") + len(body).to_bytes(4, "big")
            offset += len(body)
    if offset >= 2**32:
        sys.exit(f"{name}: definitions exceed 32-bit offsets")
    (folder / f"{name}.idx").write_bytes(index)
    return [folder / f"{name}.idx", folder / f"{name}.dict"]


def model(language, paths):
    files = [
        {
            "name": path.name,
            "url": f"{DOWNLOAD}/{path.name}",
            "size": path.stat().st_size,
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        }
        for path in paths
    ]
    return {
        "id": f"dictionary-{language}",
        "kind": "dictionary",
        "version": RELEASE.removeprefix("voices-"),
        "licence": "CC-BY-SA-4.0",
        "language": language,
        "attribution": f"Wiktionary ({language}), CC BY-SA 4.0; extracted by Wiktextract "
        "(kaikki.org)",
        "source": source(language),
        "files": files,
    }


def main():
    manifest_path, folder = Path(sys.argv[1]), Path(sys.argv[2])
    folder.mkdir(parents=True, exist_ok=True)
    manifest = json.loads(manifest_path.read_text())
    built = {}
    for language in LANGUAGES:
        built[language] = model(language, write(language, folder))
        size = sum(file["size"] for file in built[language]["files"]) / 1e6
        print(f"dictionary-{language} {size:8.0f} MB")
    kept = [entry for entry in manifest["models"] if entry["kind"] != "dictionary"]
    manifest["models"] = kept + list(built.values())
    manifest_path.write_text(json.dumps(manifest, indent=1) + "\n")


if __name__ == "__main__":
    main()

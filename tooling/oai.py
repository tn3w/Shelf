#!/usr/bin/env python3
"""Harvest the MARCXML records of an OAI-PMH repository into one gzipped file."""

import argparse
import gzip
import re
import time
import urllib.parse
import urllib.request

AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"
RETRIES = 5
METADATA = re.compile(r"<metadata>(.*?)</metadata>", re.S)
MARC = re.compile(r"<(?:marc:)?leader>.*</(?:marc:)?(?:data|control)field>", re.S)
TOKEN = re.compile(r"<resumptionToken[^>]*>([^<]+)</resumptionToken>")
BETWEEN_TAGS = re.compile(r">\s+<")


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(RETRIES):
        try:
            with urllib.request.urlopen(request, timeout=300) as response:
                return response.read().decode("utf-8")
        except OSError:
            time.sleep(30 * (attempt + 1))
    raise RuntimeError(f"OAI page {url} unreachable")


def records(text):
    for metadata in METADATA.findall(text):
        marc = MARC.search(metadata)
        if marc:
            yield "<record>" + BETWEEN_TAGS.sub("><", marc.group()) + "</record>\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("prefix")
    parser.add_argument("output")
    parser.add_argument("--set")
    arguments = parser.parse_args()

    query = {"verb": "ListRecords", "metadataPrefix": arguments.prefix}
    if arguments.set:
        query["set"] = arguments.set
    pages = kept = 0
    with gzip.open(arguments.output, "wt", encoding="utf-8") as output:
        while query:
            text = fetch(arguments.base + "?" + urllib.parse.urlencode(query))
            found = list(records(text))
            output.writelines(found)
            pages, kept = pages + 1, kept + len(found)
            if pages % 100 == 0:
                print(f"{pages} pages, {kept} records", flush=True)
            token = TOKEN.search(text)
            query = token and {"verb": "ListRecords", "resumptionToken": token.group(1)}
    print(f"{kept} records", flush=True)


if __name__ == "__main__":
    main()

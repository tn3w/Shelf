import concurrent.futures
import statistics
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict


def get(url):
    started = time.monotonic()
    request = urllib.request.Request(url, headers={"User-Agent": "Shelf cover bench"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return response.status, len(response.read()), time.monotonic() - started
    except urllib.error.HTTPError as error:
        return error.code, 0, time.monotonic() - started
    except OSError:
        return 0, 0, time.monotonic() - started


def main():
    base, samples, width = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3]
    rows = [line.split("\t") for line in open(samples).read().split("\n") if line]
    urls = [f"{base}/b/{work}/{language}/{width}.avif" for language, work, _ in rows]
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        results = list(pool.map(get, urls))
    groups = defaultdict(list)
    for (language, _, kind), result in zip(rows, results):
        groups[language].append(result)
        groups[kind].append(result)
        groups["all"].append(result)
    print(f"{'group':8} {'found':>9} {'errors':>6} {'kB':>6} {'p50 s':>6} {'p90 s':>6}")
    for name, items in sorted(groups.items()):
        found = [item for item in items if item[0] == 200]
        errors = sum(item[0] not in (200, 404) for item in items)
        size = statistics.mean([item[1] for item in found]) / 1000 if found else 0
        times = sorted(item[2] for item in items)
        p90 = times[int(len(times) * 0.9)]
        print(f"{name:8} {len(found):4}/{len(items):<4} {errors:6} {size:6.1f} "
              f"{statistics.median(times):6.2f} {p90:6.2f}")


main()

# Shelf server

Book pages, JSON API and AVIF covers at `shlf.bid`, behind Cloudflare. The app loads
covers from it when "Fast covers" is on (Android 12+); no API key or token. API docs:
Swagger UI at `/docs`, spec at `/openapi.json` (`openapi.json`).

| Part | Holds |
| --- | --- |
| `src/main.rs` | State, router, image routes, refresh loop, listener |
| `src/library.rs` | Loaded release: unified works, author index, similar books |
| `src/release.rs` | Mirrors the newest `catalogue-*` release into `SHELF_DATA` |
| `src/lab.rs` | Lab export: extended work and author facts |
| `src/pages.rs`, `templates/` | HTML pages (askama) |
| `src/v1.rs` | JSON API |
| `src/http.rs` | Canonical URLs, cache and security headers, ETag, assets |
| `src/images.rs` | Cover fetch, trim, AVIF encode, disk cache |
| `src/gate.rs` | Retired `/api/pow`, answered for old apps |
| `src/docs.rs` | `/docs` (Swagger UI) and `/openapi.json` |
| `../builder` | Readers (segments, ranks, `works.bin`, sidecars), unified search |

## Data

Every 30 min: newest release with `manifest.json` → `SHELF_DATA/next` (segments of every
chain, ranks, `works.bin`, `extras.bin`, `people.bin`; unchanged files hard-linked, new ones
SHA-256 checked) → atomic swap → `SHELF_DATA/catalogue`. Broken download keeps the old
release. Before the first load everything but `/health` answers 503. The sidecars are
optional: without them works stand alone and pages drop extras.

Lab export: `SHELF_LAB` (JSON lines, one fact per line: `kind`, `id`, `field`, `value`,
`detail`, `year`, `language`, `confirmed`, `sources`), read at start and again when its
modification time changes (checked every minute). Junk lines, unknown fields and non-http(s)
sources are skipped; at most 10 facts per field and 200 per work or author. Missing file:
no extended data. Book and author pages show the facts (summary or bio only where the
catalogue has none, series and original title only as gaps) with their sources, JSON-LD
gains award, character, places, audience, translations and person details, and
`/api/v1/works/{id}`, `/api/v1/authors/{id}` add `extended` (facts grouped by field). The
export's hash is part of every ETag.

Ids: works are unified ids (`works.bin`); `/b/{work}` shows one member,
`/b/{work}/{language}` a chosen one. Old ids and aliases answer 301. Authors are segment
author numbers; alias numbers (`works.bin` v2: twin Open Library records, library ids) 301
to one, whose page joins all their books. Series are the unified id of their first
volume, languages two-letter codes.

Language order: a work shows its member in the first catalogue of `LANGUAGES` (English,
German, French, …): search rows (among matching books), author and home lists. Home
picks only books shown in the first language.

Language pages (`/b/{work}/{language}`, `/a/{author}/{language}`,
`/series/{id}/{language}`): titles, author and series names, descriptions, tag labels,
translators and editions come from that catalogue; series, "More by" and similar rows show
their books in it where present and link on in it. Other members fill only gaps
(descriptions of other languages, ids, original title, illustrators); the UI stays
English.

Series: the member's catalogue series (else one its title names, else `LANGUAGES` order),
gaps filled from the other catalogues' series of the work when every shared volume sits
at the same position; a series with gaps only fills holes up to the end of the longest
gap-free one (a catalogue numbering Heroes of Olympus on from Percy Jackson). Volumes shown in the
page language where present. Rows show
`Series #n`, tags add those only other members carry.

## Routes

| Path | Answer |
| --- | --- |
| `/` | Counts, languages, 12 popular books (daily) |
| `/s?q=&p=` | Unified search; ISBN → 303 |
| `/b/{work}[/{language}]` | Book: cover, description, tags, links, translators, illustrators, editors, narrators, other languages, lab facts, series, more by author, similar, editions |
| `/a/{author}[/{language}]?p=` | Author: dates, other names, bio, authority links (Open Library, VIAF, GND, ISNI, LoC, BNE, Wikidata), lab facts, books not in the catalogue, books |
| `/series/{id}[/{language}]?p=`, `/l/{language}?p=` | Series in reading order, language catalogue |
| `/isbn/{isbn}`, `/random` | 303 to a book |
| `/suggest?q=` | Search suggestions as JSON, for the page script |
| `/b/{work}/{language}/{160,320,640}.avif` | Book cover, 2:3: catalogue work id, cover from the loaded release's segments (aliases followed) |
| `/a/{author}/{96,192}.avif` | Open Library author photo, square |
| `/api/v1/…` | `search`, `suggest`, `works`, `works/{id}`, `similar/{id}`, `recommend`, `random`, `authors`, `authors/{id}`, `authors/{id}/works`, `series`, `series/{id}`, `isbn`, `isbn/{isbn}`, `isbn/{isbn}/check`, `languages`, `tags`, `catalogue/{language}` (see `openapi.json`) |

The API is open: no key, `Authorization` is ignored. Cloudflare rate limits it per IP
(429). Errors: `{"error":{"code","message"}}` with `invalid_parameter` 400, `not_found`
404, `rate_limited` 429, `unavailable` 503. JSON leaves out `null` and empty-text fields.
`/api/v1/`, `/openapi.json` and images send `Access-Control-Allow-Origin: *`.

`/api/pow` is retired: `GET` hands out a challenge any counter solves (`d` 0, `k` 1),
`POST` answers `{"t":"open"}` to any body, so apps built with the old proof of work keep
working. No route answers 401 any more, so those apps never ask.

## Caching

No cookie or token in responses, so the URL is the Cloudflare cache key. Pages and JSON
`max-age=600, s-maxage=86400` + ETag; 3xx/4xx `s-maxage=3600`; all with
`stale-while-revalidate=86400, stale-if-error=604800`; images and `/s/` assets
`immutable`; 429, `/api/pow`, `/random`, `/api/v1/random`, `/health`, 5xx `no-store`.
Junk URLs (leading zeros, unknown query keys) 301 to one spelling. CSP
`default-src 'none'`, `nosniff`, `no-referrer` everywhere.

## Running

| Variable | Default | Meaning |
| --- | --- | --- |
| `SHELF_DATA` | `data` | Release mirror and AVIF cache |
| `SHELF_LISTEN` | unset | TCP `host:port`; unset → systemd socket fd 3 |
| `SHELF_LAB` | `SHELF_DATA/lab/extended.jsonl` | Lab export; empty → off |

```bash
cargo test
SHELF_LISTEN=127.0.0.1:8080 target/release/server
```

First start downloads the release (≈ 270 MB, RSS ≈ 1 GB); pages answer in 0.2–36 ms.
Deployment: `deploy/deploy-shelf-books.sh [purge]` in the server repository.

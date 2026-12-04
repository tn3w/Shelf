const AGENT = "Shelf (https://github.com/tn3w/Shelf)";
const BOOK_WIDTHS = [160, 320, 640];
const AUTHOR_WIDTHS = [96, 192];
const SHARDS = 512;
const SYNTHETIC = 1e9;
const MIN_BYTES = 2000;
const HEAD_START = 400;
const SOURCE_TIMEOUT = 6000;
const FOUND = "public, max-age=31536000, immutable";
const MISSING = "public, max-age=604800";
const MARC = {
  cs: "cze", de: "ger", en: "eng", es: "spa", et: "est", fi: "fin", fr: "fre",
  hi: "hin", it: "ita", ja: "jpn", ko: "kor", lv: "lav", pl: "pol", pt: "por",
  ru: "rus", sv: "swe", te: "tel", zh: "chi",
};

const openLibrary = (id) => `https://covers.openlibrary.org/b/id/${id}-L.jpg`;
const isbnCovers = (isbn) => [
  `https://covers.openlibrary.org/b/isbn/${isbn}-L.jpg?default=false`,
  `https://books.google.com/books/content?vid=ISBN${isbn}` +
    "&printsec=frontcover&img=1&zoom=1&fife=w800",
];
const LIBRARIES = {
  d: (key) => `https://portal.dnb.de/opac/mvb/cover?isbn=${key}`,
  e: (key) => `https://www.digar.ee/arhiiv/nlib-digar:${key}?thumb=1`,
  i: (key) => `https://covers.openlibrary.org/b/isbn/${key}-L.jpg?default=false`,
  b: (key) => `https://bookbites-prod-se.covers.bookbites.com/${key}`,
};

const sourceUrls = (cover) =>
  /^\d+$/.test(cover)
    ? [openLibraryUrls(+cover)]
    : [LIBRARIES[cover[0]]?.(cover.slice(1))];

const get = (url, signal, cacheTtl) => fetch(url, {
  headers: { "User-Agent": AGENT },
  signal: AbortSignal.any([signal, AbortSignal.timeout(SOURCE_TIMEOUT)]),
  cf: { cacheTtl, cacheEverything: true },
}).catch(() => null);

async function archived(id, signal) {
  const millions = String(Math.floor(id / 1e6)).padStart(4, "0");
  const hundreds = String(Math.floor(id / 1e4) % 100).padStart(2, "0");
  const old = `olcovers${Math.floor(id / 1e4)}`;
  const [item, zip, file] = id < 8e6
    ? [old, `${old}-L.zip`, `${id}-L.jpg`]
    : [`l_covers_${millions}`, `l_covers_${millions}_${hundreds}.zip`,
      `${String(id).padStart(10, "0")}-L.jpg`];
  const response = await get(`https://archive.org/metadata/${item}`, signal, 86400);
  const { server, dir } = response?.ok ? await response.json() : {};
  if (!server) return null;
  return `https://${server}/view_archive.php?archive=${dir}/${zip}&file=${file}`;
}

const openLibraryUrls = (id) => (signal) => [openLibrary(id), archived(id, signal)];

async function download(url, signal) {
  const source = await url;
  const response = source && await get(source, signal, 2592000);
  const type = response?.headers.get("Content-Type") ?? "";
  if (!response?.ok || !type.startsWith("image/")) return null;
  const bytes = await response.arrayBuffer().catch(() => null);
  return bytes?.byteLength >= MIN_BYTES ? bytes : null;
}

const delay = (duration) => new Promise((resolve) => setTimeout(resolve, duration));

const firstValid = (downloads) => new Promise((resolve) => {
  let pending = downloads.length;
  if (!pending) resolve(null);
  for (const image of downloads) {
    image.then((bytes) => (bytes || !--pending) && resolve(bytes));
  }
});

async function attempt(tier, previous, signal) {
  await Promise.race([delay(HEAD_START), previous]);
  if (signal.aborted) return null;
  const urls = tier.flatMap((entry) =>
    typeof entry === "function" ? entry(signal) : [entry]);
  const unique = [...new Set(urls.filter(Boolean))];
  return firstValid(unique.map((url) => download(url, signal)));
}

async function first(tiers) {
  const controller = new AbortController();
  const started = [];
  for (const tier of tiers.filter((tier) => tier?.length)) {
    const previous = started.at(-1) ?? null;
    started.push(attempt(tier, previous, controller.signal));
  }
  for (const tier of started) {
    const found = await tier;
    if (!found) continue;
    controller.abort();
    return found;
  }
  return null;
}

async function lookup(env, work, language) {
  if (!MARC[language] || !env.ASSETS) return null;
  const url = `https://data/${language}/${work % SHARDS}.tsv`;
  const response = await env.ASSETS.fetch(url);
  if (!response.ok) return null;
  const text = "\n" + (await response.text());
  const start = text.indexOf(`\n${work}\t`);
  if (start < 0) return null;
  const line = text.slice(start + 1, text.indexOf("\n", start + 1));
  const [, cover, isbns] = line.split("\t");
  return { cover, isbns: isbns ? isbns.split(",") : [] };
}

async function editionCandidates(work, language) {
  if (work >= SYNTHETIC) return [];
  const url = `https://openlibrary.org/works/OL${work}W/editions.json?limit=200`;
  const response = await get(url, AbortSignal.timeout(SOURCE_TIMEOUT), 86400);
  const entries = response?.ok ? (await response.json()).entries ?? [] : [];
  const key = `/languages/${MARC[language]}`;
  const local = entries.filter((edition) =>
    edition.languages?.some((entry) => entry.key === key));
  const others = entries.filter((edition) => !local.includes(edition));
  const covers = (list) => list.flatMap((edition) => edition.covers ?? [])
    .filter((id) => id > 0).slice(0, 4).map(openLibraryUrls);
  const isbns = (list) => list.flatMap((edition) => edition.isbn_13 ?? [])
    .slice(0, 2).flatMap(isbnCovers);
  return [
    covers(local),
    [`https://covers.openlibrary.org/w/olid/OL${work}W-L.jpg?default=false`],
    [...isbns(local), ...covers(others)],
    isbns(others),
  ];
}

async function bookCover(env, work, language) {
  const known = await lookup(env, work, language);
  const editions = known?.cover ? null : editionCandidates(work, language);
  const byIsbn = known?.isbns.flatMap(isbnCovers);
  const found = await first([known?.cover && sourceUrls(known.cover), byIsbn]);
  return found ?? first(await (editions ?? editionCandidates(work, language)));
}

const authorPhoto = (author) =>
  first([[`https://covers.openlibrary.org/a/olid/OL${author}A-L.jpg?default=false`]]);

function route(env, url) {
  const book = url.pathname.match(/^(\/b\/\d+\/[a-z]{2}\/)(\d+)\.avif$/);
  const author = url.pathname.match(/^(\/a\/\d+\/)(\d+)\.avif$/);
  const [match, widths] = book ? [book, BOOK_WIDTHS] : [author, AUTHOR_WIDTHS];
  if (!match || !widths.includes(+match[2])) return null;
  const [, number, language] = match[1].split("/").filter(Boolean);
  const source = book
    ? () => bookCover(env, +number, language)
    : () => authorPhoto(+number);
  const sizes = widths.map((width) => ({
    width,
    url: `${url.origin}${match[1]}${width}.avif`,
  }));
  return { width: +match[2], sizes, source };
}

async function avif(env, bytes, width) {
  const image = await env.IMAGES.input(new Response(bytes).body)
    .transform({ width, fit: "scale-down" })
    .output({ format: "image/avif", quality: 55 });
  return new Response(image.response().body, {
    headers: { "Content-Type": "image/avif", "Cache-Control": FOUND },
  });
}

async function render(env, context, target) {
  const bytes = await target.source();
  const store = async ({ width, url }) => {
    const response = bytes
      ? await avif(env, bytes, width)
      : new Response(null, { status: 404, headers: { "Cache-Control": MISSING } });
    context.waitUntil(caches.default.put(url, response.clone()));
    return response;
  };
  const others = target.sizes.filter(({ width }) => width !== target.width);
  context.waitUntil(Promise.all(others.map(store)));
  return store(target.sizes.find(({ width }) => width === target.width));
}

export default {
  async fetch(request, env, context) {
    if (request.method !== "GET") return new Response(null, { status: 405 });
    const url = new URL(request.url);
    const target = route(env, url);
    if (!target) return new Response(null, { status: 404 });
    const key = url.origin + url.pathname;
    const cached = await caches.default.match(key);
    return cached ?? render(env, context, target);
  },
};

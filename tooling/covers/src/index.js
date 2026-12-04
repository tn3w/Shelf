const AGENT = "Shelf (https://github.com/tn3w/Shelf)";
const BOOK_WIDTHS = [160, 320, 640];
const AUTHOR_WIDTHS = [96, 192];
const SHARDS = 512;
const SYNTHETIC = 1e9;
const MIN_BYTES = 2000;
const MIN_AVIF_BYTES = 700;
const HEADER_BYTES = 1800;
const HEAD_START = 400;
const SOURCE_TIMEOUT = 6000;
const FOUND = "public, max-age=31536000, immutable";
const MISSING = "public, max-age=604800";
const PLACEHOLDERS = new Set([
  "8bf2a9cd37b94da1ed83f086f43a738f1f019deb65cf985e3e0e3c67c1cccfdf",
  "bb49df40d81c350fec267825e160f2c535df58a90e2196e6576095983e5aa36d",
  "a9af512c1e52ed9cafd06b8f212bf13940976703ee3a38573df558e28ce31a21",
  "e3f8c414b288cbdf4e6d1e00eb6d3826157d10a5b5628b9318f726ea490eca12",
  "9a7d8d19a70d6b6011b74850b98f18228e8a97bfb673e0268fa2ab8ce54f1690",
  "b5ef1d4bff2d0f057b6b8239c03c08bfe44206c7f5ae92fe05864f22ad3eb7b9",
  "f84e75694fef8121d7fed94ab7f1a92751e48188e512d66207498f6825fc9408",
  "5acac714aa0a2e0fe540b28d371d10248a0f3e1ddd466a92233be75f3cc7047f",
  "064f59cc5c082ad3c25499d4428076fa0ebb38810015ecacd6135b99573e96c7",
]);
const MARC = {
  cs: "cze", de: "ger", en: "eng", es: "spa", et: "est", fi: "fin", fr: "fre",
  hi: "hin", it: "ita", ja: "jpn", ko: "kor", lv: "lav", pl: "pol", pt: "por",
  ru: "rus", sv: "swe", te: "tel", zh: "chi",
};

function archived(id) {
  const millions = String(Math.floor(id / 1e6)).padStart(4, "0");
  const hundreds = String(Math.floor(id / 1e4) % 100).padStart(2, "0");
  const old = `olcovers${Math.floor(id / 1e4)}`;
  const path = id < 8e6
    ? `${old}/${old}-L.zip/${id}-L.jpg`
    : `l_covers_${millions}/l_covers_${millions}_${hundreds}.zip/` +
      `${String(id).padStart(10, "0")}-L.jpg`;
  return `https://archive.org/download/${path}`;
}

const openLibrary = (id) =>
  [`https://covers.openlibrary.org/b/id/${id}-L.jpg`, archived(id)];

function amazon(isbn) {
  if (!isbn.startsWith("978")) return null;
  const body = isbn.slice(3, 12);
  const sum = [...body].reduce((total, digit, index) => total + (10 - index) * digit, 0);
  const check = (11 - (sum % 11)) % 11;
  const isbn10 = body + (check === 10 ? "X" : check);
  return `https://images-na.ssl-images-amazon.com/images/P/${isbn10}.01.L.jpg`;
}

const isbnCovers = (isbn) => [
  `https://covers.openlibrary.org/b/isbn/${isbn}-L.jpg?default=false`,
  `https://books.google.com/books/content?vid=ISBN${isbn}` +
    "&printsec=frontcover&img=1&zoom=1&fife=w800",
  amazon(isbn),
];

const LIBRARIES = {
  d: (key) => `https://portal.dnb.de/opac/mvb/cover?isbn=${key}`,
  e: (key) => `https://www.digar.ee/arhiiv/nlib-digar:${key}?thumb=1`,
  i: isbnCovers,
  b: (key) => `https://bookbites-prod-se.covers.bookbites.com/${key}`,
};

const catalogueCover = (cover) => /^\d+$/.test(cover)
  ? openLibrary(+cover)
  : [LIBRARIES[cover[0]]?.(cover.slice(1))].flat();

const get = (url, signal, cacheTtl) => fetch(url, {
  headers: { "User-Agent": AGENT },
  signal: AbortSignal.any([signal, AbortSignal.timeout(SOURCE_TIMEOUT)]),
  cf: { cacheTtl, cacheEverything: true },
}).catch(() => null);

async function sha256(bytes) {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return [...digest].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

async function download(url, signal) {
  const response = await get(url, signal, 2592000);
  const type = response?.headers.get("Content-Type") ?? "";
  if (!response?.ok || !type.startsWith("image/")) return null;
  const bytes = await response.arrayBuffer().catch(() => null);
  if (!(bytes?.byteLength >= MIN_BYTES)) return null;
  const hashes = await Promise.all([bytes, bytes.slice(0, HEADER_BYTES)].map(sha256));
  return hashes.some((hash) => PLACEHOLDERS.has(hash)) ? null : bytes;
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
  const urls = [...new Set(tier.filter(Boolean))];
  return firstValid(urls.map((url) => download(url, signal)));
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
    .filter((id) => id > 0).slice(0, 4).flatMap(openLibrary);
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
  const found = await first([known?.cover && catalogueCover(known.cover), byIsbn]);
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
  const size = await env.IMAGES.info(new Response(bytes).body);
  const covering = Math.max(width, Math.round((width * 1.5 * size.width) / size.height));
  const image = await env.IMAGES.input(new Response(bytes).body)
    .transform({ width: Math.min(covering, size.width) })
    .output({ format: "image/avif", quality: width <= 200 ? 62 : 56 });
  const encoded = await image.response().arrayBuffer();
  if (encoded.byteLength < MIN_AVIF_BYTES) return null;
  return new Response(encoded, {
    headers: { "Content-Type": "image/avif", "Cache-Control": FOUND },
  });
}

async function render(env, context, target) {
  const bytes = await target.source();
  const store = async ({ width, url }) => {
    const encoded = bytes && (await avif(env, bytes, width));
    const response = encoded ||
      new Response(null, { status: 404, headers: { "Cache-Control": MISSING } });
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

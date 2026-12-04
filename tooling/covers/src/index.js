const AGENT = "Shelf (https://github.com/tn3w/Shelf)";
const BOOK_WIDTHS = [160, 320, 640];
const AUTHOR_WIDTHS = [96, 192];
const SHARDS = 512;
const SYNTHETIC = 1e9;
const MIN_BYTES = 2000;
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

const sourceUrl = (cover) =>
  /^\d+$/.test(cover) ? openLibrary(cover) : LIBRARIES[cover[0]]?.(cover.slice(1));

async function download(url) {
  const response = await fetch(url, {
    headers: { "User-Agent": AGENT },
    cf: { cacheTtl: 2592000, cacheEverything: true },
  }).catch(() => null);
  const type = response?.headers.get("Content-Type") ?? "";
  if (!response?.ok || !type.startsWith("image/")) return null;
  const bytes = await response.arrayBuffer();
  return bytes.byteLength >= MIN_BYTES ? bytes : null;
}

async function first(groups) {
  for (const group of groups) {
    const urls = [...new Set(group.filter(Boolean))];
    const images = await Promise.all(urls.map(download));
    const found = images.find(Boolean);
    if (found) return found;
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
  const [, cover, isbns] = text.slice(start + 1, text.indexOf("\n", start + 1)).split("\t");
  return { cover, isbns: isbns ? isbns.split(",") : [] };
}

async function editionCandidates(work, language) {
  if (work >= SYNTHETIC) return [];
  const url = `https://openlibrary.org/works/OL${work}W/editions.json?limit=200`;
  const response = await fetch(url, {
    headers: { "User-Agent": AGENT },
    cf: { cacheTtl: 86400, cacheEverything: true },
  }).catch(() => null);
  if (!response?.ok) return [];
  const entries = (await response.json()).entries ?? [];
  const key = `/languages/${MARC[language]}`;
  const local = entries.filter((edition) =>
    edition.languages?.some((entry) => entry.key === key));
  const others = entries.filter((edition) => !local.includes(edition));
  const covers = (list) => list.flatMap((edition) => edition.covers ?? [])
    .filter((id) => id > 0).slice(0, 4).map(openLibrary);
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
  const primary = known?.cover && [sourceUrl(known.cover)];
  const byIsbn = known?.isbns.flatMap(isbnCovers) ?? [];
  const groups = [primary, byIsbn].filter((group) => group?.length);
  return (await first(groups)) ?? first(await editionCandidates(work, language));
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
  const responses = await Promise.all(target.sizes.map(async ({ width, url }) => {
    const response = bytes
      ? await avif(env, bytes, width)
      : new Response(null, { status: 404, headers: { "Cache-Control": MISSING } });
    context.waitUntil(caches.default.put(url, response.clone()));
    return [width, response];
  }));
  return new Map(responses).get(target.width);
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

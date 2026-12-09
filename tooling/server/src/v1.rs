use crate::http::{ApiError, NO_STORE, with_cache};
use crate::images::{Shape, cover_url};
use crate::lab::{self, Fact};
use crate::library::{Choice, Library, Member, isbn_key, language_name};
use crate::pages::{cover_path, hit_member, is_named, moved, photo_path};
use crate::{App, blocking, number};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use builder::reader::{Book, isbn_of};
use builder::search::{Hit, tokenize};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::Arc;

const SITE: &str = "https://shlf.bid";
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 50;
const MAX_PAGE: usize = 50;
const MAX_IDS: usize = 50;
const MAX_SEEDS: usize = 10;
const SUGGEST_WORKS: usize = 6;
const SUGGEST_AUTHORS: usize = 2;
const SIMILAR_LIMIT: usize = 12;
const FILTERED_DEPTH: usize = 500;
const NAME_HITS: usize = 50;
const NAME_LIMIT: usize = 5;
const MAX_NAMES: usize = 20;
const RANK_DAMPING: f64 = 10.0;
const RANDOM_DEPTH: usize = 1000;
const RANDOM_TRIES: usize = 200;
const COVER: u32 = 320;
const PHOTO: u32 = 192;

type Shared = State<Arc<App>>;

fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Serialize)]
struct AuthorRef {
    id: u32,
    name: String,
}

#[derive(Serialize)]
struct WorkSummary {
    id: u32,
    language: String,
    title: String,
    subtitle: String,
    authors: Vec<AuthorRef>,
    #[serde(skip_serializing_if = "is_zero")]
    year: u32,
    cover: Option<String>,
    covers: Option<BTreeMap<u32, String>>,
    url: String,
}

#[derive(Serialize)]
struct Text {
    language: String,
    text: String,
}

#[derive(Serialize)]
struct MemberRef {
    language: String,
    title: String,
    url: String,
}

#[derive(Serialize)]
struct TagRef {
    slug: String,
    label: String,
}

#[derive(Serialize)]
struct SeriesRef {
    id: u32,
    name: String,
    position: usize,
    previous: Option<u32>,
    next: Option<u32>,
}

#[derive(Serialize)]
struct EditionDetail {
    #[serde(skip_serializing_if = "is_zero")]
    year: u32,
    publisher: String,
    isbn: String,
    format: u8,
    #[serde(skip_serializing_if = "is_zero")]
    cover: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    language: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    price: String,
}

#[derive(Serialize)]
struct Stats {
    readers: u32,
    ratings: u32,
    rating: f64,
    editions: u32,
}

#[derive(Serialize)]
struct WorkDetail {
    #[serde(flatten)]
    summary: WorkSummary,
    languages: Vec<MemberRef>,
    description: Option<Text>,
    translated: bool,
    tags: Vec<TagRef>,
    series: Option<SeriesRef>,
    stats: Option<Stats>,
    descriptions: Vec<Text>,
    titles: Vec<Text>,
    original_title: String,
    translators: Vec<String>,
    contributors: Vec<Contributor>,
    identifiers: Vec<String>,
    editions: Vec<EditionDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_published: Option<i32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    original_language: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    settings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    characters: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    awards: Vec<Award>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<LinkRef>,
}

#[derive(Serialize)]
struct Award {
    name: String,
    result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    year: Option<i32>,
}

#[derive(Serialize)]
struct LinkRef {
    label: String,
    url: String,
}

#[derive(Serialize)]
struct Contributor {
    role: String,
    name: String,
}

#[derive(Serialize)]
struct Suggestion {
    kind: &'static str,
    id: u32,
    language: String,
    label: String,
    detail: String,
}

#[derive(Serialize)]
struct SeriesEntry {
    work: u32,
    position: usize,
    #[serde(flatten)]
    summary: WorkSummary,
}

#[derive(Deserialize, Default)]
pub struct Params {
    #[serde(default)]
    q: String,
    page: Option<String>,
    limit: Option<String>,
    language: Option<String>,
    author: Option<String>,
    tag: Option<String>,
    year_from: Option<String>,
    year_to: Option<String>,
    cover: Option<String>,
    sort: Option<String>,
    ids: Option<String>,
    isbns: Option<String>,
}

/// What listed works must match; `None` and `0..=u32::MAX` match everything.
#[derive(Clone)]
struct Filter {
    language: Option<String>,
    author: Option<u32>,
    tag: Option<String>,
    years: (u32, u32),
    cover: Option<bool>,
}

impl Filter {
    fn is_open(&self) -> bool {
        self.language.is_none()
            && self.author.is_none()
            && self.tag.is_none()
            && self.years == (0, u32::MAX)
            && self.cover.is_none()
    }

    fn accepts(&self, library: &Library, member: Member, book: &Book) -> bool {
        let author = |wanted: u32| {
            book.authors.iter().any(|author| library.author_of(author.number) == wanted)
        };
        let tagged = |slug: &str| {
            library.tags(member, book).iter().any(|(known, _)| known == slug)
        };
        let dated = self.years == (0, u32::MAX)
            || book.year > 0 && (self.years.0..=self.years.1).contains(&book.year);
        self.language.as_deref().is_none_or(|code| library.code(member) == code)
            && self.author.is_none_or(author)
            && self.tag.as_deref().is_none_or(tagged)
            && dated
            && self.cover.is_none_or(|wanted| cover_url(book).is_some() == wanted)
    }
}

fn parsed<T: std::str::FromStr>(name: &str, raw: &str) -> Result<T, ApiError> {
    raw.parse().map_err(|_| ApiError::invalid(format!("{name} must be a number")))
}

fn id_of(name: &str, raw: &str) -> Result<u32, ApiError> {
    number(raw).ok_or_else(|| ApiError::invalid(format!("{name} must be a number")))
}

fn bounded(
    name: &str,
    raw: Option<&str>,
    default: usize,
    max: usize,
) -> Result<usize, ApiError> {
    let value = raw.map_or(Ok(default), |raw| parsed(name, raw))?;
    if !(1..=max).contains(&value) {
        return Err(ApiError::invalid(format!("{name} must be 1-{max}")));
    }
    Ok(value)
}

fn paging(params: &Params) -> Result<(usize, usize), ApiError> {
    let page = bounded("page", params.page.as_deref(), 1, MAX_PAGE)?;
    let limit = bounded("limit", params.limit.as_deref(), DEFAULT_LIMIT, MAX_LIMIT)?;
    Ok((page, limit))
}

fn language_of(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    match raw.filter(|code| !code.is_empty()) {
        Some(code) if !builder::LANGUAGES.contains(&code) => {
            Err(ApiError::invalid("language must be a catalogue code like en or de"))
        }
        code => Ok(code.map(str::to_string)),
    }
}

fn year_of(name: &str, raw: Option<&str>, default: u32) -> Result<u32, ApiError> {
    raw.map_or(Ok(default), |raw| id_of(name, raw))
}

fn filter_of(params: &Params) -> Result<Filter, ApiError> {
    let cover = match params.cover.as_deref() {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return Err(ApiError::invalid("cover must be true or false")),
    };
    let author = params.author.as_deref().map(|raw| id_of("author", raw)).transpose()?;
    let years = (
        year_of("year_from", params.year_from.as_deref(), 0)?,
        year_of("year_to", params.year_to.as_deref(), u32::MAX)?,
    );
    Ok(Filter {
        language: language_of(params.language.as_deref())?,
        author,
        tag: params.tag.clone().filter(|tag| !tag.is_empty()),
        years,
        cover,
    })
}

/// Comma separated ids, at most `MAX_IDS`.
fn list_of(name: &str, raw: Option<&str>) -> Result<Vec<String>, ApiError> {
    let items: Vec<String> = raw
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect();
    if !(1..=MAX_IDS).contains(&items.len()) {
        return Err(ApiError::invalid(format!("{name} needs 1-{MAX_IDS} values")));
    }
    Ok(items)
}

fn ids_of(raw: Option<&str>) -> Result<Vec<u32>, ApiError> {
    list_of("ids", raw)?.iter().map(|id| id_of("ids", id)).collect()
}

fn strip(value: Value) -> Value {
    let filled = |value: &Value| !value.is_null() && value.as_str() != Some("");
    match value {
        Value::Object(map) => map
            .into_iter()
            .filter(|(_, value)| filled(value))
            .map(|(key, value)| (key, strip(value)))
            .collect(),
        Value::Array(items) => items.into_iter().map(strip).collect(),
        other => other,
    }
}

fn compact(body: impl Serialize) -> Response {
    Json(serde_json::to_value(body).map(strip).unwrap_or_default()).into_response()
}

fn reply<T: Serialize>(result: Option<Result<T, ApiError>>) -> Response {
    match result {
        Some(Ok(body)) => compact(body),
        Some(Err(error)) => error.into_response(),
        None => ApiError::unavailable().into_response(),
    }
}

fn work_url(id: u32, code: &str) -> String {
    format!("{SITE}/b/{id}/{code}")
}

fn images(
    path: Option<String>,
    shape: Shape,
    width: u32,
) -> Option<BTreeMap<u32, String>> {
    let path = path?;
    let prefix = path.strip_suffix(&format!("{width}.avif"))?;
    let urls =
        shape.widths().iter().map(|&each| (each, format!("{SITE}{prefix}{each}.avif")));
    Some(urls.collect())
}

fn summary(library: &Library, member: Member, book: &Book) -> WorkSummary {
    let id = library.unified_of(member.work);
    let code = library.code(member).to_string();
    let cover = cover_path(book, COVER);
    WorkSummary {
        id,
        url: work_url(id, &code),
        language: code,
        title: book.title.clone(),
        subtitle: book.subtitle.clone(),
        authors: book
            .authors
            .iter()
            .map(|author| AuthorRef { id: author.number, name: author.name.clone() })
            .collect(),
        year: book.year,
        covers: images(cover.clone(), Shape::Book, COVER),
        cover,
    }
}

fn summary_of(library: &Library, member: Member) -> Option<WorkSummary> {
    Some(summary(library, member, &library.book(member)?))
}

fn summaries(library: &Library, members: &[Member]) -> Vec<WorkSummary> {
    members.iter().filter_map(|&member| summary_of(library, member)).collect()
}

/// One page of `items` and whether more follow.
fn page_of<T>(
    items: impl Iterator<Item = T>,
    page: usize,
    limit: usize,
) -> (Vec<T>, bool) {
    let mut shown: Vec<T> = items.skip((page - 1) * limit).take(limit + 1).collect();
    let more = shown.len() > limit;
    shown.truncate(limit);
    (shown, more)
}

fn texts(pairs: &[(String, String)]) -> Vec<Text> {
    let texts = pairs
        .iter()
        .map(|(language, text)| Text { language: language.clone(), text: text.clone() });
    texts.collect()
}

fn series_ref(library: &Library, member: Member) -> Option<SeriesRef> {
    let series = library.series(member)?;
    let index = series.positions.iter().position(|&at| at == series.position);
    let neighbour = |offset: isize| {
        let at = index?.checked_add_signed(offset)?;
        series.members.get(at).map(|other| library.unified_of(other.work))
    };
    Some(SeriesRef {
        id: series.first,
        position: series.position as usize,
        previous: neighbour(-1),
        next: neighbour(1),
        name: series.name,
    })
}

fn awards(facts: &[Fact]) -> Vec<Award> {
    let found = lab::all(facts, "award");
    found
        .map(|fact| Award {
            name: fact.value.clone(),
            result: fact.detail.clone(),
            year: fact.year,
        })
        .collect()
}

fn link_refs(facts: &[Fact]) -> Vec<LinkRef> {
    let found = lab::links(facts).into_iter();
    found.map(|(label, url)| LinkRef { label, url }).collect()
}

fn add_texts(texts: &mut Vec<Text>, facts: &[Fact], field: &str, by_detail: bool) {
    for fact in lab::all(facts, field) {
        let language = if by_detail { &fact.detail } else { &fact.language };
        if !language.is_empty() && !texts.iter().any(|text| text.language == *language) {
            texts.push(Text { language: language.clone(), text: fact.value.clone() });
        }
    }
}

fn add_tags(tags: &mut Vec<TagRef>, facts: &[Fact]) {
    let chips =
        ["tag", "theme", "tone"].into_iter().flat_map(|field| lab::all(facts, field));
    for fact in chips {
        let slug = lab::slugged(&fact.value);
        if !tags.iter().any(|tag| lab::slugged(&tag.slug) == slug) {
            tags.push(TagRef { label: lab::humanize(&slug), slug });
        }
    }
}

fn add_names(names: &mut Vec<String>, facts: &[Fact], field: &str) {
    for fact in lab::all(facts, field) {
        let lower = fact.value.to_lowercase();
        if !names.iter().any(|known| known.to_lowercase().starts_with(&lower)) {
            names.push(fact.value.clone());
        }
    }
}

fn work_detail(
    library: &Library,
    id: u32,
    member: Member,
    facts: &[Fact],
) -> Option<WorkDetail> {
    let book = library.book(member)?;
    let code = library.code(member).to_string();
    let extras = library.work_extras(id, member);
    let description = library.description(member);
    let languages = library.members(id).into_iter().filter_map(|other| {
        let title = library.book(other)?.title;
        let language = library.code(other).to_string();
        Some(MemberRef { url: work_url(id, &language), language, title })
    });
    let tags = library.tags(member, &book).into_iter();
    let mut tags: Vec<TagRef> =
        tags.map(|(slug, label)| TagRef { slug, label }).collect();
    add_tags(&mut tags, facts);
    let mut descriptions = texts(&extras.descriptions);
    add_texts(&mut descriptions, facts, "summary", false);
    let mut titles = texts(&extras.titles);
    add_texts(&mut titles, facts, "title_translation", true);
    let mut translators = extras.translators.clone();
    add_names(&mut translators, facts, "translator");
    let mut contributors: Vec<Contributor> = extras
        .contributors
        .iter()
        .map(|(role, name)| Contributor { role: role.clone(), name: name.clone() })
        .collect();
    for fact in lab::all(facts, "illustrator") {
        if !contributors.iter().any(|known| known.name == fact.value) {
            let role = "illustrator".to_string();
            contributors.push(Contributor { role, name: fact.value.clone() });
        }
    }
    let original_title = match extras.original_title.is_empty() {
        true => lab::first(facts, "original_title").map(|fact| fact.value.clone()),
        false => Some(extras.original_title.clone()),
    };
    let first_published = lab::first(facts, "first_published")
        .and_then(|fact| fact.year)
        .filter(|&year| year != book.year as i32);
    let editions = extras.editions.iter().map(|edition| EditionDetail {
        year: u32::from(edition.year),
        publisher: edition.publisher.clone(),
        isbn: edition.isbn.clone(),
        format: edition.format,
        cover: edition.cover,
        language: edition.language.clone(),
        price: edition.price.clone(),
    });
    let stats =
        library.popularity(member).filter(|found| found.readers > 0).map(|found| Stats {
            readers: found.readers,
            ratings: found.ratings,
            rating: (found.rating * 100.0).round() / 100.0,
            editions: found.editions,
        });
    Some(WorkDetail {
        summary: summary(library, member, &book),
        languages: languages.collect(),
        translated: description.as_ref().is_some_and(|found| found.translated),
        description: description
            .map(|found| Text { language: code.clone(), text: found.text })
            .or_else(|| {
                let text = lab::text_in(facts, "summary", &code)?;
                Some(Text { language: code, text })
            }),
        tags,
        series: series_ref(library, member),
        stats,
        descriptions,
        titles,
        editions: editions.collect(),
        original_title: original_title.unwrap_or_default(),
        translators,
        contributors,
        identifiers: extras.identifiers,
        first_published,
        original_language: lab::first(facts, "original_language")
            .map(|fact| fact.value.clone())
            .unwrap_or_default(),
        settings: lab::values(facts, "setting_place"),
        characters: lab::values(facts, "main_character"),
        awards: awards(facts),
        links: link_refs(facts),
    })
}

fn elsewhere(choice: Choice, path: &str, code: Option<&str>) -> Response {
    let Choice::Moved(to) = choice else {
        return ApiError::not_found("Work").into_response();
    };
    let query = code.map(|code| format!("?language={code}")).unwrap_or_default();
    moved(format!("/api/v1/{path}/{to}{query}"))
}

/// The member of work `id` in language `code`, following one move.
fn resolve(library: &Library, id: u32, code: Option<&str>) -> Option<Member> {
    match library.choose(id, code) {
        Choice::Member(member) => Some(member),
        Choice::Moved(to) => match library.choose(to, code) {
            Choice::Member(member) => Some(member),
            _ => None,
        },
        Choice::Missing => None,
    }
}

fn loaded(found: Option<Response>) -> Response {
    found.unwrap_or_else(|| ApiError::unavailable().into_response())
}

/// The hit's book in language `code`, else the first catalogue language's.
fn pick<'a>(
    library: &Library,
    hit: &'a Hit,
    code: Option<&str>,
) -> Option<(Member, &'a Book)> {
    let Some(code) = code else { return hit_member(library, hit) };
    let book = hit.books.iter().find(|book| book.language == code)?;
    Some((Member { language: library.language(code)?, work: book.work }, book))
}

/// Every book of the catalogue in `code`, else of every catalogue, most popular first.
fn browse<'a>(
    library: &'a Library,
    code: Option<&str>,
) -> impl Iterator<Item = (Member, Book)> + 'a {
    let chosen = code.map(|code| library.language(code));
    let mut seen = HashSet::new();
    let languages = (0..library.catalogues.len())
        .filter(move |&language| chosen.is_none_or(|chosen| chosen == Some(language)));
    languages
        .flat_map(|language| {
            library.pool(language).iter().map(move |&(work, _)| Member { language, work })
        })
        .filter(move |member| seen.insert(member.work))
        .filter_map(|member| Some((member, library.book(member)?)))
}

pub async fn search(State(app): Shared, Query(params): Query<Params>) -> Response {
    let checked = paging(&params).and_then(|paging| Ok((paging, filter_of(&params)?)));
    let ((page, limit), filter) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let query = params.q.trim().to_string();
    let found = blocking(&app, move |library| {
        let wanted = page * limit + 1;
        let depth = if filter.is_open() { wanted } else { wanted.max(FILTERED_DEPTH) };
        let code = filter.language.as_deref();
        let (results, more) = if query.is_empty() {
            let matching = browse(library, code)
                .filter(|(member, book)| filter.accepts(library, *member, book))
                .map(|(member, book)| summary(library, member, &book));
            page_of(matching, page, limit)
        } else {
            let hits = library.search(&query, depth);
            let matching = hits
                .iter()
                .filter_map(|hit| pick(library, hit, code))
                .filter(|(member, book)| filter.accepts(library, *member, book))
                .map(|(member, book)| summary(library, member, book));
            page_of(matching, page, limit)
        };
        Ok(json!({
            "query": query,
            "page": page,
            "limit": limit,
            "more": more,
            "results": results,
        }))
    });
    reply(found.await)
}

pub async fn work(
    State(app): Shared,
    Path(raw): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let checked = id_of("work id", &raw)
        .and_then(|id| Ok((id, language_of(params.language.as_deref())?)));
    let (id, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let lab = app.lab();
    let found = blocking(&app, move |library| {
        let member = match library.choose(id, code.as_deref()) {
            Choice::Member(member) => member,
            other => return elsewhere(other, "works", code.as_deref()),
        };
        match work_detail(library, id, member, lab.work(id)) {
            Some(detail) => compact(detail),
            None => ApiError::not_found("Work").into_response(),
        }
    });
    loaded(found.await)
}

pub async fn works(State(app): Shared, Query(params): Query<Params>) -> Response {
    let checked = ids_of(params.ids.as_deref())
        .and_then(|ids| Ok((ids, language_of(params.language.as_deref())?)));
    let (ids, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let mut missing = Vec::new();
        let mut results = Vec::new();
        for id in ids {
            let member = resolve(library, id, code.as_deref())
                .or_else(|| resolve(library, id, None));
            match member.and_then(|member| summary_of(library, member)) {
                Some(found) => results.push(found),
                None => missing.push(id),
            }
        }
        Ok(json!({ "results": results, "missing": missing }))
    });
    reply(found.await)
}

pub async fn similar(
    State(app): Shared,
    Path(raw): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let limit = bounded("limit", params.limit.as_deref(), SIMILAR_LIMIT, MAX_LIMIT);
    let code = language_of(params.language.as_deref());
    let checked = id_of("work id", &raw).and_then(|id| Ok((id, limit?, code?)));
    let (id, limit, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let member = match library.choose(id, code.as_deref()) {
            Choice::Member(member) => member,
            other => return elsewhere(other, "similar", code.as_deref()),
        };
        let results = summaries(library, &library.similar(member, &[id], limit));
        compact(json!({ "work": id, "results": results }))
    });
    loaded(found.await)
}

/// Similar books of every seed merged by reciprocal rank: books close to several seeds
/// lead, one book per author.
fn recommended(
    library: &Library,
    seeds: &[u32],
    code: Option<&str>,
    limit: usize,
) -> Vec<Member> {
    let mut scores: HashMap<u32, (f64, Member)> = HashMap::new();
    let wanted = code.and_then(|code| library.language(code));
    let unified: Vec<u32> = seeds.iter().map(|&id| library.unified_of(id)).collect();
    for &seed in seeds {
        let Some(member) =
            resolve(library, seed, code).or_else(|| resolve(library, seed, None))
        else {
            continue;
        };
        for (rank, other) in
            library.similar(member, &unified, limit * 3).into_iter().enumerate()
        {
            let id = library.unified_of(other.work);
            let shown = library.display(id, wanted).unwrap_or(other);
            let entry = scores.entry(id).or_insert((0.0, shown));
            entry.0 += 1.0 / (RANK_DAMPING + rank as f64);
        }
    }
    let mut ranked: Vec<(u32, f64, Member)> =
        scores.into_iter().map(|(id, (score, member))| (id, score, member)).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut authors = HashSet::new();
    let fresh = ranked.into_iter().filter(|(_, _, member)| {
        let book = library.book(*member);
        let author = book.and_then(|book| Some(book.authors.first()?.number));
        authors.insert(author.unwrap_or(0))
    });
    fresh.take(limit).map(|(_, _, member)| member).collect()
}

pub async fn recommend(State(app): Shared, Query(params): Query<Params>) -> Response {
    let limit = bounded("limit", params.limit.as_deref(), SIMILAR_LIMIT, MAX_LIMIT);
    let code = language_of(params.language.as_deref());
    let checked = ids_of(params.ids.as_deref()).and_then(|ids| {
        if ids.len() > MAX_SEEDS {
            return Err(ApiError::invalid(format!("ids needs 1-{MAX_SEEDS} values")));
        }
        Ok((ids, limit?, code?))
    });
    let (seeds, limit, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let members = recommended(library, &seeds, code.as_deref(), limit);
        Ok(json!({ "seeds": seeds, "results": summaries(library, &members) }))
    });
    reply(found.await)
}

fn random_member(library: &Library, filter: &Filter, mut seed: u64) -> Option<Member> {
    let hasher = std::hash::RandomState::new();
    let languages: Vec<usize> = match filter.language.as_deref() {
        Some(code) => vec![library.language(code)?],
        None => (0..library.catalogues.len()).collect(),
    };
    for _ in 0..RANDOM_TRIES {
        seed = hasher.hash_one(seed);
        let language = *languages.get(seed as usize % languages.len().max(1))?;
        let pool = library.pool(language);
        let Some((work, _)) =
            pool.get((seed >> 20) as usize % pool.len().clamp(1, RANDOM_DEPTH))
        else {
            continue;
        };
        let member = Member { language, work: *work };
        let book = library.book(member)?;
        if filter.accepts(library, member, &book) {
            return Some(member);
        }
    }
    None
}

pub async fn random(State(app): Shared, Query(params): Query<Params>) -> Response {
    let filter = match filter_of(&params) {
        Ok(filter) => filter,
        Err(error) => return error.into_response(),
    };
    let seed = std::hash::RandomState::new().hash_one(std::time::SystemTime::now());
    let found = blocking(&app, move |library| {
        let member = random_member(library, &filter, seed);
        let found = member.and_then(|member| summary_of(library, member));
        match found {
            Some(found) => with_cache(compact(found), NO_STORE),
            None => ApiError::not_found("Matching work").into_response(),
        }
    });
    loaded(found.await)
}

fn author_body(
    library: &Library,
    id: u32,
    code: Option<&str>,
    facts: &lab::Lab,
) -> Result<Value, ApiError> {
    let wanted = code.and_then(|code| library.language(code));
    let author =
        library.author(id, wanted).ok_or_else(|| ApiError::not_found("Author"))?;
    let works: Vec<u32> =
        author.works.iter().map(|member| library.unified_of(member.work)).collect();
    let person = author.person;
    let stored = library.bio(author.number, &person.bio, code.unwrap_or("en"));
    let photo = photo_path(author.number, PHOTO);
    let facts = facts.author(author.number);
    let pseudonyms = lab::values(facts, "pseudonym");
    let names = lab::aliases(&author.name, &person.names, &pseudonyms);
    let code = code.unwrap_or("en");
    let bio = match stored.text.is_empty() {
        true => lab::text_in(facts, "bio", code).unwrap_or_default(),
        false => stored.text,
    };
    let mut bios = Vec::new();
    add_texts(&mut bios, facts, "bio", false);
    let first = |field: &str| lab::first(facts, field).map(|fact| fact.value.clone());
    let mut body = json!({
        "id": author.number,
        "name": author.name,
        "born": (author.born > 0).then_some(author.born),
        "died": (person.died > 0).then_some(person.died),
        "names": names,
        "bio": bio,
        "translated": stored.translated.then_some(true),
        "identifiers": person.identifiers,
        "url": format!("{SITE}/a/{}", author.number),
        "photos": images(photo.clone(), Shape::Author, PHOTO),
        "photo": photo,
        "works": works,
    });
    let more = json!({
        "birth_date": first("born"),
        "birthplace": first("birthplace"),
        "death_date": first("died"),
        "deathplace": first("deathplace"),
        "nationality": lab::values(facts, "nationality"),
        "occupations": lab::occupations(&lab::values(facts, "occupation")),
        "education": lab::values(facts, "education"),
        "influences": lab::values(facts, "influence"),
        "movements": lab::values(facts, "movement"),
        "awards": awards(facts),
        "bios": bios,
        "links": link_refs(facts),
    });
    let filled = |value: &Value| match value {
        Value::Null => false,
        Value::Array(items) => !items.is_empty(),
        _ => true,
    };
    if let (Value::Object(body), Value::Object(more)) = (&mut body, more) {
        body.extend(more.into_iter().filter(|(_, value)| filled(value)));
    }
    Ok(body)
}

pub async fn author(
    State(app): Shared,
    Path(raw): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let checked = id_of("author id", &raw)
        .and_then(|id| Ok((id, language_of(params.language.as_deref())?)));
    let (id, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let lab = app.lab();
    let found =
        blocking(&app, move |library| author_body(library, id, code.as_deref(), &lab));
    reply(found.await)
}

fn sorted(library: &Library, works: Vec<Member>, sort: &str) -> Vec<(Member, Book)> {
    let mut books: Vec<(Member, Book)> = works
        .into_iter()
        .filter_map(|member| Some((member, library.book(member)?)))
        .collect();
    let year = |book: &Book| if book.year == 0 { u32::MAX } else { book.year };
    match sort {
        "year" => books.sort_by_key(|(_, book)| year(book)),
        "newest" => books.sort_by_key(|(_, book)| std::cmp::Reverse(book.year)),
        "title" => books.sort_by_key(|(_, book)| book.title.to_lowercase()),
        _ => {}
    }
    books
}

pub async fn author_works(
    State(app): Shared,
    Path(raw): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let sort = params.sort.clone().unwrap_or_else(|| "popular".to_string());
    if !["popular", "year", "newest", "title"].contains(&sort.as_str()) {
        let message = "sort must be popular, year, newest or title";
        return ApiError::invalid(message).into_response();
    }
    let checked = id_of("author id", &raw).and_then(|id| {
        Ok((id, paging(&params)?, language_of(params.language.as_deref())?))
    });
    let (id, (page, limit), code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let wanted = code.as_deref().and_then(|code| library.language(code));
        let author =
            library.author(id, wanted).ok_or_else(|| ApiError::not_found("Author"))?;
        let total = author.works.len();
        let books = sorted(library, author.works, &sort);
        let shown = books.iter().map(|(member, book)| summary(library, *member, book));
        let (results, more) = page_of(shown, page, limit);
        Ok(json!({
            "author": author.number,
            "sort": sort,
            "total": total,
            "page": page,
            "limit": limit,
            "more": more,
            "results": results,
        }))
    });
    reply(found.await)
}

fn named_authors(library: &Library, query: &str, limit: usize) -> Vec<Value> {
    let words = tokenize(query);
    let hits = library.search(query, NAME_HITS);
    let mut seen = HashSet::new();
    let credited = hits.iter().flat_map(|hit| &hit.books).flat_map(|book| &book.authors);
    let named = credited.filter(|author| is_named(&words, &author.name));
    let numbers = named.map(|author| library.author_of(author.number));
    let fresh = numbers.filter(|&number| seen.insert(number)).take(limit);
    let found = fresh.filter_map(|number| {
        let author = library.author(number, None)?;
        Some(json!({
            "id": author.number,
            "name": author.name,
            "born": (author.born > 0).then_some(author.born),
            "works": author.works.len(),
            "url": format!("{SITE}/a/{}", author.number),
            "photo": photo_path(author.number, PHOTO),
        }))
    });
    found.collect()
}

pub async fn authors(State(app): Shared, Query(params): Query<Params>) -> Response {
    let limit = match bounded("limit", params.limit.as_deref(), NAME_LIMIT, MAX_NAMES) {
        Ok(limit) => limit,
        Err(error) => return error.into_response(),
    };
    let query = params.q.trim().to_string();
    let found = blocking(&app, move |library| {
        let results = named_authors(library, &query, limit);
        Ok(json!({ "query": query, "results": results }))
    });
    reply(found.await)
}

fn series_body(
    library: &Library,
    id: u32,
    code: Option<&str>,
) -> Result<Value, ApiError> {
    let members = library.members(id);
    let wanted = code.and_then(|code| library.language(code));
    let preferred = members.iter().find(|member| Some(member.language) == wanted);
    let ordered = preferred.into_iter().chain(&members);
    let series = ordered.clone().find_map(|&member| library.series(member));
    let series = series.ok_or_else(|| ApiError::not_found("Series"))?;
    let language = series.members.first().map(|&member| library.code(member).to_string());
    let works =
        series.members.iter().zip(&series.positions).filter_map(|(member, &at)| {
            Some(SeriesEntry {
                work: library.unified_of(member.work),
                position: at as usize,
                summary: summary_of(library, *member)?,
            })
        });
    let link = language.as_ref().map_or(String::new(), |code| format!("/{code}"));
    Ok(json!({
        "id": series.first,
        "name": series.name,
        "language": language,
        "url": format!("{SITE}/series/{}{link}", series.first),
        "works": works.collect::<Vec<_>>(),
    }))
}

pub async fn series(
    State(app): Shared,
    Path(raw): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let checked = id_of("series id", &raw)
        .and_then(|id| Ok((id, language_of(params.language.as_deref())?)));
    let (id, code) = match checked {
        Ok(checked) => checked,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| series_body(library, id, code.as_deref()));
    reply(found.await)
}

pub async fn series_search(State(app): Shared, Query(params): Query<Params>) -> Response {
    let limit = match bounded("limit", params.limit.as_deref(), NAME_LIMIT, MAX_NAMES) {
        Ok(limit) => limit,
        Err(error) => return error.into_response(),
    };
    let query = params.q.trim().to_string();
    let found = blocking(&app, move |library| {
        let hits = library.search(&query, NAME_HITS);
        let mut seen = HashSet::new();
        let found = hits
            .iter()
            .filter_map(|hit| hit_member(library, hit))
            .filter_map(|(member, _)| Some((member, library.series(member)?)))
            .filter(|(_, series)| seen.insert(series.first))
            .take(limit)
            .map(|(member, series)| {
                let code = library.code(member);
                json!({
                    "id": series.first,
                    "name": series.name,
                    "language": code,
                    "volumes": series.members.len(),
                    "url": format!("{SITE}/series/{}/{code}", series.first),
                })
            });
        Ok(json!({ "query": query, "results": found.collect::<Vec<_>>() }))
    });
    reply(found.await)
}

/// ISBN-10 of an ISBN-13 in the 978 range.
fn isbn10(isbn13: &str) -> Option<String> {
    let body = isbn13.strip_prefix("978")?.get(..9)?;
    let digits = body.chars().filter_map(|digit| digit.to_digit(10));
    let sum: u32 = digits.zip((2..=10).rev()).map(|(digit, weight)| digit * weight).sum();
    let check = match (11 - sum % 11) % 11 {
        10 => 'X',
        digit => char::from_digit(digit, 10)?,
    };
    Some(format!("{body}{check}"))
}

fn isbn_body(library: &Library, key: u32) -> Option<Value> {
    let member = library.isbn(key)?;
    let isbn = isbn_of(key);
    Some(json!({
        "isbn10": isbn10(&isbn),
        "isbn": isbn,
        "work": library.unified_of(member.work),
        "language": library.code(member),
        "book": summary_of(library, member),
    }))
}

pub async fn isbn(State(app): Shared, Path(raw): Path<String>) -> Response {
    let Some(key) = isbn_key(&raw) else {
        return ApiError::invalid("not a valid ISBN").into_response();
    };
    let found = blocking(&app, move |library| {
        isbn_body(library, key).ok_or_else(|| ApiError::not_found("ISBN"))
    });
    reply(found.await)
}

pub async fn isbns(State(app): Shared, Query(params): Query<Params>) -> Response {
    let inputs = match list_of("isbns", params.isbns.as_deref()) {
        Ok(inputs) => inputs,
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let (mut results, mut missing, mut invalid) =
            (Vec::new(), Vec::new(), Vec::new());
        for input in inputs {
            match isbn_key(&input) {
                None => invalid.push(input),
                Some(key) => match isbn_body(library, key) {
                    Some(found) => results.push(found),
                    None => missing.push(input),
                },
            }
        }
        Ok(json!({ "results": results, "missing": missing, "invalid": invalid }))
    });
    reply(found.await)
}

pub async fn isbn_check(Path(raw): Path<String>) -> Response {
    let isbn = isbn_key(&raw).map(isbn_of);
    compact(json!({
        "input": raw,
        "valid": isbn.is_some(),
        "isbn10": isbn.as_deref().and_then(isbn10),
        "isbn13": isbn,
    }))
}

fn suggestions(library: &Library, query: &str) -> Vec<Suggestion> {
    let hits = library.search(query, SUGGEST_WORKS);
    let words = tokenize(query);
    let mut authors: Vec<Suggestion> = Vec::new();
    for author in hits.iter().flat_map(|hit| &hit.books).flat_map(|book| &book.authors) {
        let known = authors.iter().any(|known| known.id == author.number);
        if is_named(&words, &author.name) && !known && authors.len() < SUGGEST_AUTHORS {
            authors.push(Suggestion {
                kind: "author",
                id: author.number,
                language: String::new(),
                label: author.name.clone(),
                detail: "Author".to_string(),
            });
        }
    }
    let works = hits.iter().take(SUGGEST_WORKS).filter_map(|hit| {
        let (member, book) = hit_member(library, hit)?;
        let author = book.authors.first().map(|author| author.name.clone());
        let year = (book.year > 0).then(|| book.year.to_string());
        Some(Suggestion {
            kind: "work",
            id: hit.work,
            language: library.code(member).to_string(),
            label: book.title.clone(),
            detail: author.into_iter().chain(year).collect::<Vec<_>>().join(" · "),
        })
    });
    authors.into_iter().chain(works).collect()
}

pub async fn suggest(State(app): Shared, Query(params): Query<Params>) -> Response {
    let query = params.q.trim_start().to_string();
    let found = blocking(&app, move |library| {
        let suggestions = suggestions(library, &query);
        Ok(json!({ "query": query, "suggestions": suggestions }))
    });
    reply(found.await)
}

pub async fn languages(State(app): Shared) -> Response {
    let found = blocking(&app, |library| {
        let mut languages: Vec<Value> = library
            .catalogues
            .iter()
            .map(|catalogue| {
                let code = &catalogue.language;
                json!({
                    "code": code,
                    "name": language_name(code),
                    "works": catalogue.work_count(),
                    "url": format!("{SITE}/l/{code}"),
                })
            })
            .collect();
        languages.sort_by_key(|language| std::cmp::Reverse(language["works"].as_u64()));
        Ok(json!({ "languages": languages }))
    });
    reply(found.await)
}

pub async fn tags(State(app): Shared, Query(params): Query<Params>) -> Response {
    let code = match language_of(params.language.as_deref()) {
        Ok(code) => code.unwrap_or_else(|| "en".to_string()),
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let language =
            library.language(&code).ok_or_else(|| ApiError::not_found("Language"))?;
        let tags = library.tag_list(language).into_iter();
        let tags = tags.map(|(slug, label, kind, works)| {
            json!({ "slug": slug, "label": label, "category": kind, "works": works })
        });
        Ok(json!({ "language": code, "tags": tags.collect::<Vec<_>>() }))
    });
    reply(found.await)
}

pub async fn catalogue(
    State(app): Shared,
    Path(code): Path<String>,
    Query(params): Query<Params>,
) -> Response {
    let checked = paging(&params).and_then(|paging| {
        let code = language_of(Some(&code))?;
        Ok((paging, code, filter_of(&Params { language: None, ..params })?))
    });
    let ((page, limit), code, filter) = match checked {
        Ok((paging, Some(code), filter)) => (paging, code, filter),
        Ok(_) => return ApiError::invalid("language").into_response(),
        Err(error) => return error.into_response(),
    };
    let found = blocking(&app, move |library| {
        let language =
            library.language(&code).ok_or_else(|| ApiError::not_found("Language"))?;
        let matching = library
            .pool(language)
            .iter()
            .map(|&(work, _)| Member { language, work })
            .filter_map(|member| Some((member, library.book(member)?)))
            .filter(|(member, book)| filter.accepts(library, *member, book))
            .map(|(member, book)| summary(library, member, &book));
        let (results, more) = page_of(matching, page, limit);
        Ok(json!({
            "language": code,
            "total": library.catalogues[language].work_count(),
            "page": page,
            "limit": limit,
            "more": more,
            "results": results,
        }))
    });
    reply(found.await)
}

pub async fn fallback() -> ApiError {
    ApiError::not_found("Endpoint")
}

use crate::parse::Raw;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

pub struct Source {
    pub name: &'static str,
    pub property: Option<&'static str>,
    pub url: &'static str,
    pub kind: &'static str,
}

const fn source(
    name: &'static str,
    property: &'static str,
    url: &'static str,
    kind: &'static str,
) -> Source {
    Source { name, property: Some(property), url, kind }
}

pub const SOURCES: &[Source] = &[
    source("Babelio", "P3631", "https://www.babelio.com/livres/wd/{id}", "work"),
    source("Babelio author", "P3630", "https://www.babelio.com/auteur/wd/{id}", "author"),
    source("StoryGraph", "P14959", "https://app.thestorygraph.com/books/{id}", "work"),
    source(
        "StoryGraph author",
        "P12430",
        "https://app.thestorygraph.com/authors/{id}",
        "author",
    ),
    source("Livelib", "P7836", "https://www.livelib.ru/author/{id}", "author"),
    source(
        "SensCritique",
        "P14412",
        "https://www.senscritique.com/contact/wd/{id}",
        "author",
    ),
    source(
        "Bedetheque",
        "P8619",
        "https://www.bedetheque.com/serie-{id}-BD-.html",
        "work",
    ),
    source(
        "Bedetheque author",
        "P5491",
        "https://www.bedetheque.com/auteur-{id}-BD-.html",
        "author",
    ),
    source("Fancyclopedia", "P9307", "https://fancyclopedia.org/{id}", "author"),
    source("Reactor", "P5714", "https://reactormag.com/author/{id}/", "author"),
    source(
        "Fantastic Fiction",
        "P5408",
        "https://www.fantasticfiction.com/{id}/",
        "author",
    ),
    source("Runeberg", "P3154", "https://runeberg.org/authors/{id}.html", "author"),
];

const LANGUAGES: [(&str, &str); 6] = [
    ("Babelio", "fr"),
    ("SensCritique", "fr"),
    ("Bedetheque", "fr"),
    ("Livelib", "ru"),
    ("Runeberg", "sv"),
    ("", "en"),
];

pub fn parse(name: &str, body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let language = language_of(name);
    let mut facts = match name {
        "StoryGraph" => storygraph_book(root),
        "Livelib" => {
            text_of(root, ".author-about__content").map(describe).into_iter().collect()
        }
        "Fancyclopedia" => {
            text_of(root, "#page-content > p").map(describe).into_iter().collect()
        }
        "Runeberg" => runeberg_author(root),
        _ => Vec::new(),
    };
    facts.extend(linked(&document));
    if !facts.iter().any(|fact| fact.field == "description") {
        facts.extend(meta_description(root).map(describe));
    }
    for fact in facts.iter_mut().filter(|fact| fact.field == "description") {
        fact.language = language.to_string();
    }
    facts
}

fn language_of(name: &str) -> &'static str {
    let found = LANGUAGES.iter().find(|(site, _)| name.starts_with(site));
    found.map_or("en", |(_, language)| *language)
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn select<'a>(element: ElementRef<'a>, css: &str) -> Vec<ElementRef<'a>> {
    let selector = Selector::parse(css).expect("valid selector");
    element.select(&selector).collect()
}

fn text_of(root: ElementRef, css: &str) -> Option<String> {
    let joined = |element: ElementRef| element.text().collect::<Vec<_>>().join(" ");
    let found = select(root, css).into_iter().map(joined);
    found.map(|text| clean(&text)).find(|text| text.len() > 40)
}

fn describe(text: String) -> Raw {
    Raw::new("description", &text, "", None)
}

fn meta_description(root: ElementRef) -> Option<String> {
    let css = "meta[property='og:description'], meta[name='description']";
    let found = select(root, css).into_iter().filter_map(|meta| meta.attr("content"));
    found.map(clean).find(|text| text.len() > 40)
}

fn year_in(text: &str) -> Option<i64> {
    text.split(|character: char| !character.is_ascii_digit())
        .find(|part| part.len() == 4)
        .and_then(|part| part.parse().ok())
}

fn name_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(clean(text)),
        Value::Object(_) => value["name"].as_str().map(clean),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

fn list(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        Value::Null => Vec::new(),
        single => vec![single.clone()],
    }
}

fn objects(document: &Html) -> Vec<Value> {
    let selector =
        Selector::parse("script[type='application/ld+json']").expect("selector");
    let scripts =
        document.select(&selector).map(|script| script.text().collect::<String>());
    scripts
        .filter_map(|script| serde_json::from_str::<Value>(&script).ok())
        .flat_map(|value| match value["@graph"].clone() {
            Value::Array(items) => items,
            _ => list(&value),
        })
        .collect()
}

fn linked(document: &Html) -> Vec<Raw> {
    let mut facts = Vec::new();
    for object in objects(document) {
        match object["@type"].as_str().unwrap_or_default() {
            "Book" | "BookSeries" | "CreativeWork" => facts.extend(book(&object)),
            "Person" => facts.extend(person(&object)),
            _ => {}
        }
    }
    facts
}

fn shared(object: &Value) -> Vec<Raw> {
    let mut facts = Vec::new();
    if let Some(text) = object["description"].as_str().map(clean).filter(|t| t.len() > 40)
    {
        facts.push(describe(text));
    }
    for award in list(&object["award"]).iter().filter_map(name_of) {
        facts.push(Raw::new("award", &award, "won", year_in(&award)));
    }
    facts
}

fn book(object: &Value) -> Vec<Raw> {
    let mut facts = shared(object);
    for genre in list(&object["genre"]).iter().filter_map(name_of) {
        facts.push(Raw::new("label", &genre, "genre", None));
    }
    if let Some(pages) = object["numberOfPages"].as_i64().filter(|pages| *pages > 0) {
        facts.push(Raw::new("page_count", &pages.to_string(), "", None));
    }
    let published = object["datePublished"].as_str().and_then(year_in);
    if let Some(year) = published {
        facts.push(Raw::new("first_published", &year.to_string(), "", Some(year)));
    }
    facts
}

fn person(object: &Value) -> Vec<Raw> {
    let mut facts = shared(object);
    for (key, field) in [("birthDate", "born"), ("deathDate", "died")] {
        let Some(date) = object[key].as_str() else { continue };
        let (day, time) = date.split_once('T').unwrap_or((date, ""));
        if !time.is_empty() && !time.starts_with("00:00") {
            continue;
        }
        facts.push(Raw::new(field, day, "", year_in(day)));
    }
    for (key, field) in [("birthPlace", "birthplace"), ("deathPlace", "deathplace")] {
        if let Some(place) = name_of(&object[key]) {
            facts.push(Raw::new(field, &place, "", None));
        }
    }
    for job in list(&object["jobTitle"]).iter().filter_map(name_of) {
        facts.push(Raw::new("occupation", &job, "", None));
    }
    facts
}

fn storygraph_book(root: ElementRef) -> Vec<Raw> {
    let mut facts = Vec::new();
    let line = select(root, "p.text-sm.font-light")
        .into_iter()
        .map(|element| clean(&element.text().collect::<String>()))
        .find(|text| text.contains("pages"))
        .unwrap_or_default();
    if let Some((pages, _)) = line.split_once(" pages") {
        let pages = pages.rsplit(' ').next().unwrap_or(pages);
        facts.push(Raw::new("page_count", pages, "", None));
    }
    if let Some((_, rest)) = line.split_once("first pub ") {
        let year = year_in(rest);
        let value = year.map(|year| year.to_string()).unwrap_or_default();
        facts.push(Raw::new("first_published", &value, "", year));
    }
    for tag in select(root, ".book-page-tag-section span") {
        let kind = match tag.value().attr("class").unwrap_or_default() {
            class if class.contains("pink") => "mood",
            _ => "genre",
        };
        facts.push(Raw::new("label", &tag.text().collect::<String>(), kind, None));
    }
    facts.retain(|fact| !fact.value.is_empty());
    facts
}

fn runeberg_author(root: ElementRef) -> Vec<Raw> {
    let text = clean(&root.text().collect::<String>());
    let Some(line) = runeberg_line(&text) else {
        return Vec::new();
    };
    let parts: Vec<&str> = line.trim().trim_end_matches('.').split(',').collect();
    let jobs = &parts[..parts.len().saturating_sub(1)];
    let jobs = jobs.iter().map(|job| job.trim()).filter(|job| is_occupation(job));
    jobs.map(|job| Raw::new("occupation", job, "", None)).collect()
}

fn runeberg_line(text: &str) -> Option<&str> {
    let markers = ["Project Runeberg has published", "Project Runeberg maintains"];
    let end = markers.iter().filter_map(|marker| text.find(marker)).min()?;
    let head = &text[..end];
    if let Some(rest) = after_life_dates(head) {
        return Some(rest);
    }
    let life = head.rfind(", died ").or(head.rfind(",born "))?;
    let (_, rest) = head[life + 2..].split_once(',')?;
    Some(rest)
}

fn after_life_dates(head: &str) -> Option<&str> {
    let open = head.rfind('(')?;
    let (inside, rest) = head[open + 1..].split_once(')')?;
    let dated = inside.chars().any(|character| character.is_ascii_digit())
        && inside.chars().all(|character| "0123456789–-?. ca".contains(character));
    let rest = rest.trim_start().strip_prefix(',')?;
    dated.then_some(rest)
}

fn is_occupation(text: &str) -> bool {
    let words = text.split_whitespace().count();
    let odd = text.contains(|character: char| "()[];:.".contains(character));
    let numbered = text.contains(|character: char| character.is_ascii_digit());
    (1..=4).contains(&words) && !odd && !numbered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(facts: &[Raw], field: &str, value: &str) -> bool {
        facts.iter().any(|fact| fact.field == field && fact.value == value)
    }

    #[test]
    fn storygraph_reads_pages_year_tags_and_blurb() {
        let body = r#"<p class="text-sm font-light text-darkestGrey">
            <span>234 pages</span><span> • paperback • first pub 1977</span></p>
            <div class="book-page-tag-section"><span class="text-teal-700">feminism</span>
            <span class="text-pink-500">reflective</span></div>
            <div class="blurb-pane"><div class="trix-content">A generated summary that
            must not be kept as a description of the book.</div></div>"#;
        let facts = parse("StoryGraph", body);
        assert!(has(&facts, "page_count", "234"));
        assert!(has(&facts, "first_published", "1977"));
        assert!(facts.iter().any(|f| f.value == "reflective" && f.detail == "mood"));
        assert!(facts.iter().any(|f| f.value == "feminism" && f.detail == "genre"));
        assert!(!facts.iter().any(|fact| fact.field == "description"));
    }

    #[test]
    fn senscritique_reads_person_data_in_french() {
        let body = r#"<script type="application/ld+json">{"@type":"Person",
            "description":"Actrice italienne née le 24 novembre 1973 à Rome (Italie).",
            "birthDate":"1973-11-23T23:00:00.000Z"}</script>"#;
        let facts = parse("SensCritique", body);
        assert!(!facts.iter().any(|fact| fact.field == "born"));
        let bio = facts.iter().find(|fact| fact.field == "description").unwrap();
        assert_eq!(bio.language, "fr");
    }

    #[test]
    fn livelib_reads_the_biography() {
        let body = r#"<section class="author-about"><div class="author-about__content">
            <p><b>Эрнан Диаз</b> - аргентинско-американский писатель, автор романов.</p>
            </div></section><meta name="description" content="ignored promotional text
            that is long enough to count as a description">"#;
        let facts = parse("Livelib", body);
        let bio = facts.iter().find(|fact| fact.field == "description").unwrap();
        assert!(bio.value.starts_with("Эрнан Диаз") && bio.language == "ru");
        assert_eq!(facts.iter().filter(|fact| fact.field == "description").count(), 1);
    }

    #[test]
    fn babelio_falls_back_to_book_data_and_meta() {
        let body = r#"<script type="application/ld+json">{"@graph":[{"@type":"Book",
            "genre":["Fantastique"],"numberOfPages":412,"datePublished":"1965-08-01"}]}
            </script><meta property="og:description" content="Sur la planète Arrakis,
            le jeune Paul Atréides affronte le désert et ses intrigues.">"#;
        let facts = parse("Babelio", body);
        assert!(has(&facts, "label", "Fantastique") && has(&facts, "page_count", "412"));
        assert!(has(&facts, "first_published", "1965"));
        assert!(facts.iter().any(|f| f.field == "description" && f.language == "fr"));
    }

    #[test]
    fn runeberg_reads_occupations() {
        let body = "<b>Poe, Edgar Allan (1809&ndash;1849)</b>,\nwriter, poet, USA.\n\
            <p>Project Runeberg has published the following works</p>";
        let facts = parse("Runeberg", body);
        assert!(has(&facts, "occupation", "writer") && has(&facts, "occupation", "poet"));
        assert!(!has(&facts, "occupation", "USA"));
    }

    #[test]
    fn runeberg_reads_pages_without_a_presentation() {
        let body = "<p>Comments?</p><p>Adolf Hitler,born 1889, died 1945, politician, \
            dictator, Germany</p><p>Project Runeberg maintains a database of Nordic \
            Authors (<a>search</a>), including their names, years of birth and death, \
            profession, nationality, and short presentations.</p>";
        let facts = parse("Runeberg", body);
        let jobs: Vec<&str> = facts
            .iter()
            .filter(|fact| fact.field == "occupation")
            .map(|fact| fact.value.as_str())
            .collect();
        assert_eq!(jobs, ["politician", "dictator"]);
    }

    #[test]
    fn runeberg_ignores_pages_without_a_life_line() {
        let body = "<p>Links: Kansalliskirjasto (catalog, digi, metadata), Hathi Trust, \
            Internet Archive.</p><p>Project Runeberg has published the following \
            works</p>";
        let facts = parse("Runeberg", body);
        assert!(!facts.iter().any(|fact| fact.field == "occupation"));
    }
}


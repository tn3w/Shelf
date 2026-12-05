use crate::parse::Raw;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

pub struct Source {
    pub name: &'static str,
    pub property: Option<&'static str>,
    pub url: &'static str,
    pub kind: &'static str,
}

pub const SOURCES: &[Source] = &[
    Source {
        name: "hardcover",
        property: None,
        url: "https://hardcover.app/books/{title}",
        kind: "work",
    },
    Source {
        name: "lubimyczytac",
        property: Some("P14395"),
        url: "https://lubimyczytac.pl/ksiazka/{id}",
        kind: "work",
    },
    Source {
        name: "sfadb",
        property: Some("P8504"),
        url: "https://www.sfadb.com/{id}",
        kind: "author",
    },
    Source {
        name: "sfe",
        property: Some("P5357"),
        url: "https://sf-encyclopedia.com/entry/{id}",
        kind: "author",
    },
    Source {
        name: "tvtropes",
        property: Some("P6839"),
        url: "https://tvtropes.org/pmwiki/pmwiki.php/{id}",
        kind: "work",
    },
    Source {
        name: "kirkus",
        property: None,
        url: "https://www.kirkusreviews.com/book-reviews/{author}/{title}/",
        kind: "work",
    },
];

pub fn parse(name: &str, body: &str) -> Vec<Raw> {
    match name {
        "hardcover" => hardcover_book(body),
        "lubimyczytac" => lubimyczytac_book(body),
        "sfadb" => sfadb_author(body),
        "sfe" => sfe_author(body),
        "tvtropes" => tvtropes_work(body),
        "kirkus" => kirkus_book(body),
        _ => Vec::new(),
    }
}

fn raw(field: &str, value: &str, detail: &str, year: Option<i64>) -> Raw {
    Raw {
        field: field.to_string(),
        value: value.split_whitespace().collect::<Vec<_>>().join(" "),
        detail: detail.to_string(),
        year,
        language: String::new(),
    }
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).unwrap()
}

fn text(element: ElementRef) -> String {
    element.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn leading_year(value: &str) -> Option<i64> {
    value.get(..4)?.parse().ok()
}

pub fn hardcover_book(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let Some(data) = document.select(&selector("#app[data-page]")).next() else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Value>(data.attr("data-page").unwrap_or(""))
    else {
        return Vec::new();
    };
    let book = &json["props"]["page"];
    let mut facts = Vec::new();

    if let Some(name) = book["featuredSeries"]["series"]["name"].as_str() {
        let number = book["featuredSeries"]["details"].as_str().unwrap_or("");
        facts.push(raw("series", name, number, None));
    }
    if let Some(pages) = book["pages"].as_i64() {
        facts.push(raw("page_count", &pages.to_string(), "", None));
    }
    if let Some(year) = book["releaseYear"].as_i64() {
        facts.push(raw("first_published", &year.to_string(), "", Some(year)));
    }

    for (key, detail) in
        [("genres", "genre"), ("moods", "mood"), ("contentWarnings", "content")]
    {
        for tag in book[key].as_array().into_iter().flatten() {
            if let Some(label) = tag["tag"].as_str() {
                facts.push(raw("label", label, detail, None));
            }
        }
    }

    for character in book["bookCharacters"].as_array().into_iter().flatten() {
        let name = character["character"]["name"].as_str().or(character["name"].as_str());
        if let Some(name) = name {
            facts.push(raw("main_character", name, "", None));
        }
    }
    facts
}

pub fn lubimyczytac_book(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let mut facts = Vec::new();
    let mut original_title = false;

    for term in document.select(&selector("dt")) {
        let Some(value) = term.next_siblings().find_map(ElementRef::wrap) else {
            continue;
        };
        let value = text(value);
        match text(term).trim_end_matches(':') {
            "Tytuł oryginału" => {
                original_title = true;
                facts.push(raw("original_title", &value, "", None));
            }
            "Liczba stron" => facts.push(raw("page_count", &value, "", None)),
            "Tłumacz" => facts.push(raw("translator", &value, "pl", None)),
            "Data 1. wydania" => {
                facts.push(raw("first_published", &value, "", leading_year(&value)))
            }
            _ => {}
        }
    }

    if original_title && let Some(title) = document.select(&selector("h1")).next() {
        facts.push(raw("title_translation", &text(title), "pl", None));
    }

    for link in document.select(&selector("a[href*='/cykl/']")) {
        let label = text(link);
        let (name, number) = label.split_once(" (tom ").unwrap_or((&label, ""));
        facts.push(raw("series", name, number.trim_end_matches(')'), None));
    }
    for link in document.select(&selector("a.book__category")) {
        facts.push(raw("label", &text(link), "genre", None));
    }
    for link in document.select(&selector("a[href*='/ksiazki/t/']")) {
        facts.push(raw("label", &text(link), "theme", None));
    }
    facts
}

pub fn sfadb_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let row = selector("div.dateleftindent, div.titlemid");
    let mut facts = Vec::new();

    for block in document.select(&selector("div.entryblock2")) {
        let Some(award) = block.select(&selector("div.titleleft a")).next() else {
            continue;
        };
        let award = text(award);
        let mut year = None;

        for cell in block.select(&row) {
            if cell.value().classes().any(|class| class == "dateleftindent") {
                year = leading_year(&text(cell));
                continue;
            }
            let status = if text(cell).contains("winner") { "won" } else { "nominated" };
            let value = match cell.select(&selector("b")).next() {
                Some(work) => format!("{award}: {}", text(work)),
                None => award.clone(),
            };
            facts.push(raw("award", &value, status, year));
        }
    }
    facts
}

fn between<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    let end = rest.find([';', '.', '(']).unwrap_or(rest.len());
    let value = rest[..end].trim_end_matches(", and").trim();
    let value = value.split(", and ").next().unwrap_or(value);
    Some(value.trim())
}

pub fn sfe_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let Some(lead) = document
        .select(&selector("p"))
        .map(text)
        .find(|paragraph| paragraph.starts_with('('))
    else {
        return Vec::new();
    };
    let Some((dates, rest)) = lead[1..].split_once(')') else {
        return Vec::new();
    };
    let mut facts = Vec::new();

    let (born, died) = dates.split_once('-').unwrap_or((dates, ""));
    for (field, value) in [("born", born), ("died", died)] {
        if let Some(year) = leading_year(value.trim()) {
            facts.push(raw(field, value.trim(), "", Some(year)));
        }
    }

    let words: Vec<&str> = rest.split_whitespace().collect();
    if let Some(position) =
        words.iter().position(|word| ["author", "writer"].contains(word))
    {
        let nationality = words[..position].join(" ");
        if !nationality.is_empty() {
            facts.push(raw("nationality", &nationality, "", None));
        }
    }

    for (field, marker) in [
        ("birthplace", "born in "),
        ("education", "educated at "),
        ("pseudonym", "under the pseudonym "),
    ] {
        if let Some(value) = between(rest, marker) {
            facts.push(raw(field, value, "", None));
        }
    }
    facts
}

pub fn tvtropes_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let link = selector("a.twikilink[href*='/Main/']");
    let mut facts = Vec::new();

    for item in document.select(&selector("#main-article ul > li")) {
        let Some(trope) = item.select(&link).next() else {
            continue;
        };
        let label = text(trope);
        if !facts.iter().any(|fact: &Raw| fact.value == label) {
            facts.push(raw("label", &label, "theme", None));
        }
    }
    facts
}

pub fn kirkus_book(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let mut facts = Vec::new();

    for script in document.select(&selector("script[type='application/ld+json']")) {
        let Ok(json) = serde_json::from_str::<Value>(&script.text().collect::<String>())
        else {
            continue;
        };
        if json["@type"] != "Book" {
            continue;
        }
        if let Some(genre) = json["genre"].as_str() {
            facts.push(raw("label", genre, "genre", None));
        }
        if let Some(review) =
            json["review"]["reviewBody"].as_str().filter(|r| !r.is_empty())
        {
            let mut description = raw("description", review, "en", None);
            description.language = "en".to_string();
            facts.push(description);
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(facts: &[Raw], field: &str, value: &str, detail: &str) -> bool {
        facts.iter().any(|fact| {
            fact.field == field && fact.value == value && fact.detail == detail
        })
    }

    #[test]
    fn empty_input_yields_nothing() {
        for source in SOURCES {
            assert!(parse(source.name, "").is_empty(), "{}", source.name);
            assert!(parse(source.name, "<html><p>(x</p></html>").is_empty());
        }
    }

    #[test]
    fn hardcover_reads_page_data() {
        let data = r#"{"props":{"page":{"pages":528,"releaseYear":1965,
            "featuredSeries":{"details":"1","series":{"name":"Dune"}},
            "genres":[{"tag":"Science Fiction"}],"moods":[{"tag":"tense"}],
            "contentWarnings":[{"tag":"Violence"}],
            "bookCharacters":[{"character":{"name":"Paul Atreides"}}]}}}"#;
        let body = format!(
            r#"<div id="app" data-page="{}"></div>"#,
            data.replace('"', "&quot;")
        );
        let facts = hardcover_book(&body);

        assert!(has(&facts, "series", "Dune", "1"));
        assert!(has(&facts, "page_count", "528", ""));
        assert!(has(&facts, "first_published", "1965", ""));
        assert!(has(&facts, "label", "Science Fiction", "genre"));
        assert!(has(&facts, "label", "tense", "mood"));
        assert!(has(&facts, "label", "Violence", "content"));
        assert!(has(&facts, "main_character", "Paul Atreides", ""));
    }

    #[test]
    fn lubimyczytac_reads_details() {
        let body = r#"<h1 class="book__title">Diuna</h1>
            <span>Cykl: <a href="/cykl/123/diuna">Diuna (tom 1)</a></span>
            <a class="book__category" href="/kategoria/f">fantasy, science fiction</a>
            <a href="/ksiazki/t/pustynia">pustynia</a>
            <dl><dt> Tytuł oryginału:</dt><dd> Dune </dd>
            <dt> Liczba stron:</dt><dd> 896 </dd>
            <dt> Tłumacz:</dt><dd> Marek Marszał </dd></dl>"#;
        let facts = lubimyczytac_book(body);

        assert!(has(&facts, "original_title", "Dune", ""));
        assert!(has(&facts, "title_translation", "Diuna", "pl"));
        assert!(has(&facts, "page_count", "896", ""));
        assert!(has(&facts, "translator", "Marek Marszał", "pl"));
        assert!(has(&facts, "series", "Diuna", "1"));
        assert!(has(&facts, "label", "fantasy, science fiction", "genre"));
        assert!(has(&facts, "label", "pustynia", "theme"));
    }

    #[test]
    fn sfadb_reads_awards() {
        let body = r#"<div class="entryblock2">
            <div class="titleleft"><a href="Hugo_Awards">Hugo Awards</a></div>
            <div class="dateleftindent"><a href="Hugo_Awards_1966">1966</a>: </div>
            <div class="titlemid"><b>Dune</b> (Chilton) &#0151; novel &#0151;
            <span class="win">winner</span> (tie)</div>
            <div class="dateleftindent"><a href="Hugo_Awards_1956">1956</a>: </div>
            <div class="titlemid">most promising new author nomination</div></div>"#;
        let facts = sfadb_author(body);

        assert!(has(&facts, "award", "Hugo Awards: Dune", "won"));
        assert_eq!(facts[0].year, Some(1966));
        assert!(has(&facts, "award", "Hugo Awards", "nominated"));
        assert_eq!(facts[1].year, Some(1956));
    }

    #[test]
    fn sfe_reads_lead_paragraph() {
        let body = r#"<p>Intro</p><p>(1920-1986) US author born in Tacoma, Washington,
            and educated at the University of Washington, Seattle; he was
            <a href="/entry/herbert_brian">Herbert</a>'s father.</p>"#;
        let facts = sfe_author(body);

        assert!(has(&facts, "born", "1920", ""));
        assert!(has(&facts, "died", "1986", ""));
        assert!(has(&facts, "nationality", "US", ""));
        assert!(has(&facts, "birthplace", "Tacoma, Washington", ""));
        assert!(has(&facts, "education", "the University of Washington, Seattle", ""));
    }

    #[test]
    fn tvtropes_reads_unique_tropes() {
        let body = r#"<div id="main-article"><ul>
            <li><a class="twikilink" href="/Main/ChosenOne">Chosen One</a>: Paul.</li>
            <li><a class="twikilink" href="/Main/DesertPlanet">Desert Planet</a>: x.</li>
            <li><a class="twikilink" href="/Main/ChosenOne">Chosen One</a>: y.</li>
            </ul></div>"#;
        let facts = tvtropes_work(body);

        assert_eq!(facts.len(), 2);
        assert!(has(&facts, "label", "Desert Planet", "theme"));
    }

    #[test]
    fn kirkus_reads_json_ld() {
        let body = r#"<script type="application/ld+json">{"@type":"Book",
            "genre":"Fiction","review":{"reviewBody":"A sweeping epic."}}</script>"#;
        let facts = kirkus_book(body);

        assert!(has(&facts, "label", "Fiction", "genre"));
        assert!(has(&facts, "description", "A sweeping epic.", "en"));
    }
}

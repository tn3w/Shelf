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
        name: "Databáze knih",
        property: Some("P10386"),
        url: "https://www.databazeknih.cz/knihy/dilo-{id}",
        kind: "work",
    },
    Source {
        name: "Databáze knih author",
        property: Some("P10387"),
        url: "https://www.databazeknih.cz/autori/autor-{id}",
        kind: "author",
    },
    Source {
        name: "Catalogo Vegetti",
        property: Some("P2191"),
        url: "https://www.fantascienza.com/catalogo/NILF{id}",
        kind: "work",
    },
    Source {
        name: "Catalogo Vegetti author",
        property: Some("P2191"),
        url: "https://www.fantascienza.com/catalogo/NILF{id}",
        kind: "author",
    },
    Source {
        name: "Literary Encyclopedia",
        property: Some("P11870"),
        url: "https://www.litencyc.com/php/speople.php?rec=true&UID={id}",
        kind: "author",
    },
    Source {
        name: "LovelyBooks",
        property: None,
        url: "https://www.lovelybooks.de/suche/{title}/buecher/",
        kind: "work",
    },
    Source {
        name: "Hebban",
        property: None,
        url: "https://www.hebban.nl/zoeken?q={title}+{author}",
        kind: "work",
    },
    Source {
        name: "Perlentaucher",
        property: None,
        url: "https://www.perlentaucher.de/buch/{author}/{title}.html",
        kind: "work",
    },
    Source {
        name: "Hugo Awards",
        property: None,
        url: "https://www.thehugoawards.org/hugo-history/{id}-hugo-awards/",
        kind: "list",
    },
    Source {
        name: "Booker Prize",
        property: None,
        url: "https://thebookerprizes.com/the-booker-library/prize-years/{id}",
        kind: "list",
    },
    Source {
        name: "Nobel Prize in Literature",
        property: None,
        url: "https://www.nobelprize.org/prizes/lists/all-nobel-prizes-in-literature/",
        kind: "list",
    },
];

pub fn parse(name: &str, body: &str) -> Vec<Raw> {
    match name {
        "Databáze knih" => databazeknih_work(body),
        "Databáze knih author" => databazeknih_author(body),
        "Catalogo Vegetti" => vegetti_work(body),
        "Catalogo Vegetti author" => vegetti_author(body),
        "Literary Encyclopedia" => litencyc_author(body),
        "LovelyBooks" => lovelybooks_work(body),
        "Hebban" => hebban_work(body),
        "Perlentaucher" => perlentaucher_work(body),
        "Hugo Awards" => hugo_list(body),
        "Booker Prize" => booker_list(body),
        "Nobel Prize in Literature" => nobel_list(body),
        _ => Vec::new(),
    }
}

const GERMAN_LANGUAGES: [(&str, &str); 10] = [
    ("Englischen", "en"),
    ("Amerikanischen", "en"),
    ("Französischen", "fr"),
    ("Italienischen", "it"),
    ("Spanischen", "es"),
    ("Russischen", "ru"),
    ("Polnischen", "pl"),
    ("Niederländischen", "nl"),
    ("Schwedischen", "sv"),
    ("Japanischen", "ja"),
];

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text(element: ElementRef) -> String {
    clean(&element.text().collect::<String>())
}

fn select<'a>(element: ElementRef<'a>, css: &str) -> Vec<ElementRef<'a>> {
    let selector = Selector::parse(css).expect("valid selector");
    element.select(&selector).collect()
}

fn texts(element: ElementRef, css: &str) -> Vec<String> {
    select(element, css).into_iter().map(text).filter(|found| !found.is_empty()).collect()
}

fn first(element: ElementRef, css: &str) -> Option<String> {
    texts(element, css).into_iter().next()
}

fn year_in(text: &str) -> Option<i64> {
    text.split(|character: char| !character.is_ascii_digit())
        .rfind(|part| part.len() == 4)
        .and_then(|part| part.parse().ok())
}

fn digits(text: &str) -> String {
    text.chars().take_while(char::is_ascii_digit).collect()
}

fn localized(field: &str, value: &str, language: &str) -> Raw {
    let mut raw = Raw::new(field, value, "", None);
    raw.language = language.to_string();
    raw
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(found) => found.clone(),
        Value::Number(found) => found.to_string(),
        Value::Object(_) => plain(&value["name"]),
        Value::Array(items) => items.first().map(plain).unwrap_or_default(),
        _ => String::new(),
    }
}

fn string(value: &Value, key: &str) -> String {
    plain(&value[key])
}

fn linked_data(document: &Html, kind: &str) -> Option<Value> {
    let scripts =
        texts_raw(document.root_element(), "script[type='application/ld+json']");
    scripts
        .iter()
        .filter_map(|script| serde_json::from_str::<Value>(script).ok())
        .flat_map(|value| match value {
            Value::Array(items) => items,
            single => vec![single],
        })
        .find(|item| item["@type"] == kind)
}

fn texts_raw(element: ElementRef, css: &str) -> Vec<String> {
    select(element, css).into_iter().map(|found| found.text().collect()).collect()
}

fn label_value(label: ElementRef) -> String {
    let following = label.next_sibling().and_then(|node| node.value().as_text().cloned());
    following.map(|found| clean(&found)).unwrap_or_default()
}

fn status_award(award: &str, status: &str) -> String {
    format!("{award} ({status})")
}

pub fn databazeknih_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let mut facts = Vec::new();

    if let Some(title) = first(root, "h1") {
        facts.push(Raw::new("title_translation", &title, "cs", None));
    }

    if let Some(series) = first(root, ".book_detail_serie_info a[href*='/serie/']") {
        let number = first(root, ".book_detail_serie_info span.odright_pet")
            .map(|part| digits(&part))
            .unwrap_or_default();
        facts.push(Raw::new("series", &series, &number, None));
    }

    for genre in texts(root, "a[href^='/zanry/']") {
        facts.push(Raw::new("label", &genre, "genre", None));
    }
    for theme in texts(root, "a[href^='/stitky/']") {
        facts.push(Raw::new("label", &theme, "theme", None));
    }

    if let Some(book) = linked_data(&document, "Book") {
        facts.push(localized("description", &string(&book, "description"), "cs"));
    }

    facts.retain(|fact| !fact.value.is_empty());
    facts
}

pub fn databazeknih_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let Some(person) = linked_data(&document, "Person") else {
        return Vec::new();
    };

    let born = string(&person, "birthDate");
    let died = string(&person, "deathDate");
    let mut facts = vec![
        Raw::new("born", &born, "", year_in(&born)),
        Raw::new("died", &died, "", year_in(&died)),
        Raw::new("birthplace", &string(&person, "birthPlace"), "", None),
        Raw::new("deathplace", &string(&person, "deathPlace"), "", None),
        Raw::new("nationality", &string(&person, "nationality"), "", None),
        Raw::new("occupation", &string(&person, "hasOccupation"), "", None),
        localized("description", &string(&person, "description"), "cs"),
    ];

    facts.retain(|fact| !fact.value.is_empty());
    facts
}

pub fn vegetti_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let Some(title) = first(root, "h1") else {
        return Vec::new();
    };

    let edition_year =
        first(root, ".lista-edizioni-completa li p").and_then(|p| year_in(&p));
    let mut facts = vec![Raw::new("title_translation", &title, "it", edition_year)];

    if let Some(original) = first(root, ".opera-info .titolo-originale") {
        facts.push(Raw::new("original_title", &original, "", None));
    }
    if let Some(year) = first(root, ".opera-info").and_then(|info| year_in(&info)) {
        facts.push(Raw::new("first_published", &year.to_string(), "", Some(year)));
    }

    for genre in texts(root, "div[id^='genere-'] p") {
        let label = genre.trim_start_matches("Genere").trim_start_matches(':');
        facts.push(Raw::new("label", label, "genre", None));
    }

    let mut translators: Vec<String> = Vec::new();
    for line in texts(root, ".lista-edizioni-completa li p") {
        let Some((_, names)) = line.split_once("traduzione:") else {
            continue;
        };
        for name in names.split(',').map(str::trim) {
            if !name.is_empty() && !translators.iter().any(|known| known == name) {
                translators.push(name.to_string());
            }
        }
    }
    for translator in translators {
        facts.push(Raw::new("translator", &translator, "it", None));
    }

    facts
}

pub fn vegetti_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let mut facts = Vec::new();

    for label in select(root, "p.bio span.label") {
        let value = label_value(label);
        let field = match text(label).as_str() {
            "Nazionalità:" => "nationality",
            "nato il" => "born",
            "morto il" => "died",
            _ => continue,
        };
        let year = if field == "nationality" { None } else { year_in(&value) };
        facts.push(Raw::new(field, &value, "", year));
    }

    for work in select(root, "#elenco-opere li[id^='NILF'] h4") {
        if first(work, ".lunghezza").as_deref() != Some("Romanzo") {
            continue;
        }
        let original = first(work, ".titolo-originale");
        let Some(title) = original.or_else(|| first(work, "a")) else {
            continue;
        };
        facts.push(Raw::new("notable_work", &title, "", year_in(&text(work))));
    }

    facts
}

pub fn litencyc_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let mut facts = Vec::new();

    for card in select(root, "#article_metadata .card") {
        let heading = first(card, "h3").unwrap_or_default();
        for item in texts(card, "li") {
            if let Some(fact) = litencyc_fact(&heading, &item) {
                facts.push(fact);
            }
        }
    }

    facts
}

fn litencyc_fact(heading: &str, item: &str) -> Option<Raw> {
    let fact = match heading {
        "Dates" => {
            let (field, date) = item.split_once(' ')?;
            let field = match field {
                "Born" => "born",
                "Died" => "died",
                _ => return None,
            };
            Raw::new(field, date, "", year_in(date))
        }
        "Places" => {
            if let Some(place) = item.strip_prefix("Born in ") {
                Raw::new("birthplace", place, "", None)
            } else {
                Raw::new("deathplace", item.strip_prefix("Died in ")?, "", None)
            }
        }
        "Genres and Modes" => Raw::new("label", item, "genre", None),
        "Activities" => Raw::new("occupation", item, "", None),
        _ => return None,
    };
    Some(fact)
}

pub fn lovelybooks_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let Some(book) = linked_data(&document, "Book") else {
        return Vec::new();
    };

    let mut facts = vec![
        Raw::new("title_translation", &string(&book, "name"), "de", None),
        Raw::new("label", &string(&book, "genre"), "genre", None),
        localized("description", &string(&book, "description"), "de"),
    ];

    let links = texts(root, "a[href*='/reihe/']");
    let series = links.iter().find_map(|link| link.strip_prefix("Reihe"));
    let number = links.iter().find_map(|link| link.strip_prefix("Band ")).map(digits);
    if let Some(series) = series {
        let name = series.trim_matches(|character| character == '"' || character == ' ');
        facts.push(Raw::new("series", name, &number.unwrap_or_default(), None));
    }

    facts.retain(|fact| !fact.value.is_empty());
    facts
}

pub fn hebban_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let Some(book) = linked_data(&document, "Book") else {
        return Vec::new();
    };

    let title = first(root, "h1").unwrap_or_default();
    let mut facts = vec![
        Raw::new("title_translation", &title, "nl", None),
        Raw::new("label", &string(&book, "genre"), "genre", None),
        localized("description", &string(&book, "description"), "nl"),
        Raw::new(
            "series",
            &string(&book, "isPartOf"),
            &string(&book["isPartOf"], "partNumber"),
            None,
        ),
    ];

    facts.retain(|fact| !fact.value.is_empty());
    facts
}

pub fn perlentaucher_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let Some(title) = first(root, "h3.booktitle") else {
        return Vec::new();
    };

    let mut facts = vec![Raw::new("title_translation", &title, "de", None)];
    let Some(blurb) = first(root, "h4 + div.smaller") else {
        return facts;
    };

    facts.push(localized("description", &blurb, "de"));
    let Some(credit) = blurb.strip_prefix("Aus dem ") else {
        return facts;
    };

    let language = GERMAN_LANGUAGES.iter().find(|(name, _)| credit.starts_with(name));
    if let Some((_, code)) = language {
        facts.push(Raw::new("original_language", code, "", None));
    }

    let names = credit.split_once(" von ").map(|(_, rest)| rest).unwrap_or_default();
    let names = names.split_once('.').map(|(names, _)| names).unwrap_or_default();
    for name in names.split(" und ").flat_map(|part| part.split(", ")) {
        facts.push(Raw::new("translator", name, "de", None));
    }

    facts
}

pub fn hugo_list(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let year = first(root, "h1.entry-title").and_then(|heading| year_in(&heading));
    let mut category = String::new();
    let mut facts = Vec::new();

    for block in select(root, ".entry-content > p, .entry-content > ul") {
        if block.value().name() == "p" {
            category = first(block, "strong").unwrap_or_default();
            continue;
        }
        let award = format!("Hugo Award for {category}");
        for item in select(block, "li") {
            let line = text(item);
            let Some((title, _)) = line.split_once(", by ") else {
                continue;
            };
            let title = title.trim_matches(['“', '”', '"']);
            let won = item.value().classes().any(|class| class == "winner");
            let status = if won { "won" } else { "nominated" };
            facts.push(Raw::new(
                "award_list",
                title,
                &status_award(&award, status),
                year,
            ));
        }
    }

    facts
}

pub fn booker_list(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let Some(heading) = first(root, "h1") else {
        return Vec::new();
    };

    let year = year_in(&heading);
    let award =
        heading.trim_start_matches("The ").trim_end_matches(char::is_numeric).trim();
    let mut facts = Vec::new();

    for term in select(root, "dt") {
        let status = match text(term).as_str() {
            "Winner" => "won",
            "Shortlist" => "shortlisted",
            "Longlist" => "longlisted",
            _ => continue,
        };
        let Some(group) = term.parent().and_then(ElementRef::wrap) else {
            continue;
        };
        for title in texts(group, "dd li a") {
            facts.push(Raw::new(
                "award_list",
                &title,
                &status_award(award, status),
                year,
            ));
        }
    }

    facts
}

pub fn nobel_list(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let mut facts = Vec::new();

    for card in select(document.root_element(), ".card-prize") {
        let year = first(card, "h3").and_then(|heading| year_in(&heading));
        for laureate in texts(card, ".card-prize--laureates--links a") {
            let detail = status_award("Nobel Prize in Literature", "won");
            facts.push(Raw::new("award_list", &laureate, &detail, year));
        }
    }

    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(facts: &[Raw], field: &str, value: &str) -> bool {
        facts.iter().any(|fact| fact.field == field && fact.value == value)
    }

    fn find<'a>(facts: &'a [Raw], field: &str) -> &'a Raw {
        facts.iter().find(|fact| fact.field == field).expect("fact present")
    }

    #[test]
    fn every_parser_survives_empty_input() {
        for source in SOURCES {
            assert!(parse(source.name, "").is_empty(), "{}", source.name);
            assert!(parse(source.name, "<html><body></body></html>").is_empty());
        }
        assert!(parse("unknown", "<h1>x</h1>").is_empty());
    }

    #[test]
    fn databazeknih_work_reads_series_labels_and_description() {
        let body = r#"<div class="book_detail_serie_info"><p class="inline">
            <a class="odright_pet" href='/serie/stoparuv-pruvodce-galaxii-135'>
            Stopařův průvodce Galaxií</a> série</p>
            <span class="odright_pet odleft_pet">1. díl</span></div>
            <h1 class="oddown_zero">Stopařův průvodce Galaxií</h1>
            <a href='/zanry/sci-fi-19'>Sci-fi</a>
            <a href='/stitky/mimozemstane-1663' title='mimozemšťané'>mimozemšťané</a>
            <script type="application/ld+json">{"@type": "Book",
            "description": "Tato bravurní parodie"}</script>"#;
        let facts = databazeknih_work(body);

        assert_eq!(find(&facts, "series").detail, "1");
        assert!(has(&facts, "title_translation", "Stopařův průvodce Galaxií"));
        assert!(has(&facts, "label", "Sci-fi"));
        assert!(has(&facts, "label", "mimozemšťané"));
        assert_eq!(find(&facts, "description").language, "cs");
        assert_eq!(find(&facts, "description").value, "Tato bravurní parodie");
    }

    #[test]
    fn databazeknih_author_reads_person_data() {
        let body = r#"<script type="application/ld+json">{"@type": "Person",
            "birthDate": "1948-04-28", "deathDate": "2015-03-12",
            "birthPlace": {"@type": "Place", "name": "Beaconsfield"},
            "nationality": {"@type": "Country", "name": "Spojené království"},
            "hasOccupation": {"@type": "Occupation", "name": "scenárista"}}</script>"#;
        let facts = databazeknih_author(body);

        assert_eq!(find(&facts, "born").year, Some(1948));
        assert_eq!(find(&facts, "died").year, Some(2015));
        assert!(has(&facts, "birthplace", "Beaconsfield"));
        assert!(has(&facts, "nationality", "Spojené království"));
        assert!(has(&facts, "occupation", "scenárista"));
    }

    #[test]
    fn vegetti_work_reads_original_title_genre_and_translators() {
        let body = r#"<h1>Guida Galattica per gli Autostoppisti</h1>
            <p class="opera-info"><span class="lunghezza">Romanzo</span>,
            <span class="titolo-originale">The Hitch Hiker's Guide to the Galaxy</span>,
            1979</p><div id="genere-NILF1000060"><p><span class="label">Genere</span>:
            Fantascienza/Fantascienza umoristica</p></div>
            <ol class="lista-edizioni-completa"><li><p>1980 <a>Urania</a> 843</p>
            <p><span class="label">traduzione:</span> Laura Serra</p></li>
            <li><p><span class="label">traduzione:</span> Laura Serra</p></li></ol>"#;
        let facts = vegetti_work(body);

        assert_eq!(find(&facts, "title_translation").year, Some(1980));
        assert!(has(&facts, "original_title", "The Hitch Hiker's Guide to the Galaxy"));
        assert_eq!(find(&facts, "first_published").year, Some(1979));
        assert!(has(&facts, "label", "Fantascienza/Fantascienza umoristica"));
        assert_eq!(facts.iter().filter(|fact| fact.field == "translator").count(), 1);
    }

    #[test]
    fn vegetti_author_reads_bio_and_works() {
        let body = r#"<p class="bio"> <span class="label">Nazionalit&agrave;:</span>
            Gran Bretagna &nbsp; <span class="label">nato il</span> 11 marzo 1952
            <span class="label">morto il</span> 11 maggio 2001</p>
            <ul id="elenco-opere"><li id="NILF1000060"><h4><a>Guida Galattica</a>
            (<span class="lunghezza">Romanzo</span>, <span class="titolo-originale">The
            Hitch Hiker's Guide to the Galaxy</span>, 1979) </h4></li></ul>"#;
        let facts = vegetti_author(body);

        assert!(has(&facts, "nationality", "Gran Bretagna"));
        assert_eq!(find(&facts, "born").year, Some(1952));
        assert_eq!(find(&facts, "died").value, "11 maggio 2001");
        assert_eq!(
            find(&facts, "notable_work").value,
            "The Hitch Hiker's Guide to the Galaxy"
        );
        assert_eq!(find(&facts, "notable_work").year, Some(1979));
    }

    #[test]
    fn litencyc_author_reads_metadata_cards() {
        let body = r#"<div id="article_metadata">
            <div class="card"><h3>Dates</h3><ul><li><span>Born</span> 28 Apr 1948</li>
            <li><span>Died</span> 12 Mar 2015</li>
            <li><span>Activity</span> 1963</li></ul></div>
            <div class="card"><h3>Places</h3><ul><li>Born in England</li>
            <li>Active in England</li></ul></div>
            <div class="card"><h3>Activities</h3><ul><li>Novelist</li></ul></div></div>"#;
        let facts = litencyc_author(body);

        assert_eq!(find(&facts, "born").year, Some(1948));
        assert_eq!(find(&facts, "died").value, "12 Mar 2015");
        assert!(has(&facts, "birthplace", "England"));
        assert!(has(&facts, "occupation", "Novelist"));
        assert_eq!(facts.len(), 4);
    }

    #[test]
    fn lovelybooks_work_reads_linked_data_and_series() {
        let body = r#"<script type="application/ld+json">{"description": "Arthur Dent",
            "name": "Per Anhalter durch die Galaxis", "genre": "Science-Fiction",
            "@type": "Book"}</script>
            <a href="/autor/Douglas-Adams/reihe/Anhalter-997773978/">Band <!-- -->1</a>
            <a href="/autor/Douglas-Adams/reihe/Anhalter-997773978/">Reihe &quot;
            Anhalter &quot;</a>"#;
        let facts = lovelybooks_work(body);

        assert!(has(&facts, "title_translation", "Per Anhalter durch die Galaxis"));
        assert!(has(&facts, "label", "Science-Fiction"));
        assert_eq!(find(&facts, "description").language, "de");
        assert!(has(&facts, "series", "Anhalter"));
        assert_eq!(find(&facts, "series").detail, "1");
    }

    #[test]
    fn hebban_work_reads_linked_data() {
        let body = r#"<script type="application/ld+json">
            {"@type":"Book","description":"Op een donderdag","genre":"Fantasy",
            "isPartOf":{"@type":"BookSeries","name":"Hitchhiker's guide","partNumber":1}}
            </script><h1>Het transgalactisch liftershandboek</h1>"#;
        let facts = hebban_work(body);

        assert!(has(&facts, "title_translation", "Het transgalactisch liftershandboek"));
        assert!(has(&facts, "series", "Hitchhiker's guide"));
        assert_eq!(find(&facts, "series").detail, "1");
        assert_eq!(find(&facts, "description").language, "nl");
    }

    #[test]
    fn perlentaucher_work_reads_translators_and_language() {
        let body = r#"<h3 class="booktitle">Lachs im Zweifel</h3>
            <div class="smaller">Zum letzten Mal</div><h4>Klappentext</h4>
            <div class="smaller">Aus dem Englischen von Benjamin Schwarz und Anna Roth.
            Als Douglas Adams starb</div>"#;
        let facts = perlentaucher_work(body);

        assert!(has(&facts, "title_translation", "Lachs im Zweifel"));
        assert!(has(&facts, "original_language", "en"));
        assert!(has(&facts, "translator", "Benjamin Schwarz"));
        assert!(has(&facts, "translator", "Anna Roth"));
        assert_eq!(find(&facts, "description").language, "de");
    }

    #[test]
    fn hugo_list_reads_winners_and_nominees() {
        let body = r#"<h1 class="entry-title">2023 Hugo Awards</h1>
            <div class="entry-content"><p>Intro</p><p><strong>Best Novel</strong></p><ul>
            <li class="winner"><em>Nettle &amp; Bone</em>, by T. Kingfisher (Tor)</li>
            <li><em>Nona the Ninth</em>, by Tamsyn Muir (Tordotcom)</li></ul>
            <p><strong>Best Short Story</strong></p><ul>
            <li>“Rabbit Test”, by Samantha Mills</li></ul></div>"#;
        let facts = hugo_list(body);

        assert_eq!(facts.len(), 3);
        assert_eq!(facts[0].value, "Nettle & Bone");
        assert_eq!(facts[0].detail, "Hugo Award for Best Novel (won)");
        assert_eq!(facts[0].year, Some(2023));
        assert_eq!(facts[2].value, "Rabbit Test");
        assert_eq!(facts[2].detail, "Hugo Award for Best Short Story (nominated)");
    }

    #[test]
    fn booker_list_reads_winner_and_lists() {
        let body = r#"<h1> The Booker Prize 2023</h1>
            <div><dt class="h6">Winner</dt><dd><ul><li>
            <a href="/books/prophet-song">Prophet Song</a></li></ul></dd></div>
            <div><dt class="h6">Shortlist</dt><dd><ul><li>
            <a href="/books/the-bee-sting">The Bee Sting</a></li></ul></dd></div>"#;
        let facts = booker_list(body);

        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].detail, "Booker Prize (won)");
        assert_eq!(facts[1].value, "The Bee Sting");
        assert_eq!(facts[1].detail, "Booker Prize (shortlisted)");
        assert_eq!(facts[1].year, Some(2023));
    }

    #[test]
    fn nobel_list_reads_laureates() {
        let body = r#"<div class="card-prize">
            <h3><a>Nobel Prize in Literature 2024</a></h3>
            <div class="card-prize--laureates--links">
            <a class="card-prize--laureates--links--link">Han Kang</a></div></div>"#;
        let facts = nobel_list(body);

        assert!(has(&facts, "award_list", "Han Kang"));
        assert_eq!(facts[0].year, Some(2024));
    }
}

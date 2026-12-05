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
        name: "BookBrainz",
        property: Some("P7823"),
        url: "https://api.bookbrainz.org/1/work/{id}",
        kind: "work",
    },
    Source {
        name: "BookBrainz author",
        property: Some("P2607"),
        url: "https://api.bookbrainz.org/1/author/{id}",
        kind: "author",
    },
    Source {
        name: "NooSFere",
        property: Some("P5571"),
        url: "https://www.noosfere.org/livres/EditionsLivre.asp?numitem={id}",
        kind: "work",
    },
    Source {
        name: "NooSFere author",
        property: Some("P5570"),
        url: "https://www.noosfere.org/livres/auteur.asp?NumAuteur={id}",
        kind: "author",
    },
    Source {
        name: "MangaUpdates",
        property: Some("P11149"),
        url: "https://www.mangaupdates.com/series/{id}",
        kind: "work",
    },
    Source {
        name: "MangaUpdates author",
        property: Some("P11357"),
        url: "https://www.mangaupdates.com/author/{id}",
        kind: "author",
    },
    Source {
        name: "MyAnimeList",
        property: Some("P4087"),
        url: "https://myanimelist.net/manga/{id}",
        kind: "work",
    },
    Source {
        name: "Douban",
        property: Some("P10319"),
        url: "https://book.douban.com/works/{id}",
        kind: "work",
    },
    Source {
        name: "Poetry Foundation",
        property: Some("P5341"),
        url: "https://www.poetryfoundation.org/poets/{id}",
        kind: "author",
    },
    Source {
        name: "Poets.org",
        property: Some("P5343"),
        url: "https://poets.org/poet/{id}",
        kind: "author",
    },
];

pub fn parse(name: &str, body: &str) -> Vec<Raw> {
    match name {
        "BookBrainz" => bookbrainz_work(body),
        "BookBrainz author" => bookbrainz_author(body),
        "NooSFere" => noosfere_work(body),
        "NooSFere author" => noosfere_author(body),
        "MangaUpdates" => mangaupdates_work(body),
        "MangaUpdates author" => mangaupdates_author(body),
        "MyAnimeList" => myanimelist_work(body),
        "Douban" => douban_work(body),
        "Poetry Foundation" => poetry_foundation_author(body),
        "Poets.org" => poets_author(body),
        _ => Vec::new(),
    }
}

const LANGUAGES: [(&str, &str); 12] = [
    ("eng", "en"),
    ("fra", "fr"),
    ("deu", "de"),
    ("spa", "es"),
    ("ita", "it"),
    ("rus", "ru"),
    ("jpn", "ja"),
    ("pol", "pl"),
    ("nld", "nl"),
    ("swe", "sv"),
    ("por", "pt"),
    ("zho", "zh"),
];

const FRENCH_MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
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

fn following_text(element: ElementRef) -> String {
    let node = element.next_sibling().and_then(|node| node.value().as_text().cloned());
    node.map(|found| clean(&found)).unwrap_or_default()
}

fn localized(field: &str, value: &str, language: &str) -> Raw {
    let mut raw = Raw::new(field, value, "", None);
    raw.language = language.to_string();
    raw
}

fn dated(field: &str, date: &str) -> Option<Raw> {
    let year = date.get(..4)?.parse().ok()?;
    Some(Raw::new(field, date, "", Some(year)))
}

fn year_fact(year: &str) -> Option<Raw> {
    let year: i64 = year.parse().ok()?;
    Some(Raw::new("first_published", &year.to_string(), "", Some(year)))
}

fn json(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or(Value::Null)
}

fn linked_data(document: &Html, kind: &str) -> Value {
    select(document.root_element(), "script[type='application/ld+json']")
        .into_iter()
        .map(|script| json(&script.text().collect::<String>()))
        .flat_map(|value| match value["@graph"].clone() {
            Value::Array(list) => list,
            _ => vec![value],
        })
        .find(|item| item["@type"] == kind)
        .unwrap_or(Value::Null)
}

fn date_from(day: &str, month: Option<usize>, year: &str) -> Option<String> {
    let day: u32 = day.trim_end_matches(['e', 'r', ',']).parse().ok()?;
    let year: u32 = year.trim_end_matches('.').parse().ok()?;
    Some(format!("{year}-{:02}-{day:02}", month? + 1))
}

pub fn bookbrainz_work(body: &str) -> Vec<Raw> {
    let work = json(body);
    let mut facts = Vec::new();
    let languages: Vec<&str> = work["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    if let [language] = languages[..] {
        let code = LANGUAGES.iter().find(|(long, _)| *long == language);
        facts.extend(
            code.map(|(_, short)| Raw::new("original_language", short, "", None)),
        );
    }

    if let Some(kind) = work["workType"].as_str() {
        facts.push(Raw::new("label", kind, "genre", None));
    }

    facts
}

pub fn bookbrainz_author(body: &str) -> Vec<Raw> {
    let author = json(body);
    let mut facts = Vec::new();

    for (field, key) in [("born", "beginDate"), ("died", "endDate")] {
        let date =
            author[key].as_str().unwrap_or_default().trim_start_matches(['+', '0']);
        facts.extend(dated(field, date));
    }

    for (field, key) in [("birthplace", "beginArea"), ("deathplace", "endArea")] {
        if let Some(place) = author[key].as_str() {
            facts.push(Raw::new(field, place, "", None));
        }
    }

    facts
}

fn capitalized(word: &str) -> String {
    if word.chars().any(char::is_lowercase) {
        return word.to_string();
    }
    let lower = word.to_lowercase();
    let mut characters = lower.chars();
    let initial = characters.next().map(|letter| letter.to_uppercase().to_string());
    initial.unwrap_or_default() + characters.as_str()
}

fn name_case(name: &str) -> String {
    name.split(' ').map(capitalized).collect::<Vec<_>>().join(" ")
}

fn number_after(text: &str, marker: &str) -> String {
    let rest = text.split_once(marker).map(|(_, rest)| rest).unwrap_or_default();
    rest.trim_start().chars().take_while(char::is_ascii_digit).collect()
}

pub fn noosfere_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let mut facts = Vec::new();
    let spans = texts(root, "span.ficheNiourf");
    let heading =
        spans.iter().find(|span| span.contains("VF :")).cloned().unwrap_or_default();

    if let Some(title) = first(root, "span.TitreNiourf") {
        let year = number_after(&heading, "VF :").parse().ok();
        facts.push(Raw::new("title_translation", &title, "fr", year));
    }

    let original = first(root, "span.ficheNiourf i").unwrap_or_default();
    if let Some((title, year)) = original.rsplit_once(", ") {
        facts.push(Raw::new("original_title", title, "", year.parse().ok()));
        facts.extend(year_fact(year));
    }

    if let Some(series) = first(root, "a[href^='serie.asp']") {
        let number = number_after(&text(root), "vol.");
        facts.push(Raw::new("series", &series, &number, None));
    }

    for tag in texts(root, "a.undertag") {
        if !tag.contains(':') {
            facts.push(Raw::new("label", &tag, "genre", None));
        }
    }

    let mut translators = Vec::new();
    for credit in select(root, "span.SousFicheNiourf") {
        if !text(credit).starts_with("Traduction de") {
            continue;
        }
        for name in texts(credit, "a").into_iter().map(|name| name_case(&name)) {
            if !translators.contains(&name) {
                translators.push(name);
            }
        }
    }
    for translator in translators {
        facts.push(Raw::new("translator", &translator, "fr", None));
    }

    facts
}

fn french_date(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let [day, month, year] = words[words.len().checked_sub(3)?..] else {
        return None;
    };
    date_from(day, FRENCH_MONTHS.iter().position(|name| *name == month), year)
}

pub fn noosfere_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let details = first(document.root_element(), "div.ficheNiourf").unwrap_or_default();

    [("born", "Naissance :"), ("died", "Décès :")]
        .into_iter()
        .filter_map(|(field, marker)| {
            let (_, rest) = details.split_once(marker)?;
            let sentence = rest.split('.').next()?;
            dated(field, &french_date(sentence)?)
        })
        .collect()
}

pub fn mangaupdates_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let work = linked_data(&document, "CreativeWork");
    let mut facts = Vec::new();

    if let Some(description) = work["description"].as_str() {
        facts.push(localized("description", description, "en"));
    }

    facts.extend(work["datePublished"].as_str().and_then(year_fact));

    for genre in work["genre"].as_array().into_iter().flatten().filter_map(Value::as_str)
    {
        facts.push(Raw::new("label", genre, "genre", None));
    }

    for theme in texts(document.root_element(), "a[href^='/series?category=']") {
        facts.push(Raw::new("label", &theme, "theme", None));
    }

    facts
}

fn english_date(text: &str) -> Option<String> {
    let [month, day, year] = text.split_whitespace().collect::<Vec<_>>()[..] else {
        return None;
    };
    date_from(day, ENGLISH_MONTHS.iter().position(|name| *name == month), year)
}

pub fn mangaupdates_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let mut facts = Vec::new();

    let birthday = first(root, "[data-cy='info-box-birthday']").unwrap_or_default();
    facts.extend(english_date(&birthday).and_then(|date| dated("born", &date)));

    if let Some(place) = first(root, "[data-cy='info-box-birthplace']") {
        facts.push(Raw::new("birthplace", &place, "", None));
    }

    facts
}

pub fn myanimelist_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let mut facts = Vec::new();

    for row in select(document.root_element(), "div.spaceit_pad") {
        let Some(label) = first(row, "span.dark_text") else { continue };
        let detail = match label.as_str() {
            "Genre:" | "Genres:" | "Demographic:" => "genre",
            "Theme:" | "Themes:" => "theme",
            "Published:" => {
                let date = text(row).replace("Published:", "");
                let year =
                    date.split(" to ").next().and_then(|start| start.rsplit(' ').next());
                facts.extend(year.and_then(year_fact));
                continue;
            }
            _ => continue,
        };
        for value in texts(row, "a") {
            facts.push(Raw::new("label", &value, detail, None));
        }
    }

    facts
}

fn chinese(title: &str) -> bool {
    let han = title.chars().any(|letter| ('\u{4e00}'..='\u{9fff}').contains(&letter));
    let kana = title.chars().any(|letter| ('\u{3040}'..='\u{30ff}').contains(&letter));
    han && !kana
}

pub fn douban_work(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let mut facts = Vec::new();
    let mut translators: Vec<String> = Vec::new();

    for edition in select(document.root_element(), "div.bkdesc") {
        let title = first(edition, "a.pl2").unwrap_or_default();
        if !chinese(&title) {
            continue;
        }
        let mut year = None;
        for label in select(edition, "span.pl") {
            let value = following_text(label);
            match text(label).as_str() {
                "译者:" if !translators.contains(&value) => translators.push(value),
                "出版时间:" => {
                    year = value.get(..4).and_then(|part| part.parse().ok())
                }
                _ => {}
            }
        }
        if facts.is_empty() {
            facts.push(Raw::new("title_translation", &title, "zh", year));
        }
    }

    for translator in translators {
        facts.push(Raw::new("translator", &translator, "zh", None));
    }

    facts
}

pub fn poetry_foundation_author(body: &str) -> Vec<Raw> {
    let document = Html::parse_document(body);
    let biography = first(document.root_element(), "div.copy-large.rich-text p");
    biography.map(|text| localized("description", &text, "en")).into_iter().collect()
}

pub fn poets_author(body: &str) -> Vec<Raw> {
    let article = linked_data(&Html::parse_document(body), "Article");
    let description = article["description"].as_str().unwrap_or_default();
    if description.is_empty() {
        return Vec::new();
    }
    vec![localized("description", description, "en")]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(facts: &[Raw], field: &str, value: &str) -> bool {
        facts.iter().any(|fact| fact.field == field && fact.value == value)
    }

    fn count(facts: &[Raw], field: &str) -> usize {
        facts.iter().filter(|fact| fact.field == field).count()
    }

    #[test]
    fn every_parser_survives_empty_input() {
        for source in SOURCES {
            assert!(parse(source.name, "").is_empty(), "{}", source.name);
        }
    }

    #[test]
    fn bookbrainz_reads_language_and_type() {
        let facts = bookbrainz_work(r#"{"languages":["eng"],"workType":"Novel"}"#);

        assert!(has(&facts, "original_language", "en"));
        assert!(has(&facts, "label", "Novel"));
    }

    #[test]
    fn bookbrainz_author_reads_dates_and_places() {
        let body = r#"{"beginArea":"Tacoma","beginDate":"+001920-10-08",
            "endArea":"Madison","endDate":"+001986-02-11"}"#;
        let facts = bookbrainz_author(body);

        assert!(has(&facts, "born", "1920-10-08"));
        assert!(has(&facts, "died", "1986-02-11"));
        assert!(has(&facts, "birthplace", "Tacoma"));
        assert!(has(&facts, "deathplace", "Madison"));
    }

    #[test]
    fn noosfere_work_reads_titles_series_tags_and_translators() {
        let body = r#"<SPAN class="TitreNiourf">Dune</SPAN>
            <span class="ficheNiourf"><I>Dune, 1965</I> (Roman, VF : 1970)</span>
            <a href='/tags/x' class='undertag'>planet opera</a>
            <a href='/tags/y' class='undertag'> origine : États-Unis</a>
            Cycle : <A href="serie.asp?numserie=1760">Dune</A> vol. 1<BR>
            <span class='SousFicheNiourf'>Traduction de <a>Michel DEMUTH</A></span>
            <span class='SousFicheNiourf'>Traduction de <a>Michel DEMUTH</A></span>"#;
        let facts = noosfere_work(body);

        assert!(facts.iter().any(|fact| fact.field == "title_translation"
            && fact.detail == "fr"
            && fact.year == Some(1970)));
        assert!(has(&facts, "original_title", "Dune"));
        assert!(has(&facts, "first_published", "1965"));
        assert!(facts.iter().any(|fact| fact.field == "series" && fact.detail == "1"));
        assert!(has(&facts, "label", "planet opera"));
        assert_eq!(count(&facts, "label"), 1);
        assert_eq!(count(&facts, "translator"), 1);
        assert!(has(&facts, "translator", "Michel Demuth"));
    }

    #[test]
    fn noosfere_author_parses_french_dates() {
        let body = "<div class='ficheNiourf'>Naissance : Tacoma, Washington, États-Unis, \
            8 octobre 1920.<br>Décès : Madison, Wisconsin, États-Unis, 1er février 1986.\
            <br></div>";
        let facts = noosfere_author(body);

        assert!(has(&facts, "born", "1920-10-08"));
        assert!(has(&facts, "died", "1986-02-01"));
    }

    #[test]
    fn mangaupdates_reads_linked_data_and_categories() {
        let body = r#"<script type="application/ld+json">{"@type":"CreativeWork",
            "description":"A horror story.","datePublished":"2005",
            "genre":["Horror","Sci-fi"]}</script>
            <a href="/series?genre=Horror">Horror</a>
            <a href="/series?category=Apocalypse">Apocalypse</a>"#;
        let facts = mangaupdates_work(body);

        assert!(has(&facts, "description", "A horror story."));
        assert!(has(&facts, "first_published", "2005"));
        assert_eq!(count(&facts, "label"), 3);
        assert!(
            facts.iter().any(|fact| fact.value == "Apocalypse" && fact.detail == "theme")
        );
    }

    #[test]
    fn mangaupdates_author_reads_birth() {
        let body = r#"<div data-cy="info-box-birthplace">Gifu Prefecture, Japan</div>
            <div data-cy="info-box-birthday">July 31, 1963</div>"#;
        let facts = mangaupdates_author(body);

        assert!(has(&facts, "born", "1963-07-31"));
        assert!(has(&facts, "birthplace", "Gifu Prefecture, Japan"));
    }

    #[test]
    fn myanimelist_reads_labels_and_year() {
        let body = r#"<div class="spaceit_pad"><span class="dark_text">Published:</span>
            Aug 16, 2004 to Jun 24, 2005</div>
            <div class="spaceit_pad"><span class="dark_text">Genre:</span>
            <span itemprop="genre">Horror</span><a href="/manga/genre/14">Horror</a></div>
            <div class="spaceit_pad"><span class="dark_text">Themes:</span>
            <a href="/manga/genre/50">Adult Cast</a></div>
            <div class="spaceit_pad"><span class="dark_text">Serialization:</span>
            <a href="/manga/magazine/1">Big Comic</a></div>"#;
        let facts = myanimelist_work(body);

        assert!(has(&facts, "first_published", "2004"));
        assert!(
            facts.iter().any(|fact| fact.value == "Horror" && fact.detail == "genre")
        );
        assert!(
            facts.iter().any(|fact| fact.value == "Adult Cast" && fact.detail == "theme")
        );
        assert_eq!(count(&facts, "label"), 2);
    }

    #[test]
    fn douban_keeps_chinese_editions() {
        let body = r#"<div class="bkdesc"><a class="pl2">玫瑰的名字</a><div>
            <span class="pl">译者:</span> 沈萼梅<br/>
            <span class="pl">出版时间:</span> 2010-03<br/></div></div>
            <div class="bkdesc"><a class="pl2">玫瑰的名字</a><div>
            <span class="pl">译者:</span> 沈萼梅<br/></div></div>
            <div class="bkdesc"><a class="pl2">薔薇の名前（下）</a><div>
            <span class="pl">译者:</span> 河島 英昭<br/></div></div>
            <div class="bkdesc"><a class="pl2">The Name of the Rose</a></div>"#;
        let facts = douban_work(body);

        assert!(facts.iter().any(|fact| fact.field == "title_translation"
            && fact.value == "玫瑰的名字"
            && fact.year == Some(2010)));
        assert_eq!(count(&facts, "title_translation"), 1);
        assert!(has(&facts, "translator", "沈萼梅"));
        assert_eq!(count(&facts, "translator"), 1);
    }

    #[test]
    fn poetry_foundation_reads_first_paragraph() {
        let body = r#"<div class="copy-large rich-text"><p>Not much is known about
            <em>Homer</em>.</p><p>More.</p></div>"#;
        let facts = poetry_foundation_author(body);

        assert!(has(&facts, "description", "Not much is known about Homer."));
    }

    #[test]
    fn poets_reads_article_description() {
        let body = r#"<script type="application/ld+json">{"@graph":[{"@type":"Article",
            "description":"Little is known about Homer."}]}</script>"#;

        assert!(has(&poets_author(body), "description", "Little is known about Homer."));
    }
}

use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Raw {
    pub field: String,
    pub value: String,
    pub detail: String,
    pub year: Option<i64>,
    pub language: String,
}

impl Raw {
    pub fn new(field: &str, value: &str, detail: &str, year: Option<i64>) -> Raw {
        Raw {
            field: field.to_string(),
            value: clean(value),
            detail: detail.to_string(),
            year,
            language: String::new(),
        }
    }
}

const LANGUAGES: [(&str, &str); 22] = [
    ("English", "en"),
    ("German", "de"),
    ("French", "fr"),
    ("Spanish", "es"),
    ("Italian", "it"),
    ("Portuguese", "pt"),
    ("Russian", "ru"),
    ("Japanese", "ja"),
    ("Chinese", "zh"),
    ("Dutch", "nl"),
    ("Swedish", "sv"),
    ("Polish", "pl"),
    ("Czech", "cs"),
    ("Hungarian", "hu"),
    ("Finnish", "fi"),
    ("Danish", "da"),
    ("Norwegian", "no"),
    ("Korean", "ko"),
    ("Turkish", "tr"),
    ("Greek", "el"),
    ("Hebrew", "he"),
    ("Ukrainian", "uk"),
];

fn language_code(name: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(english, _)| *english == name.trim()).map(|(_, code)| *code)
}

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

fn first_text(element: ElementRef, css: &str) -> Option<String> {
    select(element, css).first().map(|found| text(*found))
}

fn year_in(text: &str) -> Option<i64> {
    text.split(|character: char| !character.is_ascii_digit())
        .find(|part| part.len() == 4)
        .and_then(|part| part.parse().ok())
        .filter(|year| *year > 0)
}

fn year_from_millis(millis: i64) -> i64 {
    let days = millis.div_euclid(86_400_000) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524
        - day_of_era / 146_096)
        / 365;
    let day_of_year =
        day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    year_of_era + era * 400 + i64::from(month_index >= 10)
}

fn unique(rows: Vec<Raw>) -> Vec<Raw> {
    let mut result: Vec<Raw> = Vec::new();
    for row in rows {
        if !row.value.is_empty() && !result.contains(&row) {
            result.push(row);
        }
    }
    result
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

pub fn goodreads_book(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let Some(script) = first_text(document.root_element(), "script#__NEXT_DATA__") else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_str::<Value>(&script) else {
        return Vec::new();
    };
    let Some(state) =
        data.pointer("/props/pageProps/apolloState").and_then(Value::as_object)
    else {
        return Vec::new();
    };

    let mut rows = Vec::new();
    for (key, entry) in state {
        if key.starts_with("Work:") {
            rows.extend(goodreads_work(&entry["details"]));
        }
        if key.starts_with("Book:") && entry.get("titleComplete").is_some() {
            rows.extend(goodreads_edition(
                entry,
                &data["props"]["pageProps"]["apolloState"],
            ));
        }
    }
    unique(rows)
}

fn goodreads_work(details: &Value) -> Vec<Raw> {
    let mut rows = Vec::new();
    if let Some(title) = details["originalTitle"].as_str() {
        rows.push(Raw::new("original_title", title, "", None));
    }

    if let Some(millis) = details["publicationTime"].as_i64() {
        let year = year_from_millis(millis);
        rows.push(Raw::new("first_published", &year.to_string(), "", Some(year)));
    }

    for award in items(details, "awardsWon") {
        let detail = if award["designation"] == "WINNER" { "won" } else { "nominated" };
        let year = award["awardedAt"].as_i64().map(year_from_millis);
        rows.push(Raw::new("award", award["name"].as_str().unwrap_or(""), detail, year));
    }

    for place in items(details, "places") {
        rows.push(Raw::new(
            "setting_place",
            place["name"].as_str().unwrap_or(""),
            "",
            None,
        ));
    }

    for character in items(details, "characters") {
        let name = character["name"].as_str().unwrap_or("");
        rows.push(Raw::new("main_character", name, "", None));
    }
    rows
}

fn goodreads_edition(book: &Value, state: &Value) -> Vec<Raw> {
    let mut rows = Vec::new();
    for entry in items(book, "bookSeries") {
        let reference = entry["series"]["__ref"].as_str().unwrap_or("");
        let title = state[reference]["title"].as_str().unwrap_or("");
        let position = entry["userPosition"].as_str().unwrap_or("");
        rows.push(Raw::new("series", title, position, None));
    }

    for entry in items(book, "bookGenres") {
        let name = entry["genre"]["name"].as_str().unwrap_or("");
        rows.push(Raw::new("label", name, "genre", None));
    }

    if let Some(pages) = book["details"]["numPages"].as_i64() {
        rows.push(Raw::new("page_count", &pages.to_string(), "", None));
    }

    let language = book["details"]["language"]["name"].as_str().unwrap_or("");
    if let Some(code) = language_code(language) {
        rows.push(Raw::new("original_language", code, "", None));
    }

    if let Some(description) = book["description"].as_str() {
        let fragment = Html::parse_fragment(description);
        let plain = text(fragment.root_element());
        rows.push(Raw {
            language: "en".to_string(),
            ..Raw::new("description", &plain, "", None)
        });
    }
    rows
}

pub fn goodreads_author(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let root = document.root_element();
    let mut rows = Vec::new();

    for script in select(root, r#"script[type="application/ld+json"]"#) {
        let Ok(data) = serde_json::from_str::<Value>(&script.text().collect::<String>())
        else {
            continue;
        };
        if data["@type"] != "Person" {
            continue;
        }
        for (key, field) in [("birthDate", "born"), ("deathDate", "died")] {
            let date = data[key].as_str().unwrap_or("");
            rows.push(Raw::new(field, date, "", year_in(date)));
        }
        let place = data["birthPlace"].as_str().or(data["birthPlace"]["name"].as_str());
        rows.push(Raw::new("birthplace", place.unwrap_or(""), "", None));
    }

    for title in select(root, "div.dataTitle") {
        let Some(item) = title.next_siblings().find_map(ElementRef::wrap) else {
            continue;
        };
        let (field, detail) = match text(title).as_str() {
            "Genre" => ("label", "genre"),
            "Influences" => ("influence", ""),
            _ => continue,
        };
        let full = select(item, r#"span[style*="display:none"]"#).into_iter().next();
        let links = select(full.unwrap_or(item), "a");
        for link in links {
            let name = text(link);
            if name.trim_matches(['.', '…', ' ']).eq_ignore_ascii_case("more") {
                continue;
            }
            rows.push(Raw::new(field, &name, detail, None));
        }
    }
    unique(rows)
}

fn ends_field(element: ElementRef) -> bool {
    let name = element.value().name();
    ["b", "br", "li"].contains(&name)
        || element.value().classes().any(|class| class == "notes")
}

struct Field<'a> {
    label: String,
    value: String,
    elements: Vec<ElementRef<'a>>,
}

fn isfdb_fields(document: &Html) -> Vec<Field<'_>> {
    let Some(content) =
        select(document.root_element(), "div.ContentBox").into_iter().next()
    else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    for label in select(content, "b") {
        let mut value = String::new();
        let mut elements = Vec::new();
        for node in label.next_siblings() {
            let Some(element) = ElementRef::wrap(node) else {
                value.push_str(node.value().as_text().map_or("", |text| text));
                continue;
            };
            if ends_field(element) {
                break;
            }
            value.extend(element.text());
            elements.push(element);
        }
        let label = text(label).trim_end_matches(':').to_string();
        fields.push(Field { label, value: clean(&value), elements });
    }
    fields
}

pub fn isfdb_title(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let fields = isfdb_fields(&document);
    let value_of = |name: &str| {
        fields.iter().find(|field| field.label == name).map(|field| field.value.clone())
    };
    let mut rows = Vec::new();

    if let Some(year) = value_of("Date").as_deref().and_then(year_in) {
        rows.push(Raw::new("first_published", &year.to_string(), "", Some(year)));
    }

    let form = match value_of("Type").as_deref() {
        Some("NOVEL") => "novel",
        Some("NOVELLA") => "novella",
        Some("COLLECTION") => "short-story-collection",
        Some("ANTHOLOGY") => "anthology",
        Some("POEM") => "poetry",
        Some("NONFICTION") => "nonfiction",
        _ => "",
    };
    rows.push(Raw::new("form", form, "", None));

    if let Some(series) = value_of("Series") {
        let number = value_of("Series Number").unwrap_or_default();
        rows.push(Raw::new("series", &series, &number, None));
    }

    if let Some(code) = value_of("Language").as_deref().and_then(language_code) {
        rows.push(Raw::new("original_language", code, "", None));
    }

    for tag in value_of("Current Tags").unwrap_or_default().split("),") {
        let Some((name, count)) = tag.rsplit_once(" (") else {
            continue;
        };
        let count: i64 = count.trim_end_matches(')').trim().parse().unwrap_or(0);
        if count >= 2 {
            rows.push(Raw::new("label", name, "genre", None));
        }
    }

    rows.extend(isfdb_translations(&document));
    rows.extend(isfdb_awards(&document));
    unique(rows)
}

fn isfdb_translations(document: &Html) -> Vec<Raw> {
    let mut rows = Vec::new();
    for table in select(document.root_element(), "table.variantscolumn") {
        if !select(table, "th").iter().any(|header| text(*header) == "Language") {
            continue;
        }
        for row in select(table, "tr") {
            rows.extend(isfdb_translation(row));
        }
    }
    rows
}

fn isfdb_translation(row: ElementRef) -> Vec<Raw> {
    let cells = select(row, "td");
    let [year_cell, language_cell, title_cell] = cells.as_slice() else {
        return Vec::new();
    };
    let Some(code) = language_code(&text(*language_cell)) else {
        return Vec::new();
    };
    let year = year_in(&text(*year_cell));
    let title = first_text(*title_cell, "a").unwrap_or_else(|| text(*title_cell));
    let mut rows = vec![Raw::new("title_translation", &title, code, year)];

    for tooltip in select(*year_cell, "span.tooltiptext") {
        if !text(tooltip).starts_with("Translated by") {
            continue;
        }
        for link in select(tooltip, "a") {
            rows.push(Raw::new("translator", &text(link), code, year));
        }
    }
    rows
}

fn isfdb_awards(document: &Html) -> Vec<Raw> {
    let boxes = select(document.root_element(), "div.ContentBox");
    let Some(awards) = boxes
        .into_iter()
        .find(|content| first_text(*content, "h3").as_deref() == Some("Awards"))
    else {
        return Vec::new();
    };

    let mut rows = Vec::new();
    for row in select(awards, "tr") {
        let cells = select(row, "td");
        let [place, award, ..] = cells.as_slice() else {
            continue;
        };
        let place = first_text(*place, "a").unwrap_or_default();
        let award = first_text(*award, "a").unwrap_or_default();
        let Some((year, name)) = award.split_once(' ') else {
            continue;
        };
        let detail = if place == "Win" || place == "1" { "won" } else { "nominated" };
        rows.push(Raw::new("award", name, detail, year_in(year)));
    }
    rows
}

pub fn isfdb_author(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let mut rows = Vec::new();
    for field in isfdb_fields(&document) {
        let value = field.value;
        match field.label.as_str() {
            "Legal Name" => rows.push(Raw::new("legal_name", &value, "", None)),
            "Birthplace" => rows.push(Raw::new("birthplace", &value, "", None)),
            "Birthdate" => rows.push(Raw::new("born", &value, "", year_in(&value))),
            "Date of Death" => rows.push(Raw::new("died", &value, "", year_in(&value))),
            "Language" => {
                let code = language_code(&value).unwrap_or("");
                rows.push(Raw::new("writing_language", code, "", None));
            }
            "Used These Alternate Names" => {
                rows.extend(isfdb_pseudonyms(&field.elements))
            }
            _ => {}
        }
    }
    unique(rows)
}

fn isfdb_pseudonyms(elements: &[ElementRef]) -> Vec<Raw> {
    elements
        .iter()
        .filter_map(|element| match element.value().name() {
            "a" => Some(text(*element)),
            _ => first_text(*element, "a"),
        })
        .map(|name| Raw::new("pseudonym", &name, "", None))
        .collect()
}

const CYRILLIC_LANGUAGES: [&str; 4] = ["ru", "uk", "be", "bg"];

pub fn fantlab_work(json: &str) -> Vec<Raw> {
    let Ok(work) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let year = work["work_year"].as_i64();
    let title = work["work_name"].as_str().unwrap_or("");
    rows.push(Raw::new("title_translation", title, "ru", year));

    for language in items(&work, "translations") {
        let code = language["lang_code"].as_str().unwrap_or("");
        if !CYRILLIC_LANGUAGES.contains(&code) {
            continue;
        }
        for translation in items(language, "translations") {
            for translator in items(translation, "translators") {
                let name = translator["name"].as_str().unwrap_or("");
                rows.push(Raw::new("translator", name, code, None));
            }
        }
    }

    for group in items(&work["classificatory"], "genre_group") {
        fantlab_genres(group, &mut rows);
    }

    for (key, detail) in [("win", "won"), ("nom", "nominated")] {
        for award in items(&work["awards"], key) {
            let english = award["award_name"].as_str().filter(|name| !name.is_empty());
            let name = english.or(award["award_rusname"].as_str()).unwrap_or("");
            rows.push(Raw::new("award", name, detail, award["contest_year"].as_i64()));
        }
    }
    unique(rows)
}

fn fantlab_genres(parent: &Value, rows: &mut Vec<Raw>) {
    for genre in items(parent, "genre") {
        if genre["percent"].as_f64().unwrap_or(0.0) >= 0.5 {
            rows.push(Raw::new(
                "label",
                genre["label"].as_str().unwrap_or(""),
                "genre",
                None,
            ));
        }
        fantlab_genres(genre, rows);
    }
}

pub fn doesthedogdie(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let css = r#"div.topicRowContainerContainer[data-answer="yes"] .name a"#;
    let rows = select(document.root_element(), css)
        .into_iter()
        .map(|link| Raw::new("label", &text(link), "content", None))
        .collect();
    unique(rows)
}

const RISK_CATEGORIES: [&str; 4] = [
    "Violence & Scariness",
    "Sex, Romance & Nudity",
    "Language",
    "Drinking, Drugs & Smoking",
];

pub fn commonsense(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let root = document.root_element();
    let mut rows = Vec::new();

    let words = clean(&text(root).to_lowercase());
    let words: Vec<&str> = words.split(' ').collect();
    let age = words.windows(2).find_map(|pair| {
        let digits = pair[1].strip_suffix('+')?;
        let valid =
            pair[0] == "age" && digits.chars().all(|digit| digit.is_ascii_digit());
        valid.then(|| digits.to_string())
    });
    if let Some(age) = age {
        rows.push(Raw::new("age", &age, "", None));
    }

    for rating in select(root, ".rating") {
        let Some(label) = first_text(rating, ".rating__label") else {
            continue;
        };
        let level =
            select(rating, r#".rating__score i.active:not([class="active"])"#).len();
        if RISK_CATEGORIES.contains(&label.as_str()) && level >= 3 {
            rows.push(Raw::new("label", &label, "content", None));
        }
    }
    unique(rows)
}

pub fn gradesaver_characters(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let rows = select(document.root_element(), "h2, h3")
        .into_iter()
        .map(text)
        .filter(|heading| heading.split(' ').count() <= 6)
        .filter(|heading| !["Study Guide", "Character List"].contains(&heading.as_str()))
        .filter(|heading| !heading.contains(" for "))
        .map(|heading| {
            let name = heading.split(" / ").next().unwrap_or("");
            Raw::new("main_character", name, "", None)
        })
        .collect();
    unique(rows)
}

pub fn litcharts_themes(html: &str) -> Vec<Raw> {
    let document = Html::parse_document(html);
    let rows = select(document.root_element(), "h3")
        .into_iter()
        .map(|heading| Raw::new("label", &text(heading), "theme", None))
        .collect();
    unique(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(rows: &[Raw], field: &str, value: &str, detail: &str) -> bool {
        rows.iter()
            .any(|row| row.field == field && row.value == value && row.detail == detail)
    }

    #[test]
    fn parse_goodreads_book() {
        let state = serde_json::json!({
            "Work:1": {"details": {
                "originalTitle": "Dune",
                "publicationTime": -144694800000_i64,
                "awardsWon": [{"name": "Hugo Award", "awardedAt": -126201600000_i64,
                    "designation": "WINNER"}],
                "places": [{"name": "Arrakis"}],
                "characters": [{"name": "Stilgar"}]
            }},
            "Series:a": {"title": "Dune"},
            "Book:1": {
                "titleComplete": "Dune (Dune, #1)",
                "description": "Set on <b>Arrakis</b>.",
                "bookSeries": [{"userPosition": "1", "series": {"__ref": "Series:a"}}],
                "bookGenres": [{"genre": {"name": "Science Fiction"}}],
                "details": {"numPages": 658, "language": {"name": "English"}}
            }
        });
        let data = serde_json::json!({"props": {"pageProps": {"apolloState": state}}});
        let html = format!(r#"<script id="__NEXT_DATA__">{data}</script>"#);
        let rows = goodreads_book(&html);

        assert!(has(&rows, "original_title", "Dune", ""));
        assert!(has(&rows, "first_published", "1965", ""));
        let award = rows.iter().find(|row| row.field == "award").unwrap();
        assert_eq!((award.detail.as_str(), award.year), ("won", Some(1966)));
        assert!(has(&rows, "series", "Dune", "1"));
        assert!(has(&rows, "label", "Science Fiction", "genre"));
        assert!(has(&rows, "original_language", "en", ""));
        assert!(has(&rows, "description", "Set on Arrakis.", ""));
        assert!(has(&rows, "setting_place", "Arrakis", ""));
    }

    #[test]
    fn parse_goodreads_author() {
        let html = r#"<script type="application/ld+json">
            {"@type": "Person", "birthDate": "October 08, 1920",
             "deathDate": "February 11, 1986", "birthPlace": "Tacoma"}</script>
            <div class="dataTitle">Genre</div>
            <div class="dataItem"><a href="/g">Science Fiction</a></div>"#;
        let rows = goodreads_author(html);

        let born = rows.iter().find(|row| row.field == "born").unwrap();
        assert_eq!(born.year, Some(1920));
        assert!(has(&rows, "birthplace", "Tacoma", ""));
        assert!(has(&rows, "label", "Science Fiction", "genre"));
    }

    #[test]
    fn parse_isfdb_title() {
        let html = r#"<div class="ContentBox"><b>Title:</b> Dune
            <br><b>Date:</b>  1965-12-01
            <br><b>Type:</b> NOVEL
            <br><b>Series:</b> <a href="/s">Dune</a>
            <br><b>Series Number:</b> 1
            <br><b>Language:</b> English
            <div class="notes"><b>Note:</b> Fixup.</div>
            <b>Current Tags:</b> <a>space opera</a> (4), <a>sand</a> (1)
            </div>
            <div class="ContentBox"><table class="variantscolumn">
            <tr><th>Year</th><th>Language</th><th>Title</th></tr>
            <tr><td><div class="tooltip">1967<sup>i</sup><span class="tooltiptext">
            Translated by <a href="/n">Wulf H. Bergner</a></span></div></td>
            <td>German</td><td><a href="/t">Der Wüstenplanet</a></td></tr>
            </table></div>
            <div class="ContentBox"><h3 class="contentheader">Awards</h3><table>
            <tr><th>Place</th><th>Year and Award</th><th>Category</th></tr>
            <tr><td><a class="bold">Win</a></td><td><a>1966 Hugo</a></td>
            <td><a>Best Novel</a></td></tr></table></div>"#;
        let rows = isfdb_title(html);

        assert!(has(&rows, "first_published", "1965", ""));
        assert!(has(&rows, "form", "novel", ""));
        assert!(has(&rows, "series", "Dune", "1"));
        assert!(has(&rows, "original_language", "en", ""));
        assert!(has(&rows, "label", "space opera", "genre"));
        assert!(!has(&rows, "label", "sand", "genre"));
        assert!(has(&rows, "title_translation", "Der Wüstenplanet", "de"));
        assert!(has(&rows, "translator", "Wulf H. Bergner", "de"));
        let award = rows.iter().find(|row| row.field == "award").unwrap();
        assert_eq!(
            (award.value.as_str(), award.detail.as_str(), award.year),
            ("Hugo", "won", Some(1966))
        );
    }

    #[test]
    fn parse_isfdb_author() {
        let html = r#"<div class="ContentBox"><ul>
            <li><b>Birthplace:</b> Racine, Wisconsin, USA
            <li><b>Birthdate:</b> 27 March 1962
            <li><b>Language:</b> English
            <li><b>Used These Alternate Names:</b>
            <div class="tooltip"><a>K. J.</a><span class="tooltiptext">x</span></div>,
            <a>Kem Antilles</a></ul></div>"#;
        let rows = isfdb_author(html);

        assert!(has(&rows, "birthplace", "Racine, Wisconsin, USA", ""));
        assert_eq!(rows.iter().find(|row| row.field == "born").unwrap().year, Some(1962));
        assert!(has(&rows, "writing_language", "en", ""));
        assert!(has(&rows, "pseudonym", "K. J.", ""));
        assert!(has(&rows, "pseudonym", "Kem Antilles", ""));
    }

    #[test]
    fn parse_fantlab_work() {
        let json = r#"{"work_name": "Дюна", "work_year": 1965,
            "translations": [{"lang_code": "ru", "translations": [
                {"translators": [{"name": "Юрий Соколов"}]}]},
                {"lang_code": "tr", "translations": [
                {"translators": [{"name": "Гёнюль Суверен"}]}]}],
            "classificatory": {"genre_group": [{"genre": [
                {"label": "Фантастика", "percent": 1.0,
                 "genre": [{"label": "Ислам", "percent": 0.3}]}]}]},
            "awards": {"win": [{"award_name": "Hugo Award", "contest_year": 1966}],
                       "nom": [{"award_name": "", "award_rusname": "Кольцо"}]}}"#;
        let rows = fantlab_work(json);

        let title = rows.iter().find(|row| row.field == "title_translation").unwrap();
        assert_eq!((title.value.as_str(), title.detail.as_str()), ("Дюна", "ru"));
        assert!(has(&rows, "translator", "Юрий Соколов", "ru"));
        assert!(!rows.iter().any(|row| row.value == "Гёнюль Суверен"));
        assert!(has(&rows, "label", "Фантастика", "genre"));
        assert!(!has(&rows, "label", "Ислам", "genre"));
        assert!(has(&rows, "award", "Hugo Award", "won"));
        assert!(has(&rows, "award", "Кольцо", "nominated"));
    }

    #[test]
    fn parse_doesthedogdie() {
        let html = r#"
            <div class="topicRowContainerContainer" data-answer="yes">
            <div class="name"><a>Does someone die?</a></div></div>
            <div class="topicRowContainerContainer" data-answer="no">
            <div class="name"><a>Does the dog die?</a></div></div>"#;
        let rows = doesthedogdie(html);

        assert_eq!(rows, vec![Raw::new("label", "Does someone die?", "content", None)]);
    }

    #[test]
    fn parse_commonsense() {
        let html = r#"<span class="rating__age"> age 15+ </span>
            <button class="rating">
            <span class="rating__label">Violence &amp; Scariness</span>
            <span class="rating__score"><i class="active"></i><i class="icon active"></i>
            <i class="icon active"></i><i class="icon active"></i><i class="icon"></i>
            </span>
            </button>
            <button class="rating"><span class="rating__label">Language</span>
            <span class="rating__score"><i class="active"></i><i class="icon active"></i>
            <i class="icon active"></i><i class="icon"></i></span></button>"#;
        let rows = commonsense(html);

        assert!(has(&rows, "age", "15", ""));
        assert!(has(&rows, "label", "Violence & Scariness", "content"));
        assert!(!has(&rows, "label", "Language", "content"));
    }

    #[test]
    fn parse_gradesaver_characters() {
        let html = "<h2>Character List</h2>\
            <h2>Paul Atreides / Paul-Muad&#39;Dib / Usul</h2>\
            <h2>Count Hasimir Fenring and Lady Margot Fenring</h2>\
            <h3>Essays for Dune</h3>";
        let rows = gradesaver_characters(html);

        assert_eq!(rows, vec![Raw::new("main_character", "Paul Atreides", "", None)]);
    }

    #[test]
    fn parse_litcharts_themes() {
        let html = "<h3 class='title'>Power and Violence</h3><h3>Free Will and Fate</h3>";
        let rows = litcharts_themes(html);

        assert!(has(&rows, "label", "Power and Violence", "theme"));
        assert!(has(&rows, "label", "Free Will and Fate", "theme"));
    }

    #[test]
    fn parse_empty_input() {
        for parser in [
            goodreads_book,
            goodreads_author,
            isfdb_title,
            isfdb_author,
            fantlab_work,
            doesthedogdie,
            commonsense,
            gradesaver_characters,
            litcharts_themes,
        ] {
            assert!(parser("").is_empty());
            assert!(parser("<html><b>x</b>{").is_empty());
        }
    }
}

#[cfg(test)]
mod goodreads_author_tests {
    use super::*;

    #[test]
    fn reads_the_full_hidden_influence_list() {
        let html = r#"<div class="dataTitle">Influences</div><div class="dataItem">
            <span id="freeTextContainer1"><a href="/a/1">Thomas</a> ...</span>
            <span id="freeText1" style="display:none"><a href="/a/1">Thomas Hardy</a>,
            <a href="/a/2">Ernest Hemingway</a></span><a href="/more">...more</a></div>"#;
        let names: Vec<String> =
            goodreads_author(html).into_iter().map(|raw| raw.value).collect();
        assert_eq!(names, ["Thomas Hardy", "Ernest Hemingway"]);
    }
}

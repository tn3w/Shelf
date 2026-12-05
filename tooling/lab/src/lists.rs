use scraper::{ElementRef, Html, Selector};

pub struct List {
    pub name: &'static str,
    pub url: &'static str,
    pub first: u32,
    pub last: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub title: String,
    pub author: String,
    pub award: String,
    pub result: String,
    pub year: Option<i64>,
    pub category: String,
}

const fn page(name: &'static str, url: &'static str) -> List {
    List { name, url, first: 0, last: 0 }
}

const fn sfadb(name: &'static str, url: &'static str) -> List {
    page(name, url)
}

const SFADB: &str = "https://www.sfadb.com/";
const CWA: &str =
    "https://thecwa.co.uk/past-winners/page/{n}/?past_winners_awards%5B0%5D=gold";
const NATIONAL: &str =
    "https://www.nationalbook.org/awards-prizes/national-book-awards-{n}/?cat=fiction";
const GOODREADS: &str = "https://www.goodreads.com/choiceawards/best-";

pub const LISTS: &[List] = &[
    sfadb("Nebula Award", "Nebula_Awards_All_Nominees"),
    sfadb("Locus Award", "Locus_Awards_All_Nominees"),
    sfadb("World Fantasy Award", "World_Fantasy_Awards_All_Nominees"),
    sfadb("Arthur C. Clarke Award", "Arthur_C_Clarke_Award_All_Nominees"),
    sfadb("Bram Stoker Award", "Bram_Stoker_Awards_All_Nominees"),
    sfadb("Philip K. Dick Award", "Philip_K_Dick_Award_All_Nominees"),
    sfadb("BSFA Award", "British_SF_Association_Awards_All_Nominees"),
    sfadb("Mythopoeic Award", "Mythopoeic_Awards_All_Nominees"),
    sfadb("Shirley Jackson Award", "Shirley_Jackson_Awards_All_Nominees"),
    sfadb("Theodore Sturgeon Award", "Theodore_Sturgeon_Memorial_Award_All_Nominees"),
    sfadb("Prometheus Award", "Prometheus_Awards_All_Nominees"),
    sfadb("Sidewise Award", "Sidewise_Awards_All_Nominees"),
    sfadb("British Fantasy Award", "British_Fantasy_Awards_All_Nominees"),
    sfadb("Ditmar Award", "Ditmar_Awards_All_Nominees"),
    sfadb("Aurealis Award", "Aurealis_Awards_All_Nominees"),
    List { name: "National Book Award", url: NATIONAL, first: 1987, last: 2026 },
    List {
        name: "National Book Critics Circle Award",
        url: "https://www.bookcritics.org/past-awards/{n}/",
        first: 1985,
        last: 2024,
    },
    page("Carnegie Medal", "https://carnegies.co.uk/archive/writing-winners/"),
    page(
        "Carnegie Medal for Illustration",
        "https://carnegies.co.uk/archive/illustration-winners/",
    ),
    page(
        "CWA Gold Dagger",
        "https://thecwa.co.uk/past-winners/?past_winners_awards%5B0%5D=gold",
    ),
    List { name: "CWA Gold Dagger", url: CWA, first: 2, last: 16 },
    List { name: "CWA Ian Fleming Steel Dagger", url: CWA, first: 1, last: 8 },
    List { name: "CWA Gold Dagger for Non-Fiction", url: CWA, first: 1, last: 8 },
    List { name: "CWA International Dagger", url: CWA, first: 1, last: 8 },
    List { name: "CWA Historical Dagger", url: CWA, first: 1, last: 8 },
    List { name: "CWA John Creasey New Blood Dagger", url: CWA, first: 1, last: 8 },
    List {
        name: "Deutscher Buchpreis",
        url: "https://www.deutscher-buchpreis.de/archiv/jahr/{n}/",
        first: 2005,
        last: 2026,
    },
    List {
        name: "Goodreads Choice Award",
        url: "fiction-books-{n}",
        first: 2011,
        last: 2026,
    },
    List {
        name: "Goodreads Choice Award",
        url: "fantasy-books-{n}",
        first: 2011,
        last: 2026,
    },
    page("BBC Big Read", "https://www.bbc.co.uk/arts/bigread/top100.shtml"),
    page("BBC Big Read", "https://www.bbc.co.uk/arts/bigread/top100_2.shtml"),
];

const DAGGERS: [(&str, &str); 6] = [
    ("CWA Gold Dagger", "gold"),
    ("CWA Ian Fleming Steel Dagger", "ian-fleming-steel"),
    ("CWA Gold Dagger for Non-Fiction", "gold-non-fiction"),
    ("CWA International Dagger", "international"),
    ("CWA Historical Dagger", "historical"),
    ("CWA John Creasey New Blood Dagger", "john-creasey"),
];

fn address(list: &List) -> String {
    let dagger = DAGGERS.iter().find(|(name, _)| *name == list.name);
    if let Some((_, slug)) = dagger.filter(|_| list.url == CWA) {
        return format!("{CWA}{slug}");
    }
    match list.url {
        url if url.ends_with("_All_Nominees") => format!("{SFADB}{url}"),
        url if url.contains("-books-") && !url.starts_with("http") => {
            format!("{GOODREADS}{url}")
        }
        url => url.to_string(),
    }
}

pub fn pages() -> Vec<(&'static str, String)> {
    let mut pages = Vec::new();
    for list in LISTS {
        let url = address(list);
        if list.first == 0 {
            pages.push((list.name, url));
            continue;
        }
        for number in list.first..=list.last {
            pages.push((list.name, url.replace("{n}", &number.to_string())));
        }
    }
    pages
}

pub fn parse(name: &str, body: &str) -> Vec<Entry> {
    let document = Html::parse_document(body);
    let root = document.root_element();
    let entries = match name {
        "Nebula Award"
        | "Locus Award"
        | "World Fantasy Award"
        | "Arthur C. Clarke Award"
        | "Bram Stoker Award"
        | "Philip K. Dick Award"
        | "BSFA Award"
        | "Mythopoeic Award"
        | "Shirley Jackson Award"
        | "Theodore Sturgeon Award"
        | "Prometheus Award"
        | "Sidewise Award"
        | "British Fantasy Award"
        | "Ditmar Award"
        | "Aurealis Award" => nominees(root),
        "National Book Award" => national_book(root),
        "National Book Critics Circle Award" => critics_circle(root),
        "Carnegie Medal" | "Carnegie Medal for Illustration" => carnegie(root),
        name if name.starts_with("CWA ") => dagger(root),
        "Deutscher Buchpreis" => buchpreis(root),
        "Goodreads Choice Award" => goodreads(root),
        "BBC Big Read" => big_read(root),
        _ => Vec::new(),
    };
    let award = name.to_string();
    entries.into_iter().map(|entry| Entry { award: award.clone(), ..entry }).collect()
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

fn first(element: ElementRef, css: &str) -> Option<String> {
    select(element, css).into_iter().map(text).find(|found| !found.is_empty())
}

fn joined(element: ElementRef, css: &str) -> String {
    clean(&select(element, css).into_iter().map(text).collect::<Vec<_>>().join(" "))
}

fn year_in(text: &str) -> Option<i64> {
    text.split(|character: char| !character.is_ascii_digit())
        .filter(|part| part.len() == 4)
        .filter_map(|part| part.parse().ok())
        .find(|year| (1800..2100).contains(year))
}

fn cut<'a>(text: &'a str, markers: &[&str]) -> &'a str {
    markers.iter().fold(text, |rest, marker| rest.split(marker).next().unwrap_or(rest))
}

fn result(status: &str) -> &'static str {
    let status = status.to_lowercase();
    if status.contains("win") {
        return "won";
    }
    if ["short", "finalist", "honor"].iter().any(|word| status.contains(word)) {
        return "shortlisted";
    }
    if status.contains("long") {
        return "longlisted";
    }
    "nominated"
}

fn authors(text: &str) -> Vec<String> {
    let text = clean(text);
    let text = text.strip_prefix("by ").or(text.strip_prefix("By ")).unwrap_or(&text);
    let text = cut(text, &[" (", " [", ", translated", " translated by", ", edited"]);
    text.split(" & ")
        .flat_map(|part| part.split(" and "))
        .map(|author| author.trim_matches([' ', ',', ';', ':']).to_string())
        .filter(|author| !author.is_empty())
        .collect()
}

fn entries(
    title: &str,
    author: &str,
    status: &str,
    year: Option<i64>,
    category: &str,
) -> Vec<Entry> {
    let title = clean(title);
    let title = cut(&title, &[" (", " ["]).trim_matches([' ', ',', '"', '“', '”', '(']);
    if title.is_empty() {
        return Vec::new();
    }

    authors(author)
        .into_iter()
        .map(|author| Entry {
            title: title.to_string(),
            author,
            award: String::new(),
            result: status.to_string(),
            year,
            category: clean(category),
        })
        .collect()
}

fn inverted(name: &str) -> String {
    match name.split(", ").collect::<Vec<_>>().as_slice() {
        [last, given] => format!("{given} {last}"),
        [last, given, suffix] => format!("{given} {last} {suffix}"),
        _ => name.to_string(),
    }
}

fn nominees(root: ElementRef) -> Vec<Entry> {
    let mut found = Vec::new();

    for block in select(root, ".nomineeblock") {
        let Some(name) = first(block, ".nominee a[href]") else {
            continue;
        };
        let author = inverted(&name);
        let mut year = None;
        for item in select(block, ".dateleftindent, .titlemid") {
            let line = text(item);
            let Some(title) = first(item, "b") else {
                year = year_in(&line).or(year);
                continue;
            };
            let parts: Vec<&str> = line.split('—').map(str::trim).collect();
            let category = if parts.len() > 2 { parts[1] } else { "" };
            let status = result(parts.last().unwrap_or(&""));
            found.extend(entries(&title, &author, status, year, category));
        }
    }

    found
}

fn national_book(root: ElementRef) -> Vec<Entry> {
    let year = first(root, "title").and_then(|title| year_in(&title));
    let category = &first(root, ".category-winner.is-active").unwrap_or_default();
    let groups = [
        (".winner-book-item", "h1", "h2", "won"),
        (".finalist-books figure", "h1", "h2", "shortlisted"),
        (".long-list figure", "figcaption", ".author", "longlisted"),
    ];

    groups
        .into_iter()
        .flat_map(|(item, title, author, status)| {
            select(root, item).into_iter().flat_map(move |book| {
                let title = first(book, title).unwrap_or_default();
                let author = first(book, author).unwrap_or_default();
                entries(&title, &author, status, year, category)
            })
        })
        .collect()
}

fn critics_circle(root: ElementRef) -> Vec<Entry> {
    let year = first(root, "title").and_then(|title| year_in(&title));
    let mut heading = String::new();
    let mut found = Vec::new();

    for item in select(root, ".entry-content h3, .entry-content li") {
        if item.value().name() == "h3" {
            heading = text(item);
            continue;
        }
        let status = item.value().attr("class").unwrap_or(&heading);
        let category = heading
            .rsplit_once(' ')
            .filter(|(_, last)| {
                last.starts_with("Winner") || last.starts_with("Finalist")
            })
            .map_or(heading.as_str(), |(rest, _)| rest);
        let title = joined(item, "em");
        let line = text(item);
        let author = line.split(',').next().unwrap_or_default();
        found.extend(entries(&title, author, result(status), year, category));
    }

    found
}

fn lines(root: ElementRef, css: &str) -> Vec<(String, String, String)> {
    let mut found = Vec::new();

    for block in select(root, css) {
        for piece in block.inner_html().split("<br>") {
            let fragment = Html::parse_fragment(piece);
            let line = text(fragment.root_element());
            let title = joined(fragment.root_element(), "strong, b");
            let Some((before, after)) =
                line.split_once(&title).filter(|_| !title.is_empty())
            else {
                continue;
            };
            found.push((before.to_string(), title, after.to_string()));
        }
    }

    found
}

fn carnegie(root: ElementRef) -> Vec<Entry> {
    lines(root, "p")
        .into_iter()
        .flat_map(|(before, title, _)| {
            let year = year_in(&before);
            let author = before.trim_start_matches(|character: char| {
                character.is_ascii_digit() || character == ' '
            });
            entries(&title, author, "won", year, "")
        })
        .collect()
}

fn big_read(root: ElementRef) -> Vec<Entry> {
    lines(root, "div.whiteText")
        .into_iter()
        .flat_map(|(_, title, after)| entries(&title, &after, "listed", Some(2003), ""))
        .collect()
}

fn dagger(root: ElementRef) -> Vec<Entry> {
    let mut found = Vec::new();

    for article in select(root, "article") {
        let (Some(title), Some(details)) =
            (first(article, "h2"), select(article, "p").pop())
        else {
            continue;
        };
        let parts: Vec<String> =
            details.text().map(clean).filter(|part| !part.is_empty()).collect();
        let [author, category, outcome, ..] = parts.as_slice() else {
            continue;
        };
        let (year, status) = outcome.split_once(" | ").unwrap_or((outcome, ""));
        found.extend(entries(&title, author, result(status), year_in(year), category));
    }

    found
}

fn buchpreis(root: ElementRef) -> Vec<Entry> {
    let year = first(root, "h1").and_then(|heading| year_in(&heading));
    let books: Vec<(String, String, String)> = select(root, "section[id^='book-']")
        .into_iter()
        .map(|book| {
            let id = format!("#{}", book.value().id().unwrap_or_default());
            let title = first(book, "h3").unwrap_or_default();
            let author = first(book, "a[href*='/archiv/autor/']").unwrap_or_default();
            (id, title, author)
        })
        .collect();
    let mut found = Vec::new();

    if let Some(winner) = first(root, ".row--intro__content h2") {
        let author =
            books.iter().find(|book| book.1 == winner).map(|book| book.2.as_str());
        found.extend(entries(&winner, author.unwrap_or_default(), "won", year, ""));
    }

    for (list, status) in [("#shortlist", "shortlisted"), ("#longlist", "longlisted")] {
        for link in select(root, &format!("{list} a[href^='#book-']")) {
            let href = link.value().attr("href").unwrap_or_default();
            let Some((_, title, author)) = books.iter().find(|book| book.0 == href)
            else {
                continue;
            };
            found.extend(entries(title, author, status, year, ""));
        }
    }

    found
}

fn goodreads(root: ElementRef) -> Vec<Entry> {
    let heading = first(root, "title").unwrap_or_default();
    let year = year_in(&heading);
    let category = heading.split(" 20").next().unwrap_or_default();
    let winner = first(root, "a.winningTitle").unwrap_or_default();

    select(root, ".pollAnswer__bookLink img")
        .into_iter()
        .filter_map(|image| image.value().attr("alt")?.rsplit_once(" by "))
        .flat_map(|(title, author)| {
            let status = if clean(title) == winner { "won" } else { "nominated" };
            entries(title, author, status, year, category)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, body: &str, title: &str) -> Entry {
        let entries = parse(name, body);
        entries.into_iter().find(|entry| entry.title == title).expect("entry")
    }

    #[test]
    fn empty_input_gives_nothing() {
        for list in LISTS {
            assert!(parse(list.name, "").is_empty());
        }
        assert!(parse("Unknown", "<p>x</p>").is_empty());
    }

    #[test]
    fn sfadb_reads_inverted_authors_and_results() {
        let body = r#"<div class="nomineeblock"><div class="nominee">
            <a name="Frank_Herbert"> </a><a href="Frank_Herbert">Herbert, Frank</a></div>
            <div class="dateleftindent"><a href="Nebula_Awards_1966">1966</a>: </div>
            <div class="titlemid"> <b>Dune</b> &#0151; novel &#0151;
            <span class="win">winner</span></div></div>"#;
        let entry = found("Nebula Award", body, "Dune");
        assert_eq!(entry.author, "Frank Herbert");
        assert_eq!((entry.result.as_str(), entry.year), ("won", Some(1966)));
        assert_eq!(
            (entry.category.as_str(), entry.award.as_str()),
            ("novel", "Nebula Award")
        );
    }

    #[test]
    fn national_book_reads_winner_and_longlist() {
        let body = r#"<title>National Book Awards 1960 - National Book Foundation</title>
            <a class="category-winner is-active">Fiction</a>
            <div class="winner-book-item"><h1><a>Goodbye, Columbus</a></h1>
            <h2>Philip Roth</h2></div><div class="long-list"><figure>
            <figcaption><a>The Most</a></figcaption><p class="author">Jessica Anthony</p>
            </figure></div>"#;
        let entry = found("National Book Award", body, "Goodbye, Columbus");
        assert_eq!(
            (entry.author.as_str(), entry.result.as_str()),
            ("Philip Roth", "won")
        );
        assert_eq!(found("National Book Award", body, "The Most").result, "longlisted");
    }

    #[test]
    fn critics_circle_reads_both_layouts() {
        let body = r#"<title>1985 - National Book Critics Circle</title>
            <div class="entry-content"><h3>Fiction Finalists</h3>
            <ul><li>Don DeLillo, <em>White Noise (</em>Viking)</li></ul><h3>Fiction</h3>
            <ul><li class="Winner">Hisham Matar, <em>My Friends</em> (Random House)</li>
            </ul></div>"#;
        let entry = found("National Book Critics Circle Award", body, "White Noise");
        assert_eq!(
            (entry.author.as_str(), entry.result.as_str()),
            ("Don DeLillo", "shortlisted")
        );
        assert_eq!(entry.category, "Fiction");
        assert_eq!(
            found("National Book Critics Circle Award", body, "My Friends").result,
            "won"
        );
    }

    #[test]
    fn carnegie_reads_split_titles() {
        let body = "<p>2008 Philip Reeve, <strong><em>Here Lies Arthur</em></strong>,\
            Scholastic\
            <br>2007 Meg Rosoff, <strong><em>Just in</em></strong> <strong><em>Case</em>\
            </strong>, Penguin</p>";
        let entry = found("Carnegie Medal", body, "Just in Case");
        assert_eq!((entry.author.as_str(), entry.year), ("Meg Rosoff", Some(2007)));
    }

    #[test]
    fn big_read_reads_ranked_lines() {
        let body = concat!(
            r#"<div class="whiteText">1. <a name="x"></a><strong>The Lord of the Rings"#,
            "\n</strong>, JRR Tolkien<br>68. <b>Good Omens</b>, ",
            "Terry Pratchett and Neil Gaiman</div>"
        );
        assert_eq!(
            found("BBC Big Read", body, "The Lord of the Rings").author,
            "JRR Tolkien"
        );
        assert_eq!(parse("BBC Big Read", body).len(), 3);
    }

    #[test]
    fn dagger_reads_year_and_accolade() {
        let body = "<article><h2>A Long Way to Shiloh</h2><p> Lionel Davidson<br>\
            Gold Dagger\
            <br>1966 | Winner<br>Gollancz<br></p></article>";
        let entry = found("CWA Gold Dagger", body, "A Long Way to Shiloh");
        assert_eq!((entry.author.as_str(), entry.year), ("Lionel Davidson", Some(1966)));
        assert_eq!(
            (entry.result.as_str(), entry.category.as_str()),
            ("won", "Gold Dagger")
        );
    }

    #[test]
    fn buchpreis_reads_winner_and_lists() {
        let body = r##"<h1 class="bold">2024</h1><article class="row--intro__content">
            <h2 class="bold">Heilung</h2></article><section id="shortlist">
            <a href="#book-414">x</a></section><section id="book-414"><h3>Heilung</h3>
            <a href="/archiv/autor/1-kaleyta/">Timon Karl Kaleyta</a></section>"##;
        let entries = parse("Deutscher Buchpreis", body);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (entries[0].author.as_str(), entries[0].year),
            ("Timon Karl Kaleyta", Some(2024))
        );
        assert_eq!(entries[1].result, "shortlisted");
    }

    #[test]
    fn goodreads_reads_winner_and_nominees() {
        let body = r#"<title>Readers' Favorite Fiction 2024 — Goodreads</title>
            <a class="winningTitle">The Wedding People</a>
            <a class="pollAnswer__bookLink">
            <img alt="The Wedding People by Alison Espach"></a>
            <a class="pollAnswer__bookLink"><img alt="Intermezzo by Sally Rooney"></a>"#;
        let entry = found("Goodreads Choice Award", body, "The Wedding People");
        assert_eq!((entry.result.as_str(), entry.year), ("won", Some(2024)));
        assert_eq!(entry.category, "Readers' Favorite Fiction");
        assert_eq!(
            found("Goodreads Choice Award", body, "Intermezzo").result,
            "nominated"
        );
    }
}

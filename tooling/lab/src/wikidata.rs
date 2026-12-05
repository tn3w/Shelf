use crate::db::Db;
use crate::parse::Raw;
use crate::research::normalize;
use rusqlite::params;
use std::time::Duration;

const ENDPOINT: &str = "https://qlever.dev/api/wikidata";

const PREFIXES: &str = "PREFIX wdt: <http://www.wikidata.org/prop/direct/>
PREFIX p: <http://www.wikidata.org/prop/>
PREFIX ps: <http://www.wikidata.org/prop/statement/>
PREFIX pq: <http://www.wikidata.org/prop/qualifier/>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX schema: <http://schema.org/>";

const BOOKS: &str = "{ SELECT DISTINCT ?book WHERE {
  { ?book wdt:P8383 [] } UNION { ?book wdt:P1274 [] } UNION { ?book wdt:P1085 [] }
  UNION { ?book wdt:P648 ?openlibrary FILTER(STRENDS(?openlibrary, \"W\")) } } }";

const BOOK_PROPERTIES: &[&str] = &[
    "P50", "P648", "P8383", "P1274", "P1085", "P7439", "P13888", "P9818", "P1476",
    "P407", "P577", "P136", "P921", "P674", "P840", "P155", "P156", "P110", "P31",
    "P14395", "P6839", "P10386", "P2191", "P5571", "P7823", "P11149", "P4087", "P10319",
    "P7937", "P3631", "P14959", "P8619",
];

const AUTHOR_PROPERTIES: &[&str] = &[
    "P569", "P570", "P19", "P20", "P27", "P106", "P69", "P737", "P135", "P1412", "P742",
    "P2963", "P1233", "P5357", "P648", "P8504", "P10387", "P2191", "P11870", "P2607",
    "P5570", "P11357", "P5341", "P5343", "P3630", "P12430", "P7836", "P14412", "P5491",
    "P9307", "P5714", "P5408", "P3154",
];

const LANGUAGES: &str =
    "\"en\", \"de\", \"fr\", \"es\", \"it\", \"nl\", \"pt\", \"pl\", \"ru\", \"mul\"";

const ISO_CODES: &[(&str, &str)] = &[
    ("Q1860", "en"),
    ("Q7976", "en"),
    ("Q7979", "en"),
    ("Q188", "de"),
    ("Q150", "fr"),
    ("Q1321", "es"),
    ("Q652", "it"),
    ("Q7411", "nl"),
    ("Q5146", "pt"),
    ("Q809", "pl"),
    ("Q7737", "ru"),
    ("Q5287", "ja"),
    ("Q7850", "zh"),
    ("Q9027", "sv"),
    ("Q9035", "da"),
    ("Q9043", "no"),
    ("Q1412", "fi"),
    ("Q9056", "cs"),
];

const ADAPTATION_KINDS: &[(&str, &str)] = &[
    ("Q11424", "film"),
    ("Q5398426", "tv"),
    ("Q1259759", "tv"),
    ("Q21191270", "tv"),
    ("Q7889", "game"),
    ("Q2743", "stage"),
    ("Q25379", "stage"),
    ("Q1004", "comic"),
    ("Q725377", "comic"),
    ("Q1555508", "radio"),
    ("Q2635894", "audio-drama"),
];

const WORK_FACTS: &[(&str, &str, &str)] = &[
    ("label", "P136", "genre"),
    ("label", "P921", "genre"),
    ("main_character", "P674", ""),
    ("setting_place", "P840", ""),
    ("related_work", "P155", "prequel"),
    ("related_work", "P156", "sequel"),
    ("illustrator", "P110", ""),
];

const AUTHOR_FACTS: &[(&str, &str)] = &[
    ("birthplace", "P19"),
    ("deathplace", "P20"),
    ("nationality", "P27"),
    ("occupation", "P106"),
    ("education", "P69"),
    ("influence", "P737"),
    ("movement", "P135"),
];

const WORK_LINKS: &[(&str, &str)] = &[
    ("goodreads", "P8383"),
    ("isfdb", "P1274"),
    ("fantlab", "P7439"),
    ("doesthedogdie", "P13888"),
    ("librarything", "P1085"),
    ("enwiki", "enwiki"),
    ("lubimyczytac", "P14395"),
    ("tvtropes", "P6839"),
    ("databazeknih", "P10386"),
    ("vegetti", "P2191"),
    ("noosfere", "P5571"),
];

const AUTHOR_LINKS: &[(&str, &str)] = &[
    ("enwiki", "enwiki"),
    ("goodreads_author", "P2963"),
    ("isfdb_author", "P1233"),
    ("sfe", "P5357"),
    ("sfadb", "P8504"),
    ("databazeknih_author", "P10387"),
    ("vegetti_author", "P2191"),
    ("litencyc", "P11870"),
];

pub fn schema(db: &Db) {
    db.connection()
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS wd (item TEXT, property TEXT, value TEXT,
             detail TEXT);
             CREATE INDEX IF NOT EXISTS wd_item ON wd (item);
             CREATE INDEX IF NOT EXISTS wd_property_value ON wd (property, value);
             CREATE TABLE IF NOT EXISTS wd_label (item TEXT, language TEXT, label TEXT);
             CREATE UNIQUE INDEX IF NOT EXISTS wd_label_item ON wd_label (item,
              language);
             CREATE TABLE IF NOT EXISTS wd_description (item TEXT, language TEXT,
              text TEXT, UNIQUE (item, language));",
        )
        .expect("wikidata schema");
}

fn authors() -> String {
    format!("{{ SELECT DISTINCT ?author WHERE {{ {BOOKS} ?book wdt:P50 ?author }} }}")
}

fn plain(set: &str, subject: &str, properties: &[&str]) -> String {
    let list: Vec<String> =
        properties.iter().map(|property| format!("wdt:{property}")).collect();
    format!(
        "{set} VALUES ?property {{ {} }} ?{subject} ?property ?value BIND(?{subject}
         AS ?item)",
        list.join(" ")
    )
}

fn qualified(
    set: &str,
    subject: &str,
    property: &str,
    qualifier: &str,
    year: bool,
) -> String {
    let detail = if year { "YEAR(?qualifier)" } else { "?qualifier" };
    format!(
        "{set} ?{subject} p:{property} ?statement . ?statement ps:{property} ?value .
         OPTIONAL {{ ?statement pq:{qualifier} ?qualifier BIND({detail} AS ?detail) }}
         BIND(?{subject} AS ?item) BIND(\"{property}\" AS ?property)"
    )
}

fn sitelink(site: &str, property: &str) -> String {
    format!(
        "{BOOKS} ?article schema:about ?book ; schema:isPartOf <https://{site}/> ;
         schema:name ?value BIND(?book AS ?item) BIND(\"{property}\" AS ?property)"
    )
}

fn bodies() -> Vec<String> {
    let authors = authors();
    let book_claims =
        BOOK_PROPERTIES.iter().map(|property| plain(BOOKS, "book", &[property]));
    let author_claims =
        AUTHOR_PROPERTIES.iter().map(|property| plain(&authors, "author", &[property]));
    let mut bodies: Vec<String> = book_claims.chain(author_claims).collect();
    bodies.extend([
        qualified(BOOKS, "book", "P179", "P1545", false),
        qualified(BOOKS, "book", "P166", "P585", true),
        qualified(BOOKS, "book", "P1411", "P585", true),
        format!(
            "{BOOKS} ?value wdt:P144 ?book BIND(?book AS ?item) BIND(\"adaptation\"
             AS ?property)"
        ),
        format!(
            "{{ SELECT DISTINCT ?adaptation WHERE {{ {BOOKS} ?adaptation wdt:P144
             ?book }} }}
             VALUES ?property {{ wdt:P31 wdt:P577 }} ?adaptation ?property ?value
             BIND(?adaptation AS ?item)"
        ),
        sitelink("en.wikipedia.org", "enwiki"),
        sitelink("de.wikipedia.org", "dewiki"),
        sitelink("fr.wikipedia.org", "frwiki"),
        qualified(&authors, "author", "P166", "P585", true),
    ]);
    bodies
}

fn descriptions_query(set: &str, subject: &str) -> String {
    format!(
        "{PREFIXES}\nSELECT ?item ?language ?text WHERE {{ {set}
           ?{subject} schema:description ?text BIND(LANG(?text) AS ?language)
           FILTER(?language IN ({LANGUAGES})) BIND(?{subject} AS ?item) }}"
    )
}

fn claims_query(body: &str) -> String {
    format!("{PREFIXES}\nSELECT ?item ?property ?value ?detail WHERE {{ {body} }}")
}

fn labels_query(body: &str) -> String {
    format!(
        "{PREFIXES}\nSELECT ?entity ?language ?label WHERE {{
           {{ SELECT DISTINCT ?entity WHERE {{
             {{ {body} BIND(?item AS ?entity) }} UNION {{ {body} BIND(?value AS
              ?entity) }}
           }} }}
           ?entity rdfs:label ?label BIND(LANG(?label) AS ?language)
           FILTER(?language IN ({LANGUAGES}))
         }}"
    )
}

pub fn term(raw: &str) -> String {
    if let Some(iri) = raw.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) {
        return iri.rsplit('/').next().unwrap_or(iri).to_string();
    }

    let Some(rest) = raw.strip_prefix('"') else {
        let date = raw.split_once('T').filter(|_| raw.ends_with('Z'));
        return date.map_or(raw, |(day, _)| day).to_string();
    };

    let (text, suffix) = rest.rsplit_once('"').unwrap_or((rest, ""));
    if suffix.contains("dateTime") {
        return text.split('T').next().unwrap_or(text).to_string();
    }

    text.replace("\\\"", "\"").replace("\\\\", "\\")
}

async fn run(client: &reqwest::Client, query: &str) -> Result<Vec<Vec<String>>, String> {
    let mut error = String::new();
    for attempt in 0..8 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }

        match fetch(client, query).await {
            Ok(text) => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                return Ok(rows(&text));
            }
            Err(message) => error = message,
        }
    }
    Err(error)
}

async fn fetch(client: &reqwest::Client, query: &str) -> Result<String, String> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("query", query)
        .finish();
    let response = client
        .post(ENDPOINT)
        .header("Accept", "text/tab-separated-values")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|error| error.to_string())?;

    let status = response.status();
    let text = response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(format!("{status}: {}", text.chars().take(500).collect::<String>()));
    }
    Ok(text)
}

fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines().skip(1).map(|line| line.split('\t').map(term).collect()).collect()
}

fn insert_labels(db: &Db, rows: &[Vec<String>]) -> Result<(), String> {
    insert_texts(db, "wd_label_new", rows)
}

fn insert_texts(db: &Db, table: &str, rows: &[Vec<String>]) -> Result<(), String> {
    let mut connection = db.connection();
    let transaction = connection.transaction().map_err(|error| error.to_string())?;
    {
        let mut statement = transaction
            .prepare(&format!("INSERT OR IGNORE INTO {table} VALUES (?1, ?2, ?3)"))
            .map_err(|error| error.to_string())?;
        for row in rows.iter().filter(|row| row.len() == 3) {
            let parameters = rusqlite::params_from_iter(row.iter());
            statement.execute(parameters).map_err(|error| error.to_string())?;
        }
    }
    transaction.commit().map_err(|error| error.to_string())
}

pub async fn load(db: &Db) -> Result<usize, String> {
    schema(db);
    db.connection()
        .execute_batch(
            "DROP TABLE IF EXISTS wd_new; DROP TABLE IF EXISTS wd_label_new;
             CREATE TABLE wd_new (item TEXT, property TEXT, value TEXT, detail TEXT);
             CREATE TABLE wd_label_new (item TEXT, language TEXT, label TEXT,
               UNIQUE (item, language));
             DROP TABLE IF EXISTS wd_description_new;
             CREATE TABLE wd_description_new (item TEXT, language TEXT, text TEXT,
               UNIQUE (item, language));",
        )
        .map_err(|error| error.to_string())?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(1000))
        .build()
        .map_err(|error| error.to_string())?;

    let mut total = 0;
    for body in bodies() {
        let mut claims = run(&client, &claims_query(&body)).await?;
        for row in &mut claims {
            row.resize(4, String::new());
        }
        insert_claims(db, &claims)?;
        total += claims.len();

        let labels = run(&client, &labels_query(&body)).await?;
        insert_labels(db, &labels)?;
        total += labels.len();
    }

    for (set, subject) in [(BOOKS.to_string(), "book"), (authors(), "author")] {
        let rows = run(&client, &descriptions_query(&set, subject)).await?;
        insert_texts(db, "wd_description_new", &rows)?;
        total += rows.len();
    }

    db.connection()
        .execute_batch(
            "BEGIN;
             DROP TABLE IF EXISTS wd_description;
             ALTER TABLE wd_description_new RENAME TO wd_description;
             DROP TABLE IF EXISTS wd; DROP TABLE IF EXISTS wd_label;
             ALTER TABLE wd_new RENAME TO wd; ALTER TABLE wd_label_new RENAME TO wd_label;
             CREATE INDEX wd_item ON wd (item);
             CREATE INDEX wd_property_value ON wd (property, value);
             CREATE UNIQUE INDEX IF NOT EXISTS wd_label_item ON wd_label (item, language);
             COMMIT;",
        )
        .map_err(|error| error.to_string())?;
    Ok(total)
}

fn insert_claims(db: &Db, claims: &[Vec<String>]) -> Result<(), String> {
    let mut connection = db.connection();
    let transaction = connection.transaction().map_err(|error| error.to_string())?;
    {
        let mut statement = transaction
            .prepare("INSERT INTO wd_new VALUES (?1, ?2, ?3, ?4)")
            .map_err(|error| error.to_string())?;
        for row in claims.iter().filter(|row| !row[0].is_empty() && !row[2].is_empty()) {
            statement
                .execute(params![row[0], row[1], row[2], row[3]])
                .map_err(|error| error.to_string())?;
        }
    }
    transaction.commit().map_err(|error| error.to_string())
}

fn item_with(db: &Db, property: &str, value: &str) -> Option<String> {
    db.connection()
        .query_row(
            "SELECT item FROM wd WHERE property = ?1 AND value = ?2 ORDER BY item
             LIMIT 1",
            params![property, value],
            |row| row.get(0),
        )
        .ok()
}

pub fn loaded(db: &Db) -> bool {
    db.connection()
        .query_row("SELECT EXISTS (SELECT 1 FROM wd)", [], |row| row.get(0))
        .unwrap_or(false)
}

pub fn work_by_ol(db: &Db, ol: &str) -> Option<String> {
    item_with(db, "P648", ol)
}

pub fn work_by_title(db: &Db, author_item: &str, titles: &[String]) -> Option<String> {
    let wanted: Vec<String> = titles.iter().map(|title| normalize(title)).collect();
    let connection = db.connection();
    let mut statement = connection
        .prepare(
            "SELECT work.item, label.label,
               (SELECT COUNT(*) FROM wd claim WHERE claim.item = work.item)
             FROM wd work JOIN wd_label label ON label.item = work.item
             WHERE work.property = 'P50' AND work.value = ?1",
        )
        .ok()?;

    let candidates = statement
        .query_map([author_item], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .ok()?;

    candidates
        .flatten()
        .filter(|(_, label, _)| wanted.contains(&normalize(label)))
        .max_by_key(|(item, _, claims)| (*claims, std::cmp::Reverse(item.clone())))
        .map(|(item, _, _)| item)
}

pub fn values(db: &Db, item: &str, property: &str) -> Vec<(String, String)> {
    let connection = db.connection();
    let Ok(mut statement) = connection.prepare(
        "SELECT value, detail FROM wd WHERE item = ?1 AND property = ?2 ORDER BY rowid",
    ) else {
        return Vec::new();
    };

    statement
        .query_map([item, property], |row| Ok((row.get(0)?, row.get(1)?)))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

pub fn descriptions(db: &Db, item: &str) -> Vec<(String, String)> {
    let connection = db.connection();
    let Ok(mut statement) =
        connection.prepare("SELECT language, text FROM wd_description WHERE item = ?1")
    else {
        return Vec::new();
    };
    statement
        .query_map([item], |row| Ok((row.get(0)?, row.get(1)?)))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

pub fn label(db: &Db, item: &str, language: &str) -> Option<String> {
    db.connection()
        .query_row(
            "SELECT label FROM wd_label WHERE item = ?1
             ORDER BY language = ?2 DESC, language = 'en' DESC,
             language = 'mul' DESC, language
             LIMIT 1",
            [item, language],
            |row| row.get(0),
        )
        .ok()
}

fn raw(field: &str, value: String, detail: &str, year: Option<i64>) -> Raw {
    Raw {
        field: field.to_string(),
        value,
        detail: detail.to_string(),
        year,
        language: String::new(),
    }
}

fn year(date: &str) -> Option<i64> {
    let digits = date.trim_start_matches('-');
    let year: i64 = digits.split('-').next()?.parse().ok()?;
    Some(if date.starts_with('-') { -year } else { year })
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(item, _)| *item == key).map(|(_, value)| *value)
}

fn labelled(db: &Db, item: &str, property: &str) -> Vec<(String, String)> {
    values(db, item, property)
        .into_iter()
        .filter_map(|(value, detail)| Some((label(db, &value, "en")?, detail)))
        .collect()
}

fn awards(db: &Db, item: &str) -> Vec<Raw> {
    [("P166", "won"), ("P1411", "nominated")]
        .iter()
        .flat_map(|(property, detail)| {
            labelled(db, item, property)
                .into_iter()
                .map(|(name, date)| raw("award", name, detail, year(&date)))
        })
        .collect()
}

fn languages(db: &Db, item: &str, property: &str, field: &str) -> Vec<Raw> {
    values(db, item, property)
        .iter()
        .filter_map(|(value, _)| lookup(ISO_CODES, value))
        .map(|code| raw(field, code.to_string(), "", None))
        .collect()
}

fn adaptation(db: &Db, adaptation: &str) -> Option<Raw> {
    let kind = values(db, adaptation, "P31")
        .iter()
        .find_map(|(class, _)| lookup(ADAPTATION_KINDS, class))?;
    let name = label(db, adaptation, "en")?;
    let released =
        values(db, adaptation, "P577").iter().filter_map(|(date, _)| year(date)).min();
    Some(raw("adaptation", name, kind, released))
}

fn work_facts(db: &Db, item: &str) -> Vec<Raw> {
    let mut facts: Vec<Raw> = labelled(db, item, "P179")
        .into_iter()
        .map(|(series, ordinal)| raw("series", series, &ordinal, None))
        .collect();

    let first = values(db, item, "P577").iter().filter_map(|(date, _)| year(date)).min();
    if let Some(first) = first {
        facts.push(raw("first_published", first.to_string(), "", Some(first)));
    }

    for (title, _) in values(db, item, "P1476") {
        facts.push(raw("original_title", title, "", None));
    }
    facts.extend(languages(db, item, "P407", "original_language"));

    for (field, property, detail) in WORK_FACTS {
        for (name, _) in labelled(db, item, property) {
            facts.push(raw(field, name, detail, None));
        }
    }

    facts.extend(awards(db, item));
    for (value, _) in values(db, item, "adaptation") {
        facts.extend(adaptation(db, &value));
    }
    facts
}

fn author_facts(db: &Db, item: &str) -> Vec<Raw> {
    let mut facts = Vec::new();
    for (field, property) in [("born", "P569"), ("died", "P570")] {
        for (date, _) in values(db, item, property) {
            let year = year(&date);
            facts.push(raw(field, date, "", year));
        }
    }

    for (field, property) in AUTHOR_FACTS {
        for (name, _) in labelled(db, item, property) {
            facts.push(raw(field, name, "", None));
        }
    }

    facts.extend(languages(db, item, "P1412", "writing_language"));
    for (pseudonym, _) in values(db, item, "P742") {
        facts.push(raw("pseudonym", pseudonym, "", None));
    }
    facts.extend(awards(db, item));
    facts
}

pub fn facts(db: &Db, item: &str, kind: &str) -> Vec<Raw> {
    match kind {
        "work" => work_facts(db, item),
        "author" => author_facts(db, item),
        _ => Vec::new(),
    }
}

pub fn links(db: &Db, item: &str) -> Vec<(String, String)> {
    let is_work = !values(db, item, "P50").is_empty();
    let table = if is_work { WORK_LINKS } else { AUTHOR_LINKS };
    table
        .iter()
        .flat_map(|(kind, property)| {
            values(db, item, property)
                .into_iter()
                .map(|(value, _)| (kind.to_string(), value))
        })
        .collect()
}

pub fn works_of(db: &Db, author_item: &str) -> Vec<(String, String, Option<i64>)> {
    let books = books_by(db, author_item);
    let mut works: Vec<(String, String, Option<i64>)> = books
        .into_iter()
        .filter_map(|book| {
            let name = label(db, &book, "en")?;
            let first =
                values(db, &book, "P577").iter().filter_map(|(date, _)| year(date)).min();
            Some((book, name, first))
        })
        .collect();
    works.sort_by_key(|(book, _, first)| (first.is_none(), *first, book.clone()));
    works
}

fn books_by(db: &Db, author_item: &str) -> Vec<String> {
    let connection = db.connection();
    let Ok(mut statement) = connection
        .prepare("SELECT DISTINCT item FROM wd WHERE property = 'P50' AND value = ?1")
    else {
        return Vec::new();
    };

    statement
        .query_map([author_item], |row| row.get(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database(
        claims: &[(&str, &str, &str, &str)],
        labels: &[(&str, &str, &str)],
    ) -> Db {
        let db = Db::open(":memory:");
        schema(&db);
        let connection = db.connection();
        for (item, property, value, detail) in claims {
            connection
                .execute(
                    "INSERT INTO wd VALUES (?1, ?2, ?3, ?4)",
                    [item, property, value, detail],
                )
                .unwrap();
        }
        for (item, language, text) in labels {
            connection
                .execute(
                    "INSERT INTO wd_label VALUES (?1, ?2, ?3)",
                    [item, language, text],
                )
                .unwrap();
        }
        drop(connection);
        db
    }

    fn sample() -> Db {
        database(
            &[
                ("Q1", "P50", "Q2", ""),
                ("Q1", "P648", "OL1W", ""),
                ("Q1", "P8383", "77", ""),
                ("Q1", "enwiki", "Sand (novel)", ""),
                ("Q1", "P179", "Q3", "2"),
                ("Q1", "P166", "Q4", "1966"),
                ("Q1", "P407", "Q1860", ""),
                ("Q1", "P407", "Q999", ""),
                ("Q1", "adaptation", "Q5", ""),
                ("Q5", "P31", "Q11424", ""),
                ("Q5", "P577", "1984-12-14", ""),
                ("Q6", "P50", "Q2", ""),
                ("Q6", "P577", "1963-05-01", ""),
            ],
            &[
                ("Q1", "de", "Der Sand!"),
                ("Q6", "en", "Sand"),
                ("Q3", "en", "Sand Saga"),
                ("Q4", "mul", "Hugo Award"),
                ("Q4", "es", "Premio Hugo"),
                ("Q5", "en", "Sand (film)"),
            ],
        )
    }

    fn has(
        facts: &[Raw],
        field: &str,
        value: &str,
        detail: &str,
        year: Option<i64>,
    ) -> bool {
        facts.iter().any(|fact| {
            fact.field == field
                && fact.value == value
                && fact.detail == detail
                && fact.year == year
        })
    }

    #[test]
    fn terms() {
        assert_eq!(term("<http://www.wikidata.org/entity/Q190192>"), "Q190192");
        assert_eq!(term("\"Dune\"@en"), "Dune");
        assert_eq!(term("\"3634639\""), "3634639");
        let date =
            "\"1965-01-01T00:00:00Z\"^^<http://www.w3.org/2001/XMLSchema#dateTime>";
        assert_eq!(term(date), "1965-01-01");
        assert_eq!(term("1920-10-08T00:00:00Z"), "1920-10-08");
        assert_eq!(term("\"1920-10-08T00:00:00Z\"^^xsd:dateTime"), "1920-10-08");
        assert_eq!(term("\"1966\"^^<http://www.w3.org/2001/XMLSchema#int>"), "1966");
    }

    #[test]
    fn lookups() {
        let db = sample();
        assert_eq!(work_by_ol(&db, "OL1W").as_deref(), Some("Q1"));
        assert_eq!(work_by_ol(&db, "OL2W"), None);
        let titles = vec!["der  SAND".to_string()];
        assert_eq!(work_by_title(&db, "Q2", &titles).as_deref(), Some("Q1"));
        let titles = vec!["Sand.".to_string()];
        assert_eq!(work_by_title(&db, "Q2", &titles).as_deref(), Some("Q6"));
        assert_eq!(work_by_title(&db, "Q9", &titles), None);
        assert_eq!(label(&db, "Q1", "fr").as_deref(), Some("Der Sand!"));
    }

    #[test]
    fn work_facts() {
        let facts = facts(&sample(), "Q1", "work");
        assert!(has(&facts, "series", "Sand Saga", "2", None));
        assert!(has(&facts, "award", "Hugo Award", "won", Some(1966)));
        assert!(has(&facts, "adaptation", "Sand (film)", "film", Some(1984)));
        assert!(has(&facts, "original_language", "en", "", None));
        assert_eq!(
            facts.iter().filter(|fact| fact.field == "original_language").count(),
            1
        );
    }

    #[test]
    fn site_links() {
        let links = links(&sample(), "Q1");
        assert!(links.contains(&("goodreads".to_string(), "77".to_string())));
        assert!(links.contains(&("enwiki".to_string(), "Sand (novel)".to_string())));
        assert!(!links.iter().any(|(kind, _)| kind == "vegetti_author"));
    }

    #[test]
    fn works() {
        let works = works_of(&sample(), "Q2");
        let items: Vec<&str> = works.iter().map(|(item, _, _)| item.as_str()).collect();
        assert_eq!(items, ["Q6", "Q1"]);
    }
}

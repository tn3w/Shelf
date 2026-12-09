use crate::LANGUAGES;
use regex::Regex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type Outcome<T> = Result<T, String>;
type Response = ureq::http::Response<ureq::Body>;

const AGENT: &str = "shelf-build";
const RELEASES: &str = "https://api.github.com/repos/tn3w/Shelf/releases?per_page=100";
const RELEASES_CACHE: &str = "fetch-releases.json";
const RELEASES_CACHE_SECONDS: u64 = 3600;
const RELEASE_PAGES: usize = 10;
const STATE: &str = "fetch-state.json";
const MIRROR: &str = "dumps/sources";
const LATVIA: &str = "https://dom.lndb.lv/data/obj";
const DAY_SECONDS: u64 = 86_400;
const GIGABYTE: u64 = 1 << 30;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const PAGE_TIMEOUT: Duration = Duration::from_secs(120);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_RETRIES: u32 = 2;
const FILE_SLOTS: &str = "files";
const GUTENBERG_ARCHIVE: &str = "rdf-files.tar.bz2";
const GUTENBERG: &str = "gutenberg.rdf.gz";
const GUTENBERG_SCRIPT: &str = "
import gzip, shutil, sys, tarfile
source, target = sys.argv[1:]
with tarfile.open(source, 'r|bz2') as archive, gzip.open(target, 'wb', 1) as output:
    for member in archive:
        if member.isfile():
            shutil.copyfileobj(archive.extractfile(member), output, 1 << 20)
";

#[derive(Clone, Copy)]
pub enum Locate {
    Fixed(&'static [(&'static str, &'static str)]),
    Index { page: &'static str, pattern: &'static str, base: &'static str },
    Release(&'static str),
    Latvia,
    Tool(&'static [&'static str]),
    Challenged { page: &'static str, pattern: &'static str },
    Mirror,
}

#[derive(Clone, Copy)]
pub enum Finish {
    Keep,
    Gutenberg,
    Checksums,
}

#[derive(Clone, Copy)]
pub enum Mirror {
    None,
    Linked(&'static str),
    Joined(&'static str),
    Unpacked(&'static str),
}

#[derive(Clone, Copy)]
pub struct Source {
    pub name: &'static str,
    pub path: &'static str,
    pub locate: Locate,
    pub finish: Finish,
    pub mirror: Mirror,
}

const fn source(name: &'static str, path: &'static str, locate: Locate) -> Source {
    let (finish, mirror) = (Finish::Keep, Mirror::None);
    Source { name, path, locate, finish, mirror }
}

const fn finished(source: Source, finish: Finish) -> Source {
    Source { finish, ..source }
}

const fn mirrored(source: Source, mirror: Mirror) -> Source {
    Source { mirror, ..source }
}

const OPEN_LIBRARY_URL: &str = "https://openlibrary.org/data/";
const OPEN_LIBRARY: &[(&str, &str)] = &[
    ("ol_dump_editions_latest.txt.gz", OPEN_LIBRARY_URL),
    ("ol_dump_works_latest.txt.gz", OPEN_LIBRARY_URL),
    ("ol_dump_authors_latest.txt.gz", OPEN_LIBRARY_URL),
    ("ol_dump_covers_metadata_latest.txt.gz", OPEN_LIBRARY_URL),
    ("ol_dump_ratings_latest.txt.gz", OPEN_LIBRARY_URL),
    ("ol_dump_reading-log_latest.txt.gz", OPEN_LIBRARY_URL),
];

const MODEL_PATH: &str = "models/nllb-200-3.3B";
const MODEL_URL: &str =
    "https://huggingface.co/OpenNMT/nllb-200-3.3B-ct2-int8/resolve/main/";
const MODEL: &[(&str, &str)] = &[
    ("config.json", MODEL_URL),
    ("generation_config.json", MODEL_URL),
    ("model.bin", MODEL_URL),
    ("shared_vocabulary.json", MODEL_URL),
    ("special_tokens_map.json", MODEL_URL),
    ("tokenizer.json", MODEL_URL),
    ("tokenizer_config.json", MODEL_URL),
];

const LIBRIS: &[(&str, &str)] = &[
    (
        "libris-instances.ndjsonld.gz",
        "https://libris.kb.se/api/emm/full?download=.ndjsonld.gz&selection=type:Instance",
    ),
    (
        "libris-persons.ndjsonld.gz",
        "https://libris.kb.se/api/emm/full?download=.ndjsonld.gz&selection=type:Person",
    ),
];

const POLAND_URL: &str = "https://data.bn.org.pl/db/networks/";
const POLAND: &[(&str, &str)] =
    &[("bibs-ksiazka.marc", POLAND_URL), ("bibs-e_book.marc", POLAND_URL)];

const NETHERLANDS: &[(&str, &str)] = &[(
    "nbt.trig.gz",
    "https://data.bibliotheken.nl/KB/Production/download.trig.gz\
     ?graph=http%3A%2F%2Fdata.bibliotheken.nl%2Fnbt",
)];

const PORTUGAL: &[(&str, &str)] =
    &[("catalogo.marcxchange.zip", "https://opendata.bnportugal.gov.pt/docs/")];

const GUTENBERG_HOSTS: &[(&str, &str)] = &[
    (GUTENBERG_ARCHIVE, "https://www.gutenberg.org/cache/epub/feeds/"),
    (GUTENBERG_ARCHIVE, "https://gutenberg.pglaf.org/cache/epub/feeds/"),
];

const KOREA: Locate = Locate::Index {
    page: "https://lod.nl.go.kr/home/dataset/datadownload.do",
    pattern: r"(book_json_\d{8})\.zip",
    base: "https://lod.nl.go.kr/home/dataset/datasetdownload.do?fileName=",
};

const FENNICA: Locate = Locate::Challenged {
    page: "https://data.nationallibrary.fi/download/",
    pattern: r"Fennica-bib-\d+\.zip",
};

const B3KAT: Locate = Locate::Index {
    page: "https://www.bib-bvb.de/web/b3kat/open-data",
    pattern: r"(b3kat_export_\d{4}_\d{2})_teil\d+\.xml\.gz",
    base: "https://www.bib-bvb.de/OpenData/",
};

const K10PLUS: Locate = Locate::Index {
    page: "https://swblod.bsz-bw.de/od/",
    pattern: r"SA-MARC-verbund-\d+\.xml\.gz",
    base: "https://swblod.bsz-bw.de/od/",
};

const COLUMBIA: Locate = Locate::Index {
    page: "https://lito.cul.columbia.edu/extracts/ColumbiaLibraryCatalog/full/",
    pattern: r"extract-\d+\.xml\.gz",
    base: "https://lito.cul.columbia.edu/extracts/ColumbiaLibraryCatalog/full/",
};

const FRANCE: Locate = Locate::Tool(&[
    "python3",
    "{tooling}/bnf.py",
    "c06ebbc0-5dd9-44e8-966b-56c91dcf59c5",
    "{target}",
    "BNF-Livres_2025",
    "BNF-Livres_2025_Unimarc_UTF8",
]);
const SWISS_BOOK: Locate = Locate::Tool(&[
    "python3",
    "{tooling}/oai.py",
    "https://helveticat.nb.admin.ch/view/oai/41SNL_51_INST/request",
    "marc21",
    "{output}",
    "--set",
    "swissbook",
]);
const HUNGARIAN_MUSEUM: Locate = Locate::Tool(&[
    "python3",
    "{tooling}/oai.py",
    "http://client.asp.hunteka.hu/mnm-oai/repositories/mnmkvt-bib",
    "MARC21",
    "{output}",
]);
const QUEBEC: Locate = Locate::Index {
    page: "https://www.donneesquebec.ca/recherche/dataset/documents_publies_quebec",
    pattern: r"extract_notice_scp_\d{8}\.csv",
    base: "https://www.donneesquebec.ca/recherche/dataset/\
           9724834a-d6c5-4838-af8d-7b006f92f128/resource/\
           0fab8d3e-7b40-4eb9-a212-286e5c404a24/download/",
};
const TAIWAN: Locate = Locate::Tool(&["python3", "{tooling}/ncl.py", "{output}"]);
const WIKIDATA: Locate = Locate::Tool(&["{tooling}/wikidata.sh", "{output}"]);

const GERMANY: &[(&str, &str)] =
    &[("dnb-all_lds.rdf.gz", "https://data.dnb.de/opendata/")];
const ESTONIA: &[(&str, &str)] =
    &[("ERB_eestikeelne_raamat.zip", "https://data.digar.ee/erb/")];
const CZECHIA: &[(&str, &str)] = &[("nkc.xml.gz", "https://aleph.nkp.cz/data/")];

pub static SOURCES: [Source; 26] = [
    finished(source("sources", MIRROR, Locate::Release("sources-")), Finish::Checksums),
    source("previous", "previous", Locate::Release("catalogue-")),
    source("openlibrary", "dumps", Locate::Fixed(OPEN_LIBRARY)),
    source("model", MODEL_PATH, Locate::Fixed(MODEL)),
    source("dnb", "dumps", Locate::Fixed(GERMANY)),
    source("erb", "dumps", Locate::Fixed(ESTONIA)),
    source("nkp", "dumps", Locate::Fixed(CZECHIA)),
    source("libris", "dumps", Locate::Fixed(LIBRIS)),
    source("bnp", "dumps", Locate::Fixed(POLAND)),
    source("bn_pt", "dumps", Locate::Fixed(PORTUGAL)),
    source("nbt", "dumps", Locate::Fixed(NETHERLANDS)),
    source("nlk", "dumps", KOREA),
    source("b3kat", "dumps/b3kat", B3KAT),
    source("k10plus", "dumps/k10plus", K10PLUS),
    source("columbia", "dumps/columbia", COLUMBIA),
    source("swissbook", "dumps/swissbook.xml.gz", SWISS_BOOK),
    source("hnm", "dumps/hnm.xml.gz", HUNGARIAN_MUSEUM),
    source("banq", "dumps/banq", QUEBEC),
    source("bnf", "dumps/bnf", FRANCE),
    source("ncl", "dumps/ncl.jsonl", TAIWAN),
    mirrored(
        source("fennica", "dumps", FENNICA),
        Mirror::Linked(r"Fennica-bib-\d+\.zip"),
    ),
    mirrored(source("lnb", "dumps", Locate::Latvia), Mirror::Joined("lnb-")),
    mirrored(source("bne", "dumps", Locate::Mirror), Mirror::Joined("bne-")),
    mirrored(source("cinii", "dumps", Locate::Mirror), Mirror::Joined("cinii.")),
    mirrored(
        source("wikidata", "dumps/wikidata", WIKIDATA),
        Mirror::Unpacked("wikidata.tar.gz"),
    ),
    mirrored(
        finished(
            source("gutenberg", "dumps", Locate::Fixed(GUTENBERG_HOSTS)),
            Finish::Gutenberg,
        ),
        Mirror::Linked(r"gutenberg\.rdf\.gz"),
    ),
];

const CONGRESS: &str = r"dumps/sources/BooksAll\.2016\.part\d+\.utf8\.gz";
const LATVIAN: &str = r"dumps/lnb-bk_[a-z0-9_]+\.xml";
const UNIONS: [(&str, &str); 4] = [
    ("b3kat", r"dumps/b3kat/(b3kat_export_\d{4}_\d{2})_teil\d+\.xml\.gz"),
    ("k10plus", r"dumps/k10plus/SA-MARC-verbund-\d+\.xml\.gz"),
    ("harvard", r"dumps/sources/harvard-\d{8}_\d{3}\.bib\.xml\.gz"),
    ("columbia", r"dumps/columbia/extract-\d+\.xml\.gz"),
];
const SWISS: &str = r"dumps/swissbook\.xml\.gz";
const SWEDISH: &[&str] =
    &[r"dumps/libris-instances\.ndjsonld\.gz", r"dumps/libris-persons\.ndjsonld\.gz"];

const LIBRARIES: [(&str, &str, &[&str]); 29] = [
    ("en", "bnb", &[r"dumps/sources/BNBLODBooks_201805_nt\.zip"]),
    ("de", "dnb", &[r"dumps/dnb-all_lds\.rdf\.gz"]),
    ("fr", "bnf", &[r"dumps/bnf/.+\.zip"]),
    ("es", "bne", &[r"dumps/bne-(?:monomodernas|persona)\.mrc"]),
    ("es", "bne", &[r"dumps/bne-recelectronicos\.mrc"]),
    ("et", "erb", &[r"dumps/ERB_eestikeelne_raamat\.zip"]),
    ("sv", "libris", SWEDISH),
    ("pl", "bnp", &[r"dumps/bibs-ksiazka\.marc"]),
    ("pl", "bnp", &[r"dumps/bibs-e_book\.marc"]),
    ("cs", "nkp", &[r"dumps/nkc\.xml\.gz"]),
    ("ko", "nlk", &[r"dumps/(book_json_\d{8})\.zip"]),
    ("fi", "fennica", &[r"dumps/(Fennica-bib-\d+)\.zip"]),
    ("ja", "cinii", &[r"dumps/cinii\.jsonl"]),
    ("ja", "ndl", &[r"dumps/sources/ndl\.jsonl\.gz"]),
    ("de", "swiss_de", &[SWISS]),
    ("fr", "swiss_fr", &[SWISS]),
    ("it", "swiss_it", &[SWISS]),
    ("hu", "hnm", &[r"dumps/hnm\.xml\.gz"]),
    ("fr", "banq", &[r"dumps/banq/extract_notice_scp_\d{8}\.csv"]),
    ("lv", "lnb_lv", &[LATVIAN]),
    ("pt", "bn_pt", &[r"dumps/catalogo\.marcxchange\.zip"]),
    ("pt", "loc_pt", &[CONGRESS]),
    ("ru", "lnb_ru", &[LATVIAN]),
    ("ru", "loc_ru", &[CONGRESS]),
    ("it", "loc_it", &[CONGRESS]),
    ("hi", "loc_hi", &[CONGRESS]),
    ("zh", "loc_zh", &[CONGRESS]),
    ("zh", "ncl", &[r"dumps/ncl\.jsonl"]),
    ("nl", "nbt", &[r"dumps/nbt\.trig\.gz"]),
];
const ONE_FILE_PER_LIBRARY: &str = "bnf";

pub struct Layout {
    pub open_library: PathBuf,
    pub wikidata: PathBuf,
    pub gutenberg: PathBuf,
    pub previous: PathBuf,
    pub models: PathBuf,
    pub unions: Vec<(&'static str, Vec<String>)>,
    pub loc: Vec<String>,
    pub libraries: Vec<(&'static str, Vec<String>)>,
    pub missing: Vec<String>,
}

pub fn layout(data: &Path) -> Layout {
    let mut missing = Vec::new();
    let mut libraries: Vec<_> =
        LANGUAGES.iter().map(|&code| (code, Vec::new())).collect();

    for (language, name, patterns) in LIBRARIES {
        let files: Vec<String> = patterns
            .iter()
            .flat_map(|pattern| matched(data, pattern, &mut missing))
            .collect();
        let groups = match name == ONE_FILE_PER_LIBRARY {
            true => files,
            false => vec![files.join(",")],
        };
        let pairs = groups.iter().filter(|group| !group.is_empty());
        let pairs = pairs.map(|group| format!("{name}={group}"));
        libraries[crate::language_index(language)].1.extend(pairs);
    }

    for (directory, files) in [("dumps", OPEN_LIBRARY), (MODEL_PATH, MODEL)] {
        let paths = files.iter().map(|(name, _)| data.join(directory).join(name));
        let absent = paths.filter(|path| complete(path).is_none());
        missing.extend(absent.map(|path| path.display().to_string()));
    }

    present(data, "previous/manifest.json", &mut missing);
    Layout {
        open_library: data.join("dumps"),
        wikidata: present(data, "dumps/wikidata", &mut missing),
        gutenberg: present(data, "dumps/gutenberg.rdf.gz", &mut missing),
        previous: data.join("previous"),
        models: data.join("models"),
        unions: UNIONS
            .map(|(name, files)| (name, matched(data, files, &mut missing)))
            .into(),
        loc: matched(data, CONGRESS, &mut Vec::new()),
        libraries,
        missing,
    }
}

fn present(data: &Path, path: &str, missing: &mut Vec<String>) -> PathBuf {
    let path = data.join(path);
    if !path.exists() {
        missing.push(path.display().to_string());
    }
    path
}

fn matched(data: &Path, pattern: &str, missing: &mut Vec<String>) -> Vec<String> {
    let (directory, file) = pattern.rsplit_once('/').expect("pattern with directory");
    let directory = data.join(directory);
    let names = newest(file, listed(&directory, file));
    if names.is_empty() {
        missing.push(directory.join(file).display().to_string());
    }
    let paths = names.iter().map(|name| directory.join(name));
    paths.map(|path| path.display().to_string()).collect()
}

fn exact(pattern: &str) -> Regex {
    Regex::new(&format!("^(?:{pattern})$")).expect("valid pattern")
}

fn newest(pattern: &str, names: Vec<String>) -> Vec<String> {
    let exact = exact(pattern);
    let mut versions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for name in names {
        let Some(found) = exact.captures(&name) else {
            continue;
        };
        let version = found.get(1).map_or("", |version| version.as_str());
        versions.entry(version.to_string()).or_default().insert(name);
    }
    let largest = versions
        .into_iter()
        .max_by_key(|(version, files)| (files.len(), version.clone()));
    largest.map_or_else(Vec::new, |(_, files)| files.into_iter().collect())
}

fn listed(directory: &Path, pattern: &str) -> Vec<String> {
    let exact = exact(pattern);
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let names = entries.flatten().map(|entry| name(&entry.path()));
    let mut names: Vec<String> = names
        .filter(|name| exact.is_match(name) && complete(&directory.join(name)).is_some())
        .collect();
    names.sort();
    names
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut joined = path.as_os_str().to_owned();
    joined.push(suffix);
    PathBuf::from(joined)
}

fn complete(path: &Path) -> Option<u64> {
    let metadata = fs::metadata(path).ok()?;
    let finished = metadata.is_file() && !suffixed(path, ".aria2").exists();
    finished.then_some(metadata.len())
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

fn now() -> u64 {
    seconds(SystemTime::now())
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |age| age.as_secs())
}

fn modified(path: &Path) -> u64 {
    let modified = fs::metadata(path).and_then(|metadata| metadata.modified());
    modified.map_or(0, seconds)
}

fn stale(output: &Path, inputs: &[PathBuf]) -> bool {
    let built = modified(output);
    !output.exists() || inputs.iter().any(|input| modified(input) > built)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) -> Outcome<()> {
    let partial = suffixed(path, ".tmp");
    let json = serde_json::to_vec_pretty(value).map_err(text)?;
    fs::write(&partial, json).map_err(text)?;
    fs::rename(&partial, path).map_err(text)
}

fn sha256(path: &Path) -> Outcome<String> {
    let mut file = File::open(path).map_err(text)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let count = file.read(&mut buffer).map_err(text)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let bytes = hasher.finalize();
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn differs(path: &Path, expected: &Option<String>) -> Outcome<bool> {
    let Some(expected) = expected else {
        return Ok(false);
    };
    Ok(sha256(path)? != *expected)
}

fn free_bytes(path: &Path) -> Outcome<u64> {
    let mut command = Command::new("df");
    let output = command.args(["--output=avail", "-B1"]).arg(path).output();
    let output = output.map_err(text)?;
    let report = String::from_utf8_lossy(&output.stdout);
    let free = report.lines().last().and_then(|line| line.trim().parse().ok());
    free.ok_or_else(|| format!("cannot read free space of {}", path.display()))
}

fn run(command: &mut Command) -> Outcome<()> {
    let status = command.status().map_err(text)?;
    match status.success() {
        true => Ok(()),
        false => Err(format!("{command:?} failed: {status}")),
    }
}

fn clear(path: &Path) {
    let _ = fs::remove_dir_all(path);
    let _ = fs::remove_file(path);
}

fn install(output: &Path, target: &Path) -> io::Result<()> {
    if !output.exists() {
        return Ok(());
    }
    if !output.is_dir() {
        return fs::rename(output, target);
    }
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(output)? {
        let entry = entry?;
        fs::rename(entry.path(), target.join(entry.file_name()))?;
    }
    fs::remove_dir(output)
}

fn decompress(parts: &[PathBuf], output: &Path) -> Outcome<()> {
    let file = File::create(output).map_err(text)?;
    let mut command = Command::new("zstd");
    let command = command.arg("-dc").stdin(Stdio::piped()).stdout(file);
    let mut child = command.spawn().map_err(text)?;
    let mut input = child.stdin.take().expect("piped input");
    let copied = parts.iter().try_for_each(|part| {
        let mut part = File::open(part)?;
        io::copy(&mut part, &mut input).map(drop)
    });
    drop(input);

    let status = child.wait().map_err(text)?;
    copied.map_err(text)?;
    match status.success() {
        true => Ok(()),
        false => Err(format!("zstd failed on {}", output.display())),
    }
}

struct At<'a> {
    file: &'a File,
    offset: u64,
}

impl Write for At<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.file.write_all_at(data, self.offset)?;
        self.offset += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn header(response: &Response, name: &str) -> Option<String> {
    let value = response.headers().get(name)?.to_str().ok()?;
    Some(value.to_string())
}

#[derive(Serialize, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Serialize, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Record {
    length: Option<u64>,
    tag: Option<String>,
    sha256: Option<String>,
    fetched: u64,
}

#[derive(Serialize, Deserialize)]
struct Progress {
    length: u64,
    tag: Option<String>,
    chunk: u64,
    done: Vec<u64>,
}

#[derive(Clone)]
struct Remote {
    length: Option<u64>,
    tag: Option<String>,
    ranges: bool,
}

struct Item {
    url: String,
    target: PathBuf,
    remote: Option<Remote>,
    sha256: Option<String>,
}

fn verified(url: &str, target: PathBuf, size: u64, sha256: Option<&str>) -> Item {
    let remote =
        Remote { length: Some(size), tag: sha256.map(String::from), ranges: true };
    Item {
        url: url.to_string(),
        target,
        remote: Some(remote),
        sha256: sha256.map(String::from),
    }
}

fn grouped(items: Vec<Item>) -> Vec<Vec<Item>> {
    let mut groups: BTreeMap<PathBuf, Vec<Item>> = BTreeMap::new();
    for item in items {
        groups.entry(item.target.clone()).or_default().push(item);
    }
    groups.into_values().collect()
}

pub struct Options {
    pub data: PathBuf,
    pub tooling: PathBuf,
    pub only: Vec<String>,
    pub files: usize,
    pub connections: usize,
    pub host_connections: usize,
    pub retries: u32,
    pub margin: u64,
    pub max_age: u64,
    pub chunk: u64,
    pub dry_run: bool,
}

impl Options {
    pub fn new(data: impl Into<PathBuf>) -> Options {
        Options {
            data: data.into(),
            tooling: PathBuf::from("tooling"),
            only: Vec::new(),
            files: 12,
            connections: 6,
            host_connections: 8,
            retries: 8,
            margin: 60 * GIGABYTE,
            max_age: 20 * DAY_SECONDS,
            chunk: 8 << 20,
            dry_run: false,
        }
    }
}

pub struct Fetcher {
    options: Options,
    agent: ureq::Agent,
    state: Mutex<BTreeMap<String, Record>>,
    slots: Mutex<HashMap<String, usize>>,
    freed: Condvar,
    claimed: Mutex<u64>,
}

impl Fetcher {
    pub fn new(options: Options) -> Fetcher {
        let config = ureq::Agent::config_builder()
            .user_agent(AGENT)
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(PAGE_TIMEOUT))
            .timeout_per_read(Some(STALL_TIMEOUT))
            .build();
        let state = read_json(&options.data.join(STATE)).unwrap_or_default();
        if !options.dry_run {
            fs::create_dir_all(&options.data).expect("create data directory");
        }
        Fetcher {
            options,
            agent: ureq::Agent::new_with_config(config),
            state: Mutex::new(state),
            slots: Mutex::new(HashMap::new()),
            freed: Condvar::new(),
            claimed: Mutex::new(0),
        }
    }

    pub fn run(&self) -> Vec<(&'static str, Outcome<()>)> {
        let only = &self.options.only;
        let chosen = SOURCES.iter().filter(|source| {
            only.is_empty() || only.iter().any(|name| name == source.name)
        });
        let (mirror, rest): (Vec<_>, Vec<_>) =
            chosen.partition(|source| source.path == MIRROR);

        let mut results = self.synced(mirror);
        results.extend(self.synced(rest));
        results
    }

    fn synced(&self, sources: Vec<&'static Source>) -> Vec<(&'static str, Outcome<()>)> {
        let sync = |source: &&'static Source| (source.name, self.sync(source));
        crate::parallel::run(&sources, sources.len(), sync)
    }

    fn sync(&self, source: &Source) -> Outcome<()> {
        let Err(error) = self.upstream(source) else {
            return Ok(());
        };
        let recovered = match source.mirror {
            Mirror::None => return Err(error),
            Mirror::Linked(pattern) => self.link(source, pattern),
            Mirror::Joined(prefix) => self.join(prefix),
            Mirror::Unpacked(archive) => self.unpack(source, archive),
        };
        if !matches!(source.locate, Locate::Mirror) {
            eprintln!("{}: {error}; using the mirror copy", source.name);
        }
        recovered
    }

    fn upstream(&self, source: &Source) -> Outcome<()> {
        if let Locate::Tool(command) = source.locate {
            return self.tool(source, command);
        }
        if let Locate::Challenged { page, pattern } = source.locate {
            return self.challenged(source, page, pattern);
        }
        let items = self.resolve(source)?;
        let targets: Vec<PathBuf> =
            items.iter().map(|item| item.target.clone()).collect();
        let files = self.options.files;
        let fetch = |group: &Vec<Item>| {
            self.limited(FILE_SLOTS, files, || self.alternatives(group))
        };
        let fetched = crate::parallel::run(&grouped(items), files, fetch);
        fetched.into_iter().collect::<Outcome<Vec<()>>>()?;

        if self.options.dry_run {
            return Ok(());
        }
        self.finish(source, &targets)
    }

    fn resolve(&self, source: &Source) -> Outcome<Vec<Item>> {
        let directory = self.options.data.join(source.path);
        let plain = |name: &str, base: &str| Item {
            url: match base.ends_with(['/', '=']) {
                true => format!("{base}{name}"),
                false => base.to_string(),
            },
            target: directory.join(name),
            remote: None,
            sha256: None,
        };
        match source.locate {
            Locate::Fixed(files) => {
                Ok(files.iter().map(|(name, base)| plain(name, base)).collect())
            }
            Locate::Index { page, pattern, base } => {
                let names = self.indexed(source, page, pattern)?;
                Ok(names.iter().map(|name| plain(name, base)).collect())
            }
            Locate::Release(prefix) => self.release(prefix, &directory),
            Locate::Latvia => self.latvia(&directory),
            Locate::Tool(_) | Locate::Challenged { .. } | Locate::Mirror => {
                Err("no upstream".to_string())
            }
        }
    }

    fn indexed(
        &self,
        source: &Source,
        page: &str,
        pattern: &str,
    ) -> Outcome<Vec<String>> {
        let directory = self.options.data.join(source.path);
        let finder = Regex::new(pattern).expect("valid pattern");
        let (listing, origin) = match self.page(page) {
            Ok(listing) => (listing, page.to_string()),
            Err(error) => {
                eprintln!("{}: {error}; checking the local copy", source.name);
                (listed(&directory, pattern).join(" "), error)
            }
        };
        let found = finder.find_iter(&listing).map(|found| found.as_str().to_string());
        let names = newest(pattern, found.collect());
        match names.is_empty() {
            true => Err(format!("{origin}: no file like {pattern}")),
            false => Ok(names),
        }
    }

    fn release(&self, prefix: &str, directory: &Path) -> Outcome<Vec<Item>> {
        let releases = self.releases()?;
        let tagged =
            releases.iter().filter(|release| release.tag_name.starts_with(prefix));
        let release = tagged
            .max_by_key(|release| &release.tag_name)
            .ok_or_else(|| format!("no {prefix}* release"))?;

        let assets = release.assets.iter().map(|asset| {
            let digest = asset.digest.as_deref();
            let sha256 = digest.and_then(|digest| digest.strip_prefix("sha256:"));
            let target = directory.join(&asset.name);
            verified(&asset.browser_download_url, target, asset.size, sha256)
        });
        let mut items: Vec<Item> = assets.collect();
        let manifest = release.assets.iter().find(|asset| asset.name == "manifest.json");
        let Some(manifest) = manifest else {
            return Ok(items);
        };

        let manifest = self.page(&manifest.browser_download_url)?;
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest).map_err(text)?;
        for segment in manifest["segments"].as_array().into_iter().flatten() {
            let url = segment["url"].as_str().unwrap_or_default();
            let target = directory.join(url.rsplit('/').next().unwrap_or_default());
            if items.iter().any(|item| item.target == target) {
                continue;
            }
            let size = segment["size"].as_u64().unwrap_or_default();
            items.push(verified(url, target, size, segment["sha256"].as_str()));
        }
        Ok(items)
    }

    fn releases(&self) -> Outcome<Vec<Release>> {
        let cache = self.options.data.join(RELEASES_CACHE);
        let cached = read_json::<Vec<Release>>(&cache);
        let recent = now() < modified(&cache) + RELEASES_CACHE_SECONDS;
        let published = match cached.is_some() && recent {
            true => Err("release list cached".to_string()),
            false => self.published(),
        };
        match (published, cached) {
            (Ok(releases), _) if self.options.dry_run => Ok(releases),
            (Ok(releases), _) => write_json(&cache, &releases).map(|()| releases),
            (Err(_), Some(releases)) => Ok(releases),
            (Err(error), None) => Err(error),
        }
    }

    fn published(&self) -> Outcome<Vec<Release>> {
        let mut releases = Vec::new();
        for page in 1..=RELEASE_PAGES {
            let listed = self.page(&format!("{RELEASES}&page={page}"))?;
            let listed: Vec<Release> = serde_json::from_str(&listed).map_err(text)?;
            let last = listed.len() < 100;
            releases.extend(listed);
            if last {
                break;
            }
        }
        Ok(releases)
    }

    fn latvia(&self, directory: &Path) -> Outcome<Vec<Item>> {
        let part = Regex::new(r#"hasPart digitalObjectId="(\d+)""#).expect("pattern");
        let file = r#"id="(\d+)" type="Access" [^>]*name="(bk_[a-z0-9_]+\.xml)""#;
        let file = Regex::new(file).expect("pattern");

        let collection = self.page(&format!("{LATVIA}/1642421.xml"))?;
        let books = part.captures_iter(&collection).last();
        let books = books.ok_or("LNB lists no book collection")?;
        let listing = self.page(&format!("{LATVIA}/{}.xml", &books[1]))?;
        let items: Vec<Item> = file
            .captures_iter(&listing)
            .map(|found| Item {
                url: format!("{LATVIA}/file/{}", &found[1]),
                target: directory.join(format!("lnb-{}", &found[2])),
                remote: None,
                sha256: None,
            })
            .collect();
        match items.is_empty() {
            true => Err("LNB lists no book file".to_string()),
            false => Ok(items),
        }
    }

    fn tool(&self, source: &Source, command: &[&str]) -> Outcome<()> {
        let target = self.options.data.join(source.path);
        let output = suffixed(&target, ".tmp");
        let state = self.state.lock().expect("state");
        let fetched = state.get(&self.key(&target)).map(|record| record.fetched);
        drop(state);

        let known = target.exists() && fetched.is_some();
        let expires = fetched.unwrap_or_default() + self.options.max_age;
        if known && now() < expires {
            return self.note("current", &target);
        }
        if self.options.dry_run {
            return self.note("would run", &target);
        }

        clear(&output);
        fs::create_dir_all(target.parent().expect("parent")).map_err(text)?;
        let arguments = command.iter().map(|part| {
            part.replace("{tooling}", &self.options.tooling.display().to_string())
                .replace("{target}", &target.display().to_string())
                .replace("{output}", &output.display().to_string())
        });
        let arguments: Vec<String> = arguments.collect();
        let mut command = Command::new(&arguments[0]);
        let ran = self.claim(0, || run(command.args(&arguments[1..])));
        if let Err(error) = ran {
            if !known {
                return Err(error);
            }
            eprintln!("{}: {error}; keeping the old copy", source.name);
            return self.note("kept", &target);
        }

        install(&output, &target).map_err(text)?;
        let (fetched, unversioned) = (now(), Record::default());
        self.remember(&target, Record { fetched, ..unversioned })?;
        self.note("built", &target)
    }

    /// The newest file of an index behind a Cloudflare challenge, through
    /// `tooling/cloudflare.py` and the cloudflare-skip package of the data venv.
    fn challenged(&self, source: &Source, page: &str, pattern: &str) -> Outcome<()> {
        let directory = self.options.data.join(source.path);
        if self.options.dry_run {
            return self.note("would get", &directory.join(pattern));
        }
        let python = self.options.data.join("venv/bin/python");
        let script = self.options.tooling.join("cloudflare.py");
        let mut command = Command::new(python);
        command.arg("-I").arg(script).args([page, pattern]).arg(&directory);
        self.claim(GIGABYTE, || run(&mut command))?;
        self.note("current", &directory.join(pattern))
    }

    fn finish(&self, source: &Source, targets: &[PathBuf]) -> Outcome<()> {
        let directory = self.options.data.join(source.path);
        if let Locate::Index { pattern, .. } = source.locate {
            let paths = listed(&directory, pattern).into_iter();
            let paths = paths.map(|name| directory.join(name));
            for outdated in paths.filter(|path| !targets.contains(path)) {
                fs::remove_file(&outdated).map_err(text)?;
                self.note("removed", &outdated)?;
            }
        }
        match source.finish {
            Finish::Keep => Ok(()),
            Finish::Gutenberg => self.convert(&directory),
            Finish::Checksums => self.checksums(&directory),
        }
    }

    fn convert(&self, directory: &Path) -> Outcome<()> {
        let archive = directory.join(GUTENBERG_ARCHIVE);
        let output = directory.join(GUTENBERG);
        let partial = suffixed(&output, ".tmp");
        if !stale(&output, std::slice::from_ref(&archive)) {
            return Ok(());
        }
        let mut command = Command::new("python3");
        let command = command.args(["-I", "-c", GUTENBERG_SCRIPT]);
        self.claim(0, || run(command.arg(&archive).arg(&partial)))?;
        fs::rename(&partial, &output).map_err(text)?;
        self.note("built", &output)
    }

    fn checksums(&self, directory: &Path) -> Outcome<()> {
        let sums = fs::read_to_string(directory.join("SHA256SUMS")).map_err(text)?;
        let state = self.state.lock().expect("state");
        for (hash, name) in sums.lines().filter_map(|line| line.split_once("  ")) {
            let key = self.key(&directory.join(name.trim_start_matches("./")));
            let record = state.get(&key);
            let recorded = record.and_then(|record| record.sha256.as_deref());
            if recorded != Some(hash) {
                return Err(format!("{key} does not match SHA256SUMS"));
            }
        }
        Ok(())
    }

    fn link(&self, source: &Source, pattern: &str) -> Outcome<()> {
        let mirror = self.options.data.join(MIRROR);
        let directory = self.options.data.join(source.path);
        let names = listed(&mirror, pattern);
        if names.is_empty() {
            return Err(format!("no mirror copy like {pattern}"));
        }
        for name in names {
            let target = directory.join(&name);
            if target.exists() || self.options.dry_run {
                continue;
            }
            fs::hard_link(mirror.join(&name), &target).map_err(text)?;
            self.note("linked", &target)?;
        }
        Ok(())
    }

    fn join(&self, prefix: &str) -> Outcome<()> {
        let mirror = self.options.data.join(MIRROR);
        let firsts = format!(r"{}.*\.zst\.part00", regex::escape(prefix));
        let firsts = listed(&mirror, &firsts);
        if firsts.is_empty() {
            return Err(format!("no mirror copy of {prefix}*"));
        }
        for first in firsts {
            let name = first.trim_end_matches(".zst.part00");
            let parts = format!(r"{}\.zst\.part\d+", regex::escape(name));
            let parts = listed(&mirror, &parts).into_iter();
            let parts: Vec<PathBuf> = parts.map(|part| mirror.join(part)).collect();
            self.joined(&parts, &self.options.data.join("dumps").join(name))?;
        }
        Ok(())
    }

    fn joined(&self, parts: &[PathBuf], output: &Path) -> Outcome<()> {
        if !stale(output, parts) {
            return self.note("current", output);
        }
        if self.options.dry_run {
            return self.note("would join", output);
        }
        let partial = suffixed(output, ".tmp");
        self.claim(0, || decompress(parts, &partial))?;
        fs::rename(&partial, output).map_err(text)?;
        self.note("joined", output)
    }

    fn unpack(&self, source: &Source, archive: &str) -> Outcome<()> {
        let target = self.options.data.join(source.path);
        let archive = self.options.data.join(MIRROR).join(archive);
        let output = suffixed(&target, ".tmp");
        if target.exists() {
            return Ok(());
        }
        if complete(&archive).is_none() {
            return Err(format!("no mirror copy {}", archive.display()));
        }
        if self.options.dry_run {
            return self.note("would unpack", &target);
        }

        clear(&output);
        fs::create_dir_all(&output).map_err(text)?;
        let mut command = Command::new("tar");
        let command = command.arg("-xzf").arg(&archive).arg("-C").arg(&output);
        self.claim(0, || run(command.arg("--strip-components=1")))?;
        install(&output, &target).map_err(text)?;
        self.note("unpacked", &target)
    }

    fn alternatives(&self, items: &[Item]) -> Outcome<()> {
        let target = &items[0].target;
        let mut failure = String::new();
        for item in items {
            match self.file(item) {
                Ok(status) => return self.note(&status, target),
                Err(error) => failure = error,
            }
        }
        if complete(target).is_none() {
            return Err(failure);
        }
        eprintln!("{failure}; keeping the old copy");
        self.note("kept", target)
    }

    fn file(&self, item: &Item) -> Outcome<String> {
        let remote = match &item.remote {
            Some(remote) => remote.clone(),
            None => self.probe(&item.url)?,
        };
        if self.current(item, &remote)? {
            return Ok("current".to_string());
        }
        let megabytes = remote.length.unwrap_or_default() >> 20;
        if self.options.dry_run {
            return Ok(format!("would fetch {megabytes} MB"));
        }
        self.download(item, &remote)?;
        Ok(format!("fetched {megabytes} MB"))
    }

    fn current(&self, item: &Item, remote: &Remote) -> Outcome<bool> {
        let Some(local) = complete(&item.target) else {
            return Ok(false);
        };
        let key = self.key(&item.target);
        let record = self.state.lock().expect("state").get(&key).cloned();
        let unversioned = remote.length.is_none() && remote.tag.is_none();
        if let Some(record) = record {
            let recent = now() < record.fetched + self.options.max_age;
            let same = record.length == remote.length && record.tag == remote.tag;
            return Ok(same && (recent || !unversioned));
        }

        if remote.length.is_some_and(|length| length != local) {
            return Ok(false);
        }
        if differs(&item.target, &item.sha256)? {
            return Ok(false);
        }
        self.record(item, remote, modified(&item.target))?;
        Ok(true)
    }

    fn record(&self, item: &Item, remote: &Remote, fetched: u64) -> Outcome<()> {
        let record = Record {
            length: remote.length,
            tag: remote.tag.clone(),
            sha256: item.sha256.clone(),
            fetched,
        };
        self.remember(&item.target, record)
    }

    fn remember(&self, target: &Path, record: Record) -> Outcome<()> {
        let mut state = self.state.lock().expect("state");
        state.insert(self.key(target), record);
        if self.options.dry_run {
            return Ok(());
        }
        write_json(&self.options.data.join(STATE), &*state)
    }

    fn key(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.options.data).unwrap_or(path);
        relative.display().to_string()
    }

    fn note(&self, status: &str, path: &Path) -> Outcome<()> {
        eprintln!("{status:<18} {}", self.key(path));
        Ok(())
    }

    fn download(&self, item: &Item, remote: &Remote) -> Outcome<()> {
        let part = suffixed(&item.target, ".part");
        let sidecar = suffixed(&part, ".json");
        fs::create_dir_all(item.target.parent().expect("parent")).map_err(text)?;
        match remote.length.filter(|_| remote.ranges) {
            Some(length) => self.chunked(item, remote, length, &part, &sidecar)?,
            None => self.stream(item, remote, &part)?,
        }

        if differs(&part, &item.sha256)? {
            clear(&part);
            clear(&sidecar);
            return Err(format!("{}: checksum mismatch", item.url));
        }
        fs::rename(&part, &item.target).map_err(text)?;
        clear(&sidecar);
        clear(&suffixed(&item.target, ".aria2"));
        self.record(item, remote, now())
    }

    fn chunked(
        &self,
        item: &Item,
        remote: &Remote,
        length: u64,
        part: &Path,
        sidecar: &Path,
    ) -> Outcome<()> {
        let chunk = self.options.chunk;
        let saved = read_json::<Progress>(sidecar).filter(|saved| {
            let same = saved.length == length && saved.tag == remote.tag;
            same && saved.chunk == chunk && part.exists()
        });
        let progress = saved.unwrap_or(Progress {
            length,
            tag: remote.tag.clone(),
            chunk,
            done: Vec::new(),
        });
        let pending: Vec<u64> = (0..length.div_ceil(chunk))
            .filter(|index| !progress.done.contains(index))
            .collect();
        let needed = (pending.len() as u64 * chunk).min(length);

        let mut options = File::options();
        let file = options.create(true).write(true).truncate(false).open(part);
        let file = file.map_err(text)?;
        file.set_len(length).map_err(text)?;
        let progress = Mutex::new(progress);
        let failure = Mutex::new(None);
        let fetch = |&index: &u64| {
            if failure.lock().expect("failure").is_some() {
                return;
            }
            let saved = self.chunk(item, &file, index, length).and_then(|()| {
                let mut progress = progress.lock().expect("progress");
                progress.done.push(index);
                file.sync_data().map_err(text)?;
                write_json(sidecar, &*progress)
            });
            if let Err(error) = saved {
                failure.lock().expect("failure").get_or_insert(error);
            }
        };
        self.claim(needed, || {
            crate::parallel::run(&pending, self.options.connections, fetch);
            Ok(())
        })?;
        failure.into_inner().expect("failure").map_or(Ok(()), Err)
    }

    fn chunk(&self, item: &Item, file: &File, index: u64, length: u64) -> Outcome<()> {
        let start = index * self.options.chunk;
        let end = (start + self.options.chunk).min(length) - 1;
        let written = Cell::new(start);
        let attempt = || {
            let offset = written.get();
            let range = format!("bytes={offset}-{end}");
            let expected = Some(format!("bytes {offset}-{end}/{length}"));
            let response = self.get(&item.url, Some(&range))?;
            let partial = response.status() == 206;
            if !partial || header(&response, "content-range") != expected {
                return Err(format!("{}: range {range} refused", item.url));
            }
            let mut reader = response.into_body().into_reader();
            let mut writer = At { file, offset };
            let copied = io::copy(&mut reader, &mut writer);
            written.set(writer.offset);
            copied.map_err(|error| format!("{}: {error}", item.url))?;
            match writer.offset > end {
                true => Ok(()),
                false => Err(format!("{}: range {range} cut short", item.url)),
            }
        };
        loop {
            let before = written.get();
            let fetched = self.retried(&item.url, self.options.retries, attempt);
            if fetched.is_ok() || written.get() == before {
                return fetched;
            }
        }
    }

    fn stream(&self, item: &Item, remote: &Remote, part: &Path) -> Outcome<()> {
        let download = || {
            let response = self.get(&item.url, None)?;
            if response.status() != 200 {
                return Err(format!("{}: HTTP {}", item.url, response.status()));
            }
            let mut output = File::create(part).map_err(text)?;
            let mut reader = response.into_body().into_reader();
            let copied = io::copy(&mut reader, &mut output).map_err(text)?;
            if remote.length.is_some_and(|length| length != copied) {
                return Err(format!("{}: cut short at {copied} bytes", item.url));
            }
            output.sync_all().map_err(text)
        };
        let needed = remote.length.unwrap_or_default();
        let retries = self.options.retries;
        self.claim(needed, || self.retried(&item.url, retries, download))
    }

    fn probe(&self, url: &str) -> Outcome<Remote> {
        self.retried(url, PROBE_RETRIES, || {
            let response = self.get(url, Some("bytes=0-0"))?;
            let number = |name: &str, separator: char| {
                let value = header(&response, name)?;
                value.rsplit(separator).next()?.parse::<u64>().ok()
            };
            let modified = header(&response, "last-modified");
            let tag = modified.or_else(|| header(&response, "etag"));
            let total = number("content-range", '/');
            match response.status().as_u16() {
                206 => Ok(Remote { length: total, tag, ranges: total.is_some() }),
                200 => Ok(Remote {
                    length: number("content-length", ' '),
                    tag,
                    ranges: false,
                }),
                status => Err(format!("{url}: HTTP {status}")),
            }
        })
    }

    fn page(&self, url: &str) -> Outcome<String> {
        self.retried(url, PROBE_RETRIES, || {
            let response = self.get(url, None)?;
            if response.status() != 200 {
                return Err(format!("{url}: HTTP {}", response.status()));
            }
            let mut bytes = Vec::new();
            let mut reader = response.into_body().into_reader();
            reader.read_to_end(&mut bytes).map_err(text)?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })
    }

    fn get(&self, url: &str, range: Option<&str>) -> Outcome<Response> {
        let request = self.agent.get(url);
        let request = match range {
            Some(range) => request.header("Range", range),
            None => request,
        };
        request.call().map_err(|error| format!("{url}: {error}"))
    }

    fn retried<T>(
        &self,
        url: &str,
        retries: u32,
        action: impl Fn() -> Outcome<T>,
    ) -> Outcome<T> {
        let host = url.split('/').nth(2).unwrap_or_default();
        let mut attempt = 0;
        loop {
            match self.limited(host, self.options.host_connections, &action) {
                Err(error) if attempt < retries => {
                    attempt += 1;
                    eprintln!("{error}; retry {attempt} of {retries}");
                    thread::sleep(Duration::from_secs(1 << attempt.min(6)));
                }
                result => return result,
            }
        }
    }

    fn limited<T>(&self, slot: &str, limit: usize, action: impl FnOnce() -> T) -> T {
        let mut taken = self.slots.lock().expect("slots");
        while taken.get(slot).is_some_and(|&count| count >= limit) {
            taken = self.freed.wait(taken).expect("slots");
        }
        *taken.entry(slot.to_string()).or_default() += 1;
        drop(taken);

        let result = action();
        let mut taken = self.slots.lock().expect("slots");
        *taken.entry(slot.to_string()).or_default() -= 1;
        self.freed.notify_all();
        result
    }

    fn claim<T>(&self, bytes: u64, action: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
        let mut claimed = self.claimed.lock().expect("claimed");
        let free = free_bytes(&self.options.data)?;
        if free < *claimed + bytes + self.options.margin {
            let (needed, free) = ((*claimed + bytes) >> 20, free >> 20);
            let margin = self.options.margin >> 20;
            return Err(format!(
                "disk: {needed} MB needed, {free} MB free, {margin} MB must stay free"
            ));
        }
        *claimed += bytes;
        drop(claimed);

        let result = action();
        *self.claimed.lock().expect("claimed") -= bytes;
        result
    }
}

fn usage() -> ! {
    let names: Vec<&str> = SOURCES.iter().map(|source| source.name).collect();
    eprintln!(
        "usage: builder fetch <data dir> [--only <name>,...] [--dry-run] \
         [--files 12] [--connections 6] [--host-connections 8] [--retries 8] \
         [--margin-gb 60] [--max-age-days 20] [--tooling <dir>]\n       \
         builder fetch --layout <data dir>\nsources: {}",
        names.join(",")
    );
    std::process::exit(2)
}

fn value<'a>(arguments: &mut impl Iterator<Item = &'a String>) -> &'a str {
    arguments.next().unwrap_or_else(|| usage())
}

fn number<'a>(arguments: &mut impl Iterator<Item = &'a String>) -> u64 {
    value(arguments).parse().unwrap_or_else(|_| usage())
}

fn print(layout: &Layout) {
    println!("open-library {}", layout.open_library.display());
    println!("wikidata {}", layout.wikidata.display());
    println!("gutenberg {}", layout.gutenberg.display());
    println!("previous {}", layout.previous.display());
    println!("models {}", layout.models.display());
    for (name, files) in &layout.unions {
        println!("{name} {}", files.join(","));
    }
    for (language, pairs) in &layout.libraries {
        pairs.iter().for_each(|pair| println!("library {language} {pair}"));
    }
    layout.missing.iter().for_each(|path| println!("missing {path}"));
}

pub fn command(arguments: &[String]) {
    let mut options = Options::new("");
    let mut data = None;
    let mut show_layout = false;
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--layout" => show_layout = true,
            "--dry-run" => options.dry_run = true,
            "--only" => {
                options.only =
                    value(&mut arguments).split(',').map(String::from).collect()
            }
            "--tooling" => options.tooling = PathBuf::from(value(&mut arguments)),
            "--files" => options.files = number(&mut arguments) as usize,
            "--connections" => options.connections = number(&mut arguments) as usize,
            "--host-connections" => {
                options.host_connections = number(&mut arguments) as usize
            }
            "--retries" => options.retries = number(&mut arguments) as u32,
            "--margin-gb" => options.margin = number(&mut arguments) * GIGABYTE,
            "--max-age-days" => options.max_age = number(&mut arguments) * DAY_SECONDS,
            _ => data = Some(PathBuf::from(argument)),
        }
    }
    let known = |name: &String| SOURCES.iter().any(|source| source.name == name);
    let Some(data) = data.filter(|_| options.only.iter().all(known)) else { usage() };
    if show_layout {
        return print(&layout(&data));
    }

    options.data = data;
    let results = Fetcher::new(options).run();
    let failures = results.iter().filter_map(|(name, result)| {
        let error = result.as_ref().err()?;
        Some(format!("failed {name}: {error}"))
    });
    let failures: Vec<String> = failures.collect();
    failures.iter().for_each(|failure| eprintln!("{failure}"));
    let ready = results.len() - failures.len();
    eprintln!("fetch: {ready} of {} sources ready", results.len());
    if !failures.is_empty() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const UNLIMITED: usize = usize::MAX;

    struct Server {
        url: String,
        ranges: Arc<Mutex<Vec<String>>>,
    }

    fn serve(body: &[u8], ranged: bool, budget: usize) -> Server {
        throttled(body, ranged, budget, UNLIMITED)
    }

    fn throttled(body: &[u8], ranged: bool, budget: usize, burst: usize) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/file", listener.local_addr().expect("address"));
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let (body, seen) = (body.to_vec(), ranges.clone());
        thread::spawn(move || {
            let mut budget = budget;
            for stream in listener.incoming().flatten() {
                answer(stream, &body, ranged, (&mut budget, burst), &seen);
            }
        });
        Server { url, ranges }
    }

    fn requested(stream: &TcpStream) -> Option<String> {
        let mut range = None;
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            if line.is_empty() {
                break;
            }
            let line = line.to_lowercase();
            range = line.strip_prefix("range: bytes=").map(String::from).or(range);
        }
        range
    }

    fn answer(
        mut stream: TcpStream,
        body: &[u8],
        ranged: bool,
        (budget, burst): (&mut usize, usize),
        seen: &Mutex<Vec<String>>,
    ) {
        let asked = requested(&stream);
        let probe = asked.as_deref() == Some("0-0");
        let range = asked.filter(|_| ranged);
        let (start, end) = match &range {
            Some(range) => {
                let (start, end) = range.split_once('-').expect("range");
                (start.parse().expect("start"), end.parse().expect("end"))
            }
            None => (0, body.len() - 1),
        };
        let status = match &range {
            Some(_) => format!(
                "206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}",
                body.len()
            ),
            None => "200 OK".to_string(),
        };
        seen.lock().expect("seen").extend(range);

        let slice = &body[start..=end];
        let sent = match probe {
            true => slice.len(),
            false => slice.len().min(*budget).min(burst),
        };
        if !probe {
            *budget -= sent;
        }
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            slice.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&slice[..sent]);
    }

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir()
            .join(format!("shelf-fetch-{name}-{}", std::process::id()));
        clear(&directory);
        fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn fetcher(data: &Path) -> Fetcher {
        let mut options = Options::new(data);
        options.chunk = 1024;
        options.retries = 0;
        options.margin = 0;
        options.connections = 1;
        Fetcher::new(options)
    }

    fn item(server: &Server, target: &Path) -> Item {
        Item {
            url: server.url.clone(),
            target: target.to_path_buf(),
            remote: None,
            sha256: None,
        }
    }

    fn body(length: usize) -> Vec<u8> {
        (0..length).map(|index| (index * 31 % 251) as u8).collect()
    }

    fn touch(data: &Path, path: &str) {
        let path = data.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, b"x").expect("fixture");
    }

    #[test]
    fn resumes_an_interrupted_transfer() {
        let data = scratch("resume");
        let target = data.join("dump.gz");
        let body = body(10 * 1024 + 500);

        let flaky = serve(&body, true, 3 * 1024 + 100);
        assert!(fetcher(&data).file(&item(&flaky, &target)).is_err());
        assert!(!target.exists());
        let sidecar = suffixed(&target, ".part.json");
        let progress: Progress = read_json(&sidecar).expect("progress");
        assert_eq!(progress.done, [0, 1, 2]);

        let steady = serve(&body, true, UNLIMITED);
        fetcher(&data).file(&item(&steady, &target)).expect("resumed");
        let ranges = steady.ranges.lock().expect("ranges").clone();
        assert_eq!(ranges.len(), 1 + 8);
        assert_eq!(ranges[1], "3072-4095");
        assert_eq!(fs::read(&target).expect("target"), body);
        assert!(!sidecar.exists() && !suffixed(&target, ".part").exists());
    }

    #[test]
    fn continues_a_cut_chunk_where_it_stopped() {
        let data = scratch("continue");
        let target = data.join("dump.gz");
        let body = body(4 * 1024);
        let server = throttled(&body, true, UNLIMITED, 600);

        fetcher(&data).file(&item(&server, &target)).expect("fetched");
        let ranges = server.ranges.lock().expect("ranges").clone();
        let first = ["0-1023", "600-1023", "1024-2047", "1624-2047"];
        assert_eq!(ranges[1..5], first);
        assert_eq!(fs::read(&target).expect("target"), body);
    }

    #[test]
    fn downloads_with_several_connections() {
        let data = scratch("parallel");
        let target = data.join("dump.gz");
        let body = body(64 * 1024 + 7);
        let server = serve(&body, true, UNLIMITED);

        let mut options = Options::new(&data);
        (options.chunk, options.margin, options.connections) = (1024, 0, 6);
        Fetcher::new(options).file(&item(&server, &target)).expect("fetched");
        assert_eq!(fs::read(&target).expect("target"), body);
    }

    #[test]
    fn restarts_without_range_support() {
        let data = scratch("restart");
        let target = data.join("dump.gz");
        let body = body(5000);
        fs::write(suffixed(&target, ".part"), vec![7; 9000]).expect("leftover");

        let flaky = serve(&body, false, 2000);
        assert!(fetcher(&data).file(&item(&flaky, &target)).is_err());
        assert!(!target.exists());

        let steady = serve(&body, false, UNLIMITED);
        fetcher(&data).file(&item(&steady, &target)).expect("restarted");
        assert!(steady.ranges.lock().expect("ranges").is_empty());
        assert_eq!(fs::read(&target).expect("target"), body);
        assert!(!suffixed(&target, ".part").exists());
    }

    #[test]
    fn adopts_complete_files_and_replaces_unfinished_ones() {
        let data = scratch("adopt");
        let target = data.join("dump.gz");
        let body = body(3000);
        let server = serve(&body, true, UNLIMITED);
        fs::write(&target, vec![7; 3000]).expect("existing");

        let status = fetcher(&data).file(&item(&server, &target)).expect("adopted");
        assert_eq!(status, "current");
        assert_eq!(*server.ranges.lock().expect("ranges"), ["0-0"]);
        assert_eq!(fs::read(&target).expect("target"), vec![7; 3000]);

        let control = suffixed(&target, ".aria2");
        fs::write(&control, b"").expect("control file");
        fetcher(&data).file(&item(&server, &target)).expect("replaced");
        assert_eq!(fs::read(&target).expect("target"), body);
        assert!(!control.exists());
    }

    #[test]
    fn refreshes_changed_files_and_keeps_unreachable_ones() {
        let data = scratch("refresh");
        let target = data.join("dump.gz");
        let (old, new) = (body(3000), body(4000));

        let first = serve(&old, true, UNLIMITED);
        fetcher(&data).file(&item(&first, &target)).expect("fetched");
        let status = fetcher(&data).file(&item(&first, &target)).expect("checked");
        assert_eq!(status, "current");

        let changed = serve(&new, true, UNLIMITED);
        fetcher(&data).file(&item(&changed, &target)).expect("refreshed");
        assert_eq!(fs::read(&target).expect("target"), new);

        let gone = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/file", gone.local_addr().expect("address"));
        drop(gone);
        let unreachable = Server { url, ranges: Arc::default() };
        let items = [item(&unreachable, &target)];
        fetcher(&data).alternatives(&items).expect("kept");
        assert_eq!(fs::read(&target).expect("target"), new);

        let absent = [item(&unreachable, &data.join("absent.gz"))];
        assert!(fetcher(&data).alternatives(&absent).is_err());
    }

    #[test]
    fn rejects_a_wrong_checksum() {
        let data = scratch("checksum");
        let target = data.join("dump.gz");
        let body = body(3000);
        let server = serve(&body, true, UNLIMITED);
        fs::write(&target, &body).expect("existing");
        let genuine = sha256(&target).expect("hash");
        fs::remove_file(&target).expect("removed");

        let checked = |sha256: &str| Item {
            sha256: Some(sha256.to_string()),
            ..item(&server, &target)
        };
        assert!(fetcher(&data).file(&checked("00")).is_err());
        assert!(!target.exists() && !suffixed(&target, ".part").exists());
        fetcher(&data).file(&checked(&genuine)).expect("verified");
        assert_eq!(fs::read(&target).expect("target"), body);
    }

    #[test]
    fn refuses_downloads_that_leave_too_little_disk() {
        let data = scratch("disk");
        let server = serve(&body(3000), true, UNLIMITED);
        let mut options = Options::new(&data);
        options.margin = u64::MAX / 2;

        let refused = Fetcher::new(options).file(&item(&server, &data.join("dump.gz")));
        assert!(refused.expect_err("refused").starts_with("disk:"));
    }

    #[test]
    fn caps_parallel_work_per_slot() {
        let fetcher = fetcher(&scratch("slots"));
        let (running, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
        crate::parallel::run(&[0; 40], 8, |_| {
            fetcher.limited("host", 3, || {
                peak.fetch_max(
                    running.fetch_add(1, Ordering::SeqCst) + 1,
                    Ordering::SeqCst,
                );
                thread::sleep(Duration::from_millis(2));
                running.fetch_sub(1, Ordering::SeqCst);
            })
        });
        assert_eq!(peak.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn picks_the_largest_then_newest_set() {
        let pattern = r"(export_\d{4}_\d{2})_part\d+\.gz";
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        let partial = names(&[
            "export_2026_10_part1.gz",
            "export_2026_10_part2.gz",
            "export_2026_11_part1.gz",
            "other.gz",
        ]);
        assert_eq!(
            newest(pattern, partial),
            ["export_2026_10_part1.gz", "export_2026_10_part2.gz"]
        );
        let single = names(&["export_2026_10_part1.gz", "export_2026_11_part1.gz"]);
        assert_eq!(newest(pattern, single), ["export_2026_11_part1.gz"]);
    }

    #[test]
    fn maps_the_data_directory_to_builder_arguments() {
        let data = scratch("layout");
        let files = [
            "dumps/bne-monomodernas.mrc",
            "dumps/bne-persona.mrc",
            "dumps/bne-recelectronicos.mrc",
            "dumps/bnf/a.zip",
            "dumps/bnf/b.zip",
            "dumps/book_json_20260101.zip",
            "dumps/book_json_20260201.zip",
            "dumps/dnb-all_lds.rdf.gz",
            "dumps/dnb-all_lds.rdf.gz.aria2",
            "dumps/sources/BooksAll.2016.part01.utf8.gz",
            "dumps/sources/BooksAll.2016.part02.utf8.gz",
            "dumps/b3kat/b3kat_export_2026_10_teil01.xml.gz",
            "dumps/b3kat/b3kat_export_2026_10_teil02.xml.gz",
            "dumps/b3kat/b3kat_export_2026_11_teil01.xml.gz",
            "previous/manifest.json",
        ];
        files.iter().for_each(|file| touch(&data, file));
        let path = |file: &str| data.join(file).display().to_string();
        let layout = layout(&data);
        let pairs = |language: &str| &layout.libraries[crate::language_index(language)].1;

        let spanish = [
            format!(
                "bne={},{}",
                path("dumps/bne-monomodernas.mrc"),
                path("dumps/bne-persona.mrc")
            ),
            format!("bne={}", path("dumps/bne-recelectronicos.mrc")),
        ];
        assert_eq!(*pairs("es"), spanish);
        let french = [
            format!("bnf={}", path("dumps/bnf/a.zip")),
            format!("bnf={}", path("dumps/bnf/b.zip")),
        ];
        assert_eq!(*pairs("fr"), french);
        let korean = [format!("nlk={}", path("dumps/book_json_20260201.zip"))];
        assert_eq!(*pairs("ko"), korean);
        let congress = format!(
            "loc_it={},{}",
            path("dumps/sources/BooksAll.2016.part01.utf8.gz"),
            path("dumps/sources/BooksAll.2016.part02.utf8.gz")
        );
        assert_eq!(*pairs("it"), [congress]);

        assert!(pairs("de").is_empty() && pairs("te").is_empty());
        assert!(layout.missing.contains(&path(r"dumps/dnb-all_lds\.rdf\.gz")));
        assert_eq!(layout.unions[0].0, "b3kat");
        assert_eq!(layout.unions[0].1.len(), 2);
        assert_eq!(layout.previous, data.join("previous"));
        assert_eq!(layout.open_library, data.join("dumps"));
    }

    #[test]
    fn names_every_source_once() {
        let names: BTreeSet<&str> = SOURCES.iter().map(|source| source.name).collect();
        assert_eq!(names.len(), SOURCES.len());
    }
}

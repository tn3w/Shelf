//! `builder union`: one pass over the B3Kat and K10plus dumps. Every dump file gets a
//! part holding its monographs with an ISBN in a shared language, then the parts are
//! split into one extract per source and language, see CONTRIBUTING.

use crate::LANGUAGES;
use crate::catalog;
use crate::dumps;
use crate::libraries::SHARED_LANGUAGES;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Instant, SystemTime};

const RECORD_START: &[u8] = b"<marc:record";
const RECORD_END: &[u8] = b"</marc:record>";
const AGENCIES: [(&[u8], &str); 2] = [(b"DE-604", "b3kat"), (b"DE-627", "k10plus")];

type Writer = GzEncoder<BufWriter<File>>;

fn position(record: &[u8], marker: &[u8]) -> Option<usize> {
    record.windows(marker.len()).position(|window| window == marker)
}

fn after<'a>(record: &'a [u8], marker: &[u8]) -> Option<&'a [u8]> {
    position(record, marker).map(|at| &record[at + marker.len()..])
}

fn slot(record: &[u8]) -> Option<(usize, usize)> {
    let fixed = after(record, b"tag=\"008\">")?;
    let code = std::str::from_utf8(fixed.get(35..38)?).ok()?;
    let language = LANGUAGES[catalog::target_language(code)?];
    let language = SHARED_LANGUAGES.iter().position(|&code| code == language)?;
    let monograph = after(record, b"leader>")?.get(6..8) == Some(b"am");
    let agency = after(record, b"tag=\"003\">")?;
    let source = AGENCIES.iter().position(|(code, _)| agency.starts_with(code))?;
    let numbered = position(record, b"tag=\"020\"").is_some();
    (monograph && numbered).then_some((source, language))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn is_fresh(output: &Path, inputs: &[PathBuf]) -> bool {
    let Some(written) = modified(output) else {
        return false;
    };
    let older =
        |input: &PathBuf| modified(input).is_some_and(|changed| changed <= written);
    inputs.iter().all(older)
}

fn temporary(path: &Path) -> PathBuf {
    path.with_extension("tmp")
}

fn create(path: &Path) -> Writer {
    let file = File::create(temporary(path)).expect("create extract");
    GzEncoder::new(BufWriter::new(file), Compression::fast())
}

fn publish(writer: Writer, path: &Path) {
    let mut file = writer.finish().expect("write extract");
    file.flush().expect("write extract");
    fs::rename(temporary(path), path).expect("rename extract");
}

fn write_record(writer: &mut Writer, record: &[u8]) {
    let start = position(record, RECORD_START).unwrap_or(0);
    let written = writer
        .write_all(&record[start..])
        .and_then(|_| writer.write_all(RECORD_END))
        .and_then(|_| writer.write_all(b"\n"));
    written.expect("write extract");
}

fn records(path: &Path, each: impl FnMut(&[u8])) {
    let location = path.to_str().expect("utf-8 path");
    let reader = dumps::open_location(location, RECORD_END);
    dumps::each_record(reader, RECORD_END, each);
}

fn write_part(input: &Path, part: &Path) -> usize {
    let mut writer = create(part);
    let mut kept = 0;
    records(input, |record| {
        if slot(record).is_some() {
            write_record(&mut writer, record);
            kept += 1;
        }
    });
    publish(writer, part);
    kept
}

fn write_parts(inputs: &[PathBuf], parts: &[PathBuf], next: &AtomicUsize) {
    loop {
        let index = next.fetch_add(1, Ordering::Relaxed);
        let Some(input) = inputs.get(index) else {
            return;
        };
        if is_fresh(&parts[index], std::slice::from_ref(input)) {
            continue;
        }
        let started = Instant::now();
        let kept = write_part(input, &parts[index]);
        let elapsed = started.elapsed();
        eprintln!("{}: {kept} records kept in {elapsed:.0?}", input.display());
    }
}

fn extracts(output: &Path) -> Vec<PathBuf> {
    let names = AGENCIES.iter().flat_map(|(_, source)| {
        let named = move |language| format!("{source}-{language}.xml.gz");
        SHARED_LANGUAGES.iter().map(named)
    });
    names.map(|name| output.join(name)).collect()
}

fn split(parts: &[PathBuf], output: &Path) {
    let extracts = extracts(output);
    if extracts.iter().all(|extract| is_fresh(extract, parts)) {
        return;
    }
    let mut writers: Vec<Writer> =
        extracts.iter().map(|extract| create(extract)).collect();
    let mut counts = vec![0usize; extracts.len()];
    for part in parts {
        records(part, |record| {
            let Some((source, language)) = slot(record) else {
                return;
            };
            let index = source * SHARED_LANGUAGES.len() + language;
            write_record(&mut writers[index], record);
            counts[index] += 1;
        });
    }
    for ((writer, extract), count) in writers.into_iter().zip(&extracts).zip(counts) {
        publish(writer, extract);
        eprintln!("{}: {count} records", extract.display());
    }
}

fn remove_stale(directory: &Path, parts: &[PathBuf]) {
    let entries = fs::read_dir(directory).expect("read parts directory");
    let stale = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| !parts.contains(path));
    stale.for_each(|path| fs::remove_file(path).expect("remove stale part"));
}

pub fn extract(output: &Path, inputs: &[PathBuf]) {
    let directory = output.join("parts");
    fs::create_dir_all(&directory).expect("create parts directory");
    let mut inputs = inputs.to_vec();
    inputs.sort_by_key(|input| input.file_name().map(|name| name.to_os_string()));
    let name = |input: &PathBuf| {
        Path::new(input.file_name().expect("dump file")).with_extension("gz")
    };
    let parts: Vec<PathBuf> =
        inputs.iter().map(|input| directory.join(name(input))).collect();
    remove_stale(&directory, &parts);
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(4, |count| count.get());
    thread::scope(|scope| {
        for _ in 0..workers.min(inputs.len()) {
            scope.spawn(|| write_parts(&inputs, &parts, &next));
        }
    });
    split(&parts, output);
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;

    fn record(agency: &str, leader: &str, language: &str, isbn: &str) -> String {
        let number = match isbn {
            "" => String::new(),
            isbn => format!(
                "<marc:datafield tag=\"020\"><marc:subfield code=\"a\">{isbn}\
                 </marc:subfield></marc:datafield>"
            ),
        };
        format!(
            "<marc:record><marc:leader>00000n{leader} a2200000 c 4500</marc:leader>\
             <marc:controlfield tag=\"003\">{agency}</marc:controlfield>\
             <marc:controlfield tag=\"008\">201023s2020    xx            000 | \
             {language} d</marc:controlfield>{number}</marc:record>\n"
        )
    }

    fn dump(path: &Path, records: &[String]) {
        let file = BufWriter::new(File::create(path).expect("create dump"));
        let mut writer = GzEncoder::new(file, Compression::fast());
        writer.write_all(records.concat().as_bytes()).expect("write dump");
        writer.finish().expect("write dump");
    }

    fn text(path: &Path) -> String {
        let mut text = String::new();
        let file = File::open(path).expect("open extract");
        GzDecoder::new(file).read_to_string(&mut text).expect("read extract");
        text
    }

    #[test]
    fn extracts_keep_numbered_monographs_in_shared_languages_and_survive_restarts() {
        let name = format!("union-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let output = directory.join("extracts");
        fs::create_dir_all(output.join("parts")).expect("create directory");
        let inputs = [directory.join("b.xml.gz"), directory.join("a.xml.gz")];
        let bavarian = [
            record("DE-604", "am", "dan", "9788702173222"),
            record("DE-604", "am", "ger", "9783150000014"),
            record("DE-604", "as", "dan", "9788702173222"),
            record("DE-604", "am", "dan", ""),
            record("DE-604", "am", "nob", "9788205334564"),
        ];
        let northern = [
            record("DE-627", "am", "hun", "9789631412345"),
            record("DE-627", "am", "ita", "9788804538660"),
            record("DE-101", "am", "hun", "9789631412345"),
        ];
        dump(&inputs[0], &bavarian);
        dump(&inputs[1], &northern);
        let leftovers =
            ["gone.gz", "a.xml.tmp"].map(|name| output.join("parts").join(name));
        for leftover in &leftovers {
            fs::write(leftover, "half written").expect("write leftover");
        }

        extract(&output, &inputs);
        let danish = output.join("b3kat-da.xml.gz");
        assert_eq!(text(&danish), bavarian[0]);
        assert_eq!(text(&output.join("b3kat-no.xml.gz")), bavarian[4]);
        assert_eq!(text(&output.join("k10plus-hu.xml.gz")), northern[0]);
        assert_eq!(text(&output.join("k10plus-da.xml.gz")), "");
        assert_eq!(extracts(&output).len(), 2 * SHARED_LANGUAGES.len());
        assert!(leftovers.iter().all(|leftover| !leftover.exists()));

        let (bytes, written) = (fs::read(&danish).unwrap(), modified(&danish));
        extract(&output, &inputs);
        assert_eq!(modified(&danish), written);
        fs::remove_file(&danish).expect("remove extract");
        extract(&output, &inputs);
        assert_eq!(fs::read(&danish).unwrap(), bytes);
        fs::remove_dir_all(&directory).expect("remove directory");
    }
}

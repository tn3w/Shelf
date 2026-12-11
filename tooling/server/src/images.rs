//! Downloads covers the way the app does, re-encodes them as AVIF and keeps them on disk.

use builder::reader::Book;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, oneshot};
use tokio::task::JoinSet;

/// Same agent as the app, see `USER_AGENT` in `Network.kt`.
pub const USER_AGENT: &str = "Shelf (https://github.com/tn3w/Shelf)";
/// Bump to re-encode every cached image.
const ENCODER: &str = "1";
const BOOK_WIDTHS: [u32; 3] = [160, 320, 640];
const AUTHOR_WIDTHS: [u32; 2] = [96, 192];
const SPEED: u8 = 7;
const MIN_SIDE: u32 = 60;
const MIN_CONTRAST: f32 = 6.0;
const MIN_DOWNLOAD: usize = 1000;
const MAX_DOWNLOAD: usize = 8 << 20;
const DOWNLOADS: usize = 32;
const MAX_REDIRECTS: usize = 5;
const HEAD_START: Duration = Duration::from_millis(400);
const SOURCE_TIMEOUT: Duration = Duration::from_secs(6);
const HEADER_BYTES: usize = 1800;
const SYNTHETIC: u32 = 1_000_000_000;
const MISSING_FOR: Duration = Duration::from_secs(30 * 86400);
const UNAVAILABLE_FOR: Duration = Duration::from_secs(900);

const PLACEHOLDER_HASHES: [&str; 9] = [
    "8bf2a9cd37b94da1ed83f086f43a738f1f019deb65cf985e3e0e3c67c1cccfdf",
    "bb49df40d81c350fec267825e160f2c535df58a90e2196e6576095983e5aa36d",
    "a9af512c1e52ed9cafd06b8f212bf13940976703ee3a38573df558e28ce31a21",
    "e3f8c414b288cbdf4e6d1e00eb6d3826157d10a5b5628b9318f726ea490eca12",
    "9a7d8d19a70d6b6011b74850b98f18228e8a97bfb673e0268fa2ab8ce54f1690",
    "b5ef1d4bff2d0f057b6b8239c03c08bfe44206c7f5ae92fe05864f22ad3eb7b9",
    "f84e75694fef8121d7fed94ab7f1a92751e48188e512d66207498f6825fc9408",
    "5acac714aa0a2e0fe540b28d371d10248a0f3e1ddd466a92233be75f3cc7047f",
    "064f59cc5c082ad3c25499d4428076fa0ebb38810015ecacd6135b99573e96c7",
];

const DNB: u8 = 1;
const DIGAR: u8 = 2;
const ISBN_COVER: u8 = 3;
const BOOKBITES: u8 = 4;

/// The address the app itself would load, see `Book.coverUrl("L")`: an Open Library
/// cover id wins over a library cover.
pub fn cover_url(book: &Book) -> Option<String> {
    if book.cover != 0 {
        return Some(format!("https://covers.openlibrary.org/b/id/{}-L.jpg", book.cover));
    }
    let cover = book.library_cover.as_ref()?;
    let key = &cover.key;
    Some(match cover.source {
        DNB => format!("https://portal.dnb.de/opac/mvb/cover?isbn={key}"),
        DIGAR => format!("https://www.digar.ee/arhiiv/nlib-digar:{key}?thumb=1"),
        ISBN_COVER => {
            format!("https://covers.openlibrary.org/b/isbn/{key}-L.jpg?default=false")
        }
        BOOKBITES => format!("https://bookbites-prod-se.covers.bookbites.com/{key}"),
        _ => return None,
    })
}

/// The archive.org file an Open Library cover id is stored in, one redirect shorter.
fn archived(id: u32) -> String {
    let path = if id < 8_000_000 {
        let item = format!("olcovers{}", id / 10_000);
        format!("{item}/{item}-L.zip/{id}-L.jpg")
    } else {
        let item = format!("l_covers_{:04}", id / 1_000_000);
        let zip = format!("{item}_{:02}.zip", id / 10_000 % 100);
        format!("{item}/{zip}/{id:010}-L.jpg")
    };
    format!("https://archive.org/download/{path}")
}

pub fn isbn10(isbn: &str) -> Option<String> {
    let body = isbn.strip_prefix("978")?.get(..9)?;
    let digits = body.chars().map(|digit| digit.to_digit(10));
    let weighted =
        digits.zip((2..=10).rev()).map(|(digit, weight)| Some(digit? * weight));
    let sum: u32 = weighted.sum::<Option<u32>>()?;
    let check = (11 - sum % 11) % 11;
    Some(format!(
        "{body}{}",
        if check == 10 { 'X' } else { char::from(b'0' + check as u8) }
    ))
}

/// Google Books and Amazon by ISBN. Open Library limits ISBN lookups to 100 per address
/// in five minutes, so it is only asked for catalogue covers.
fn isbn_covers(isbn: &str) -> Vec<String> {
    let mut urls = vec![format!(
        "https://books.google.com/books/content?vid=ISBN{isbn}\
             &printsec=frontcover&img=1&zoom=1&fife=w800"
    )];
    urls.extend(isbn10(isbn).map(|short| {
        format!("https://images-na.ssl-images-amazon.com/images/P/{short}.01.L.jpg")
    }));
    urls
}

/// Sources of a book's cover, best first: the catalogue's cover, then its ISBNs at Google
/// Books and Amazon, then the Open Library work's first cover. Open Library limits cover
/// lookups by ISBN or work per address, so the work's cover id comes from its record.
pub fn book_sources(book: &Book, isbns: &[String]) -> Vec<Vec<String>> {
    let catalogue = match &book.library_cover {
        _ if book.cover != 0 => {
            vec![cover_url(book).unwrap_or_default(), archived(book.cover)]
        }
        Some(cover) if cover.source == ISBN_COVER => {
            [cover_url(book).into_iter().collect(), isbn_covers(&cover.key)].concat()
        }
        _ => cover_url(book).into_iter().collect(),
    };
    let by_isbn = isbns.iter().flat_map(|isbn| isbn_covers(isbn)).collect();
    let work = (book.work < SYNTHETIC)
        .then(|| format!("https://openlibrary.org/works/OL{}W.json", book.work));
    let tiers = [catalogue, by_isbn, work.into_iter().collect()];
    tiers.into_iter().filter(|tier: &Vec<String>| !tier.is_empty()).collect()
}

/// Largest author photo; every width is encoded from it.
pub fn author_url(number: u32) -> String {
    format!("https://covers.openlibrary.org/a/olid/OL{number}A-L.jpg?default=false")
}

/// Box an image is scaled to cover, like `ContentScale.Crop` in the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Book,
    Author,
}

impl Shape {
    pub fn widths(self) -> &'static [u32] {
        match self {
            Shape::Book => &BOOK_WIDTHS,
            Shape::Author => &AUTHOR_WIDTHS,
        }
    }

    fn height(self, width: u32) -> u32 {
        match self {
            Shape::Book => width * 3 / 2,
            Shape::Author => width,
        }
    }
}

enum Download {
    Found(DynamicImage),
    Missing,
    Failed,
}

pub enum Outcome {
    Found(Vec<u8>),
    Missing,
    Unavailable,
}

pub struct Images {
    client: reqwest::Client,
    directory: PathBuf,
    downloads: Arc<Semaphore>,
    encodes: Arc<Semaphore>,
}

pub fn key(url: &str) -> String {
    let hash = Sha256::digest(format!("{ENCODER}\n{url}"));
    hash[..12].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_placeholder(bytes: &[u8]) -> bool {
    let header = &bytes[..bytes.len().min(HEADER_BYTES)];
    [bytes, header].iter().any(|part| {
        let hash: String =
            Sha256::digest(part).iter().map(|byte| format!("{byte:02x}")).collect();
        PLACEHOLDER_HASHES.contains(&hash.as_str())
    })
}

fn blank_depth(limit: u32, length: u32, sample: impl Fn(u32, u32) -> u8) -> u32 {
    let is_blank = |&depth: &u32| {
        let (low, high) = (0..length)
            .map(|position| sample(depth, position))
            .fold((u8::MAX, u8::MIN), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        high - low <= 20 && (low >= 225 || high <= 30)
    };
    (0..limit).take_while(is_blank).count() as u32
}

/// Cuts white or black scanner margins.
fn trim_borders(image: DynamicImage) -> DynamicImage {
    let gray = image.to_luma8();
    let (width, height) = gray.dimensions();
    let (limit_x, limit_y) = (width / 8, height / 8);
    let top = blank_depth(limit_y, width, |depth, at| gray.get_pixel(at, depth)[0]);
    let bottom = blank_depth(limit_y, width, |depth, at| {
        gray.get_pixel(at, height - 1 - depth)[0]
    });
    let left = blank_depth(limit_x, height, |depth, at| gray.get_pixel(depth, at)[0]);
    let right = blank_depth(limit_x, height, |depth, at| {
        gray.get_pixel(width - 1 - depth, at)[0]
    });
    image.crop_imm(left, top, width - left - right, height - top - bottom)
}

fn contrast(gray: &GrayImage) -> f32 {
    let count = gray.pixels().len() as f32;
    let mean = gray.pixels().map(|pixel| f32::from(pixel[0])).sum::<f32>() / count;
    let variance =
        gray.pixels().map(|pixel| (f32::from(pixel[0]) - mean).powi(2)).sum::<f32>();
    (variance / count).sqrt()
}

/// Scales down until the image just covers `width` by the shape's height. The aspect
/// ratio stays, so the app can still pick the front of a wide cover spread.
fn cover(image: &DynamicImage, shape: Shape, width: u32) -> DynamicImage {
    let height = shape.height(width);
    let scale = f64::max(
        f64::from(width) / f64::from(image.width()),
        f64::from(height) / f64::from(image.height()),
    );
    if scale >= 1.0 {
        return image.clone();
    }
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    image.resize_exact(
        scaled(image.width()),
        scaled(image.height()),
        FilterType::Lanczos3,
    )
}

/// Smaller images get more quality per pixel; their artefacts show more.
fn quality(width: u32) -> f32 {
    if width <= 200 { 62.0 } else { 56.0 }
}

/// 8-bit is twice as fast as ravif's default 10-bit at the same size for 8-bit JPEG
/// sources. Speed 7 keeps files about a fifth smaller than 9 and 10, which matters more
/// than encode time since every image is encoded once and then served from the edge.
fn avif(image: &DynamicImage) -> Option<Vec<u8>> {
    use rgb::FromSlice;
    let rgb = image.to_rgb8();
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    let encoder = ravif::Encoder::new()
        .with_quality(quality(rgb.width()))
        .with_speed(SPEED)
        .with_bit_depth(ravif::BitDepth::Eight)
        .with_num_threads(Some(1));
    let pixels = rgb.as_raw().as_rgb();
    let encoded = encoder.encode_rgb(ravif::Img::new(pixels, width, height)).ok()?;
    Some(encoded.avif_file)
}

/// Decodes a download, `None` when it is not a real cover.
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    if is_placeholder(bytes) {
        return None;
    }
    let image = trim_borders(image::load_from_memory(bytes).ok()?);
    if image.width() < MIN_SIDE || image.height() < MIN_SIDE {
        return None;
    }
    (contrast(&image.to_luma8()) >= MIN_CONTRAST).then_some(image)
}

#[cfg(test)]
fn encode(bytes: &[u8], shape: Shape, width: u32) -> Option<Vec<u8>> {
    avif(&cover(&decode(bytes)?, shape, width))
}

fn follow_https(attempt: reqwest::redirect::Attempt) -> reqwest::redirect::Action {
    if attempt.previous().len() >= MAX_REDIRECTS || attempt.url().scheme() != "https" {
        return attempt.stop();
    }
    attempt.follow()
}

fn store(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temporary = path.with_extension("part");
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

fn is_recent(path: &Path, lifetime: Duration) -> bool {
    let modified = std::fs::metadata(path).and_then(|metadata| metadata.modified());
    modified.is_ok_and(|time| time.elapsed().is_ok_and(|age| age < lifetime))
}

/// Encodes `image` at `width`, reusing `previous` when the scaled size is the same, as
/// for small sources that every larger width leaves unscaled.
fn encode_reusing(
    image: &DynamicImage,
    shape: Shape,
    width: u32,
    previous: &mut Option<((u32, u32), Vec<u8>)>,
) -> Option<Vec<u8>> {
    let scaled = cover(image, shape, width);
    let size = (scaled.width(), scaled.height());
    if let Some((_, avif)) = previous.as_ref().filter(|(known, _)| *known == size) {
        return Some(avif.clone());
    }
    let encoded = avif(&scaled)?;
    *previous = Some((size, encoded.clone()));
    Some(encoded)
}

/// Sends the requested width as soon as it is encoded, then stores the shape's other
/// widths so later sizes of the same cover need no second download.
fn encode_all(
    image: DynamicImage,
    shape: Shape,
    wanted: (u32, PathBuf),
    others: Vec<(u32, PathBuf)>,
    sender: oneshot::Sender<Option<Vec<u8>>>,
) {
    let mut previous = None;
    let first = encode_reusing(&image, shape, wanted.0, &mut previous);
    if let Some(avif) = &first {
        store(&wanted.1, avif);
    }
    let _ = sender.send(first);
    for (width, path) in others.into_iter().filter(|(_, path)| !path.exists()) {
        if let Some(avif) = encode_reusing(&image, shape, width, &mut previous) {
            store(&path, &avif);
        }
    }
}

impl Images {
    pub fn new(directory: PathBuf) -> Images {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(12))
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::custom(follow_https))
            .build()
            .expect("http client");
        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        let encoders = (cpus / 2).max(1);
        Images {
            client,
            directory,
            downloads: Arc::new(Semaphore::new(DOWNLOADS)),
            encodes: Arc::new(Semaphore::new(encoders)),
        }
    }

    fn file(&self, url: &str, name: &str) -> PathBuf {
        let key = key(url);
        self.directory.join(&key[..2]).join(format!("{key}.{name}"))
    }

    fn image_file(&self, url: &str, width: u32) -> PathBuf {
        self.file(url, &format!("{width}.avif"))
    }

    /// Remembers a source without a usable image, or one that failed, so repeats skip
    /// the download until the marker is older than its lifetime.
    async fn remember(&self, url: &str, outcome: Outcome) -> Outcome {
        let name = match outcome {
            Outcome::Missing => "absent",
            Outcome::Unavailable => "unavailable",
            Outcome::Found(_) => return outcome,
        };
        let path = self.file(url, name);
        tokio::task::spawn_blocking(move || store(&path, b"")).await.ok();
        outcome
    }

    fn remembered(&self, url: &str) -> Option<Outcome> {
        if is_recent(&self.file(url, "absent"), MISSING_FOR) {
            return Some(Outcome::Missing);
        }
        let failed = is_recent(&self.file(url, "unavailable"), UNAVAILABLE_FOR);
        failed.then_some(Outcome::Unavailable)
    }

    /// The first usable image of the best tier; tiers start `HEAD_START` apart and the
    /// rest are dropped once no better tier can still answer. `Err` when none was found
    /// and a source failed.
    async fn first_found(
        &self,
        tiers: &[Vec<String>],
    ) -> Result<Option<DynamicImage>, ()> {
        let mut running = JoinSet::new();
        let mut pending = vec![0; tiers.len()];
        for (tier, urls) in tiers.iter().enumerate() {
            pending[tier] = urls.len();
            for url in urls.iter().cloned() {
                let (client, permits) = (self.client.clone(), self.downloads.clone());
                let wait = HEAD_START * tier as u32;
                running.spawn(async move {
                    (tier, candidate(client, permits, url, wait).await)
                });
            }
        }
        let (mut best, mut failed) = (None::<(usize, DynamicImage)>, false);
        while let Some(Ok((tier, download))) = running.join_next().await {
            pending[tier] -= 1;
            match download {
                Download::Found(image)
                    if best.as_ref().is_none_or(|(known, _)| tier < *known) =>
                {
                    best = Some((tier, image));
                }
                Download::Failed => failed = true,
                _ => {}
            }
            if let Some((known, _)) = &best
                && pending[..*known].iter().all(|&count| count == 0)
            {
                break;
            }
        }
        match best {
            Some((_, image)) => Ok(Some(image)),
            None if failed => Err(()),
            None => Ok(None),
        }
    }

    /// The best cover of `sources` as AVIF at `width`, one of the shape's widths, kept
    /// under the first source.
    pub async fn get(
        &self,
        sources: &[Vec<String>],
        shape: Shape,
        width: u32,
    ) -> Outcome {
        let Some(url) = sources.iter().flatten().next() else {
            return Outcome::Missing;
        };
        let path = self.image_file(url, width);
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Outcome::Found(bytes);
        }
        if let Some(outcome) = self.remembered(url) {
            return outcome;
        }
        let outcome = self.fetch(url, sources, shape, width, path).await;
        self.remember(url, outcome).await
    }

    async fn fetch(
        &self,
        url: &str,
        sources: &[Vec<String>],
        shape: Shape,
        width: u32,
        path: PathBuf,
    ) -> Outcome {
        let image = match self.first_found(sources).await {
            Ok(Some(image)) => image,
            Ok(None) => return Outcome::Missing,
            Err(()) => return Outcome::Unavailable,
        };
        let Ok(permit) = self.encodes.clone().acquire_owned().await else {
            return Outcome::Unavailable;
        };
        let others = shape.widths().iter().filter(|&&other| other != width);
        let others = others.map(|&other| (other, self.image_file(url, other))).collect();
        let (sender, receiver) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            encode_all(image, shape, (width, path), others, sender);
            drop(permit);
        });
        match receiver.await {
            Ok(Some(avif)) => Outcome::Found(avif),
            _ => Outcome::Missing,
        }
    }
}

async fn candidate(
    client: reqwest::Client,
    permits: Arc<Semaphore>,
    url: String,
    wait: Duration,
) -> Download {
    tokio::time::sleep(wait).await;
    let url = match url.strip_suffix(".json") {
        Some(_) => match work_cover(&client, &url).await {
            Ok(Some(id)) => format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"),
            Ok(None) => return Download::Missing,
            Err(()) => return Download::Failed,
        },
        None => url,
    };
    let bytes = match download(&client, &permits, &url).await {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Download::Missing,
        Err(()) => return Download::Failed,
    };
    match tokio::task::spawn_blocking(move || decode(&bytes)).await {
        Ok(Some(image)) => Download::Found(image),
        _ => Download::Missing,
    }
}

/// The first cover id of an Open Library work record, `Err` when it could not be read.
async fn work_cover(client: &reqwest::Client, url: &str) -> Result<Option<u64>, ()> {
    let request = client.get(url).timeout(SOURCE_TIMEOUT);
    let response = request.send().await.map_err(drop)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let record: serde_json::Value =
        response.error_for_status().map_err(drop)?.json().await.map_err(drop)?;
    let covers = record["covers"].as_array().into_iter().flatten();
    Ok(covers.filter_map(serde_json::Value::as_u64).find(|&id| id > 0))
}

/// `Ok(None)` when the source answered without a usable image.
async fn download(
    client: &reqwest::Client,
    permits: &Semaphore,
    url: &str,
) -> Result<Option<Vec<u8>>, ()> {
    let _permit = permits.acquire().await.map_err(drop)?;
    let request = client.get(url).timeout(SOURCE_TIMEOUT);
    let response = request.send().await.map_err(drop)?;
    let status = response.status();
    if status.is_server_error() || status.as_u16() == 429 {
        return Err(());
    }
    let oversized =
        response.content_length().is_some_and(|length| length > MAX_DOWNLOAD as u64);
    if !status.is_success() || oversized {
        return Ok(None);
    }
    let bytes = response.bytes().await.map_err(drop)?;
    Ok((MIN_DOWNLOAD..=MAX_DOWNLOAD).contains(&bytes.len()).then(|| bytes.to_vec()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use builder::reader::LibraryCover;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    pub fn png(image: &RgbImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    pub fn gradient(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        })
    }

    #[test]
    fn small_flat_and_broken_images_are_rejected() {
        assert!(encode(&png(&gradient(40, 40)), Shape::Book, 160).is_none());
        let flat = RgbImage::from_pixel(200, 300, Rgb([120, 130, 140]));
        assert!(encode(&png(&flat), Shape::Book, 160).is_none());
        assert!(encode(b"<html>not an image</html>", Shape::Book, 160).is_none());
    }

    #[test]
    fn scanner_borders_are_trimmed() {
        let mut scan = RgbImage::from_pixel(200, 300, Rgb([255, 255, 255]));
        for (x, y, pixel) in gradient(160, 260).enumerate_pixels() {
            scan.put_pixel(x + 20, y + 20, *pixel);
        }
        let trimmed = trim_borders(DynamicImage::ImageRgb8(scan));
        assert_eq!((trimmed.width(), trimmed.height()), (160, 260));
    }

    #[test]
    fn widths_are_encoded_as_avif() {
        let source = png(&gradient(700, 1050));
        let small = encode(&source, Shape::Book, 160).unwrap();
        let large = encode(&source, Shape::Book, 640).unwrap();
        assert_eq!(&small[4..12], b"ftypavif");
        assert!(small.len() < large.len());
    }

    #[test]
    fn images_cover_their_box_without_upscaling() {
        let spread =
            cover(&DynamicImage::ImageRgb8(gradient(1200, 600)), Shape::Book, 320);
        assert_eq!((spread.width(), spread.height()), (960, 480));
        let tall = cover(&DynamicImage::ImageRgb8(gradient(400, 1200)), Shape::Book, 160);
        assert_eq!((tall.width(), tall.height()), (160, 480));
        let small = cover(&DynamicImage::ImageRgb8(gradient(80, 120)), Shape::Book, 320);
        assert_eq!((small.width(), small.height()), (80, 120));
        let face = cover(&DynamicImage::ImageRgb8(gradient(300, 400)), Shape::Author, 96);
        assert_eq!((face.width(), face.height()), (96, 128));
    }

    #[test]
    fn urls_match_the_app() {
        let book = |cover, library_cover| Book {
            work: 1,
            title: String::new(),
            subtitle: String::new(),
            alternate: String::new(),
            authors: Vec::new(),
            year: 0,
            cover,
            tags: Vec::new(),
            themes: Vec::new(),
            library_cover,
            language: String::new(),
        };
        let library = |source, key: &str| {
            cover_url(&book(0, Some(LibraryCover { source, key: key.to_string() })))
        };
        let opened = book(42, Some(LibraryCover { source: DNB, key: "1".to_string() }));
        assert_eq!(
            cover_url(&opened).unwrap(),
            "https://covers.openlibrary.org/b/id/42-L.jpg"
        );
        assert!(library(DNB, "9783570501320").unwrap().ends_with("isbn=9783570501320"));
        assert_eq!(
            library(BOOKBITES, "9789176291689").unwrap(),
            "https://bookbites-prod-se.covers.bookbites.com/9789176291689"
        );
        assert_eq!(
            library(DIGAR, "123").unwrap(),
            "https://www.digar.ee/arhiiv/nlib-digar:123?thumb=1"
        );
        assert!(library(ISBN_COVER, "9780747532699").unwrap().contains("/b/isbn/"));
        assert!(library(9, "1").is_none() && cover_url(&book(0, None)).is_none());
        assert_eq!(
            author_url(7),
            "https://covers.openlibrary.org/a/olid/OL7A-L.jpg?default=false"
        );
    }

    #[test]
    fn small_sources_are_encoded_once_for_every_larger_width() {
        let image = DynamicImage::ImageRgb8(gradient(200, 300));
        let mut previous = None;
        let medium = encode_reusing(&image, Shape::Book, 320, &mut previous).unwrap();
        let encoded = previous.as_ref().map(|(_, avif)| avif.as_ptr());
        let large = encode_reusing(&image, Shape::Book, 640, &mut previous).unwrap();
        assert_eq!(medium, large);
        assert_eq!(previous.as_ref().map(|(_, avif)| avif.as_ptr()), encoded);
        let small = encode_reusing(&image, Shape::Book, 160, &mut previous).unwrap();
        assert!(small.len() < large.len());
    }

    #[tokio::test]
    async fn failed_sources_are_remembered_until_their_marker_expires() {
        let directory =
            std::env::temp_dir().join(format!("covers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let images = Images::new(directory.clone());
        let url = "https://unreachable.invalid/cover.jpg";
        let sources = [vec![url.to_string()]];
        let get = || images.get(&sources, Shape::Book, 160);
        assert!(matches!(get().await, Outcome::Unavailable));
        assert!(images.file(url, "unavailable").exists());
        assert!(matches!(images.remembered(url), Some(Outcome::Unavailable)));
        store(&images.file(url, "absent"), b"");
        assert!(matches!(get().await, Outcome::Missing));
        let old = std::time::SystemTime::now() - MISSING_FOR - Duration::from_secs(1);
        for name in ["absent", "unavailable"] {
            let file = std::fs::File::options().write(true).open(images.file(url, name));
            file.unwrap().set_modified(old).unwrap();
        }
        assert!(images.remembered(url).is_none());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn archived_covers_skip_the_open_library_redirect() {
        assert_eq!(
            archived(6_498_519),
            "https://archive.org/download/olcovers649/olcovers649-L.zip/6498519-L.jpg"
        );
        assert!(
            archived(12_345_678)
                .ends_with("l_covers_0012/l_covers_0012_34.zip/0012345678-L.jpg")
        );
    }

    #[test]
    fn isbn13_converts_to_amazon_isbn10() {
        assert_eq!(isbn10("9780747532699").as_deref(), Some("0747532699"));
        assert_eq!(isbn10("9780804429573").as_deref(), Some("080442957X"));
        assert!(isbn10("9791234567896").is_none());
    }

    #[test]
    fn placeholders_match_by_whole_file_or_header() {
        assert!(!is_placeholder(&png(&gradient(200, 300))));
        let header = vec![7u8; HEADER_BYTES];
        let hash: String =
            Sha256::digest(&header).iter().map(|byte| format!("{byte:02x}")).collect();
        assert!(!PLACEHOLDER_HASHES.contains(&hash.as_str()));
    }

    #[test]
    fn books_fall_back_from_catalogue_cover_to_isbns_and_work() {
        let book = |work, cover, library_cover| Book {
            work,
            title: String::new(),
            subtitle: String::new(),
            alternate: String::new(),
            authors: Vec::new(),
            year: 0,
            cover,
            tags: Vec::new(),
            themes: Vec::new(),
            library_cover,
            language: String::new(),
        };
        let isbns = ["9780747532699".to_string()];
        let opened = book_sources(&book(5, 42, None), &isbns);
        assert_eq!(opened.len(), 3);
        assert_eq!(opened[2][0], "https://openlibrary.org/works/OL5W.json");
        assert_eq!(opened[0][0], "https://covers.openlibrary.org/b/id/42-L.jpg");
        assert!(opened[1].iter().any(|url| url.contains("0747532699.01.L.jpg")));
        let isbn_cover = LibraryCover { source: ISBN_COVER, key: "9780747532699".into() };
        let library = book_sources(&book(SYNTHETIC + 1, 0, Some(isbn_cover)), &[]);
        assert_eq!(library.len(), 1);
        assert!(library[0].iter().any(|url| url.contains("books.google.com")));
        assert!(book_sources(&book(SYNTHETIC + 2, 0, None), &[]).is_empty());
    }

    #[test]
    fn keys_depend_on_the_source() {
        assert_eq!(key("a"), key("a"));
        assert_ne!(key("a"), key("b"));
        assert_eq!(key("a").len(), 24);
    }
}

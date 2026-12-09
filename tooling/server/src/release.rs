//! Finds the newest catalogue release on GitHub and mirrors it into a directory: the
//! website database (`books.json` and the parts it lists, joined into `books.bin`) of
//! the newest release that has one. Until one does, the layout `publish` uploads:
//! manifest.json, the segments it lists (older chain parts live in earlier releases),
//! works.bin, extras.bin and people.bin.

use crate::images::USER_AGENT;
use crate::library::WEB;
use builder::reader::release_order;
use builder::web::manifest_entries;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const RELEASES: &str = "https://api.github.com/repos/tn3w/Shelf/releases?per_page=100";
const SIDECARS: [&str; 3] = ["works.bin", "extras.bin", "people.bin"];
const WEB_INDEX: &str = "books.json";
const MANIFEST: &str = "manifest.json";
const MAX_RELEASE: usize = 16;

pub struct Published {
    pub release: String,
    assets: Vec<(String, String)>,
}

/// Release labels look like `2026-10-31` or `2026-10-31-1`.
pub fn is_release(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_RELEASE
        && label.split('-').all(|part| {
            !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(1800))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| error.to_string())
}

fn published(release: &serde_json::Value) -> Option<Published> {
    let tag = release["tag_name"].as_str()?;
    let label = tag.strip_prefix("catalogue-").filter(|label| is_release(label))?;
    if release["draft"].as_bool() == Some(true) {
        return None;
    }
    let assets: Vec<(String, String)> = release["assets"]
        .as_array()?
        .iter()
        .filter_map(|asset| {
            let name = asset["name"].as_str()?.to_string();
            Some((name, asset["browser_download_url"].as_str()?.to_string()))
        })
        .collect();
    let published = Published { release: label.to_string(), assets };
    let usable = published.has(WEB_INDEX) || published.has(MANIFEST);
    usable.then_some(published)
}

impl Published {
    fn has(&self, name: &str) -> bool {
        self.asset(name).is_some()
    }

    fn asset(&self, name: &str) -> Option<&str> {
        let found = self.assets.iter().find(|(known, _)| known == name);
        found.map(|(_, url)| url.as_str())
    }

    /// Whether this replaces the loaded release `current`: a newer one, or the first
    /// website database while the release layout is loaded (`web` false).
    fn replaces(&self, current: Option<&str>, web: bool) -> bool {
        let newer = |current| release_order(&self.release, current) == Ordering::Greater;
        (self.has(WEB_INDEX) && !web) || current.is_none_or(newer)
    }
}

/// The newest published catalogue release with a website database, else the newest
/// with a manifest.
pub fn pick(releases: &serde_json::Value) -> Option<Published> {
    let found = releases.as_array()?.iter().filter_map(published);
    found.max_by(|a, b| {
        let newer = release_order(&a.release, &b.release);
        a.has(WEB_INDEX).cmp(&b.has(WEB_INDEX)).then(newer)
    })
}

/// The newest release, or `None` when `current`, loaded from a website database when
/// `web`, is already it.
pub async fn newer(
    client: &reqwest::Client,
    current: Option<&str>,
    web: bool,
) -> Result<Option<Published>, String> {
    let response = client.get(RELEASES).send().await.and_then(|r| r.error_for_status());
    let releases: serde_json::Value = response
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let published = pick(&releases).ok_or("no usable catalogue release")?;
    Ok(published.replaces(current, web).then_some(published))
}

/// Streams `urls` one after another into `target`, checked against `sha256`.
async fn download(
    client: &reqwest::Client,
    urls: &[&str],
    target: &Path,
    sha256: Option<&str>,
) -> Result<(), String> {
    let partial = target.with_extension("part");
    let mut file = tokio::fs::File::create(&partial).await.map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    for url in urls {
        let failed = |error: reqwest::Error| format!("{url}: {error}");
        let sent = client.get(*url).send().await;
        let mut response = sent.and_then(|r| r.error_for_status()).map_err(failed)?;
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(|error| error.to_string())?;
        }
    }
    file.flush().await.map_err(|error| error.to_string())?;
    let digest: String =
        hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if sha256.is_some_and(|expected| expected != digest) {
        return Err(format!("{}: checksum mismatch", target.display()));
    }
    tokio::fs::rename(&partial, target).await.map_err(|error| error.to_string())
}

async fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let text = tokio::fs::read(path).await.map_err(|error| error.to_string())?;
    serde_json::from_slice(&text).map_err(|error| error.to_string())
}

/// Joins the parts `books.json` lists into `books.bin`, checked against its SHA-256.
async fn mirror_web(
    client: &reqwest::Client,
    published: &Published,
    index_url: &str,
    next: &Path,
) -> Result<(), String> {
    download(client, &[index_url], &next.join(WEB_INDEX), None).await?;
    let index = read_json(&next.join(WEB_INDEX)).await?;
    let parts = index["parts"].as_array().ok_or("index without parts")?;
    let urls: Option<Vec<&str>> =
        parts.iter().map(|part| published.asset(part.as_str()?)).collect();
    let urls = urls.filter(|urls| !urls.is_empty()).ok_or("index part not released")?;
    let sha256 = index["sha256"].as_str().ok_or("index without sha256")?;
    download(client, &urls, &next.join(WEB), Some(sha256)).await
}

/// Fills `next` with `published`, linking segments `current` already holds.
pub async fn mirror(
    client: &reqwest::Client,
    published: &Published,
    current: &Path,
    next: &Path,
) -> Result<(), String> {
    let _ = tokio::fs::remove_dir_all(next).await;
    tokio::fs::create_dir_all(next).await.map_err(|error| error.to_string())?;
    if let Some(index_url) = published.asset(WEB_INDEX) {
        return mirror_web(client, published, index_url, next).await;
    }
    let manifest_url = published.asset(MANIFEST).ok_or("no manifest")?;
    download(client, &[manifest_url], &next.join(MANIFEST), None).await?;
    let manifest = read_json(&next.join(MANIFEST)).await?;
    let entries = manifest["segments"].as_array().cloned().unwrap_or_default();
    for (entry, (_, _, id)) in entries.iter().zip(manifest_entries(&manifest)) {
        let name = format!("{id}.bin");
        let size = entry["size"].as_u64();
        let known = std::fs::metadata(current.join(&name)).ok().map(|meta| meta.len());
        if known.is_some() && known == size {
            std::fs::hard_link(current.join(&name), next.join(&name))
                .or_else(|_| {
                    std::fs::copy(current.join(&name), next.join(&name)).map(drop)
                })
                .map_err(|error| error.to_string())?;
            continue;
        }
        let url = entry["url"].as_str().ok_or("segment without url")?;
        download(client, &[url], &next.join(&name), entry["sha256"].as_str()).await?;
    }
    for name in SIDECARS {
        if let Some(url) = published.asset(name) {
            download(client, &[url], &next.join(name), None).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_catalogue_release_with_a_manifest_is_picked() {
        let asset = |name: &str| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("https://x/{name}"),
            })
        };
        let releases = serde_json::json!([
            {"tag_name": "v1.5.0", "assets": [asset("manifest.json")]},
            {"tag_name": "catalogue-2026-12-05", "draft": true,
             "assets": [asset("manifest.json")]},
            {"tag_name": "catalogue-2026-11-05", "assets": [asset("covers.bin")]},
            {"tag_name": "catalogue-2026-10-31", "assets": [asset("manifest.json")]},
            {"tag_name": "catalogue-2026-10-30", "assets": [asset("manifest.json")]},
        ]);
        let picked = pick(&releases).unwrap();
        assert_eq!(picked.release, "2026-10-31");
        assert_eq!(picked.assets[0].1, "https://x/manifest.json");
    }

    #[test]
    fn releases_with_a_website_database_win() {
        let assets = |names: &[&str]| -> Vec<serde_json::Value> {
            let asset = |name: &&str| {
                serde_json::json!({
                    "name": name,
                    "browser_download_url": format!("https://x/{name}"),
                })
            };
            names.iter().map(asset).collect()
        };
        let releases = serde_json::json!([
            {"tag_name": "catalogue-2026-12-10", "assets": assets(&[MANIFEST])},
            {"tag_name": "catalogue-2026-12-08",
             "assets": assets(&[MANIFEST, WEB_INDEX, WEB])},
            {"tag_name": "catalogue-2026-12-07", "assets": assets(&[WEB_INDEX, WEB])},
        ]);
        let picked = pick(&releases).unwrap();
        assert_eq!(picked.release, "2026-12-08");
        assert_eq!(picked.asset(WEB), Some("https://x/books.bin"));
        assert!(picked.replaces(None, false));
        assert!(picked.replaces(Some("2026-12-08"), false));
        assert!(!picked.replaces(Some("2026-12-08"), true));
        assert!(picked.replaces(Some("2026-12-07"), true));
    }

    async fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = files.into_iter().fold(axum::Router::new(), |router, file| {
            let (name, bytes) = file;
            let answer = move || {
                let bytes = bytes.clone();
                async move { bytes }
            };
            router.route(&format!("/{name}"), axum::routing::get(answer))
        });
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn website_database_parts_are_joined_and_checked() {
        let whole = b"firstsecond";
        let digest: String =
            Sha256::digest(whole).iter().map(|byte| format!("{byte:02x}")).collect();
        for (sha256, valid) in [(digest, true), ("0".repeat(64), false)] {
            let parts = ["books.bin.0", "books.bin.1"];
            let index = serde_json::json!({"sha256": sha256, "parts": parts});
            let files = vec![
                (WEB_INDEX, index.to_string().into_bytes()),
                (parts[0], b"first".to_vec()),
                (parts[1], b"second".to_vec()),
            ];
            let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
            let base = serve(files).await;
            let asset = |name: &&str| (name.to_string(), format!("{base}/{name}"));
            let published = Published {
                release: "2026-12-08".to_string(),
                assets: names.iter().map(asset).collect(),
            };
            let name = format!("shelf-mirror-{}-{valid}", std::process::id());
            let next = std::env::temp_dir().join(name);
            let client = client().unwrap();
            let mirrored = mirror(&client, &published, &next.join("old"), &next).await;
            assert_eq!(mirrored.is_ok(), valid, "{mirrored:?}");
            let joined = std::fs::read(next.join(WEB)).ok();
            assert_eq!(joined, valid.then(|| whole.to_vec()));
            std::fs::remove_dir_all(next).unwrap();
        }
    }

    #[test]
    fn releases_are_validated_and_ordered() {
        assert!(is_release("2026-10-31") && is_release("2026-10-31-1"));
        assert!(!is_release("") && !is_release("latest") && !is_release("2026--1"));
        assert_eq!(release_order("2026-10-31", "2026-10-31-1"), Ordering::Less);
        assert_eq!(release_order("2026-11-05", "2026-10-31-2"), Ordering::Greater);
    }
}

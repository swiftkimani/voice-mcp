//! Fetching whisper models quickly and reliably on slow or flaky links:
//! several HTTP range requests in parallel, resume of partial chunks, and a
//! SHA-256 check against the hash Hugging Face publishes for the file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::config;

const HF_REPO: &str = "ggerganov/whisper.cpp";
const CHUNKS: u64 = 8;
const MIN_CHUNK: u64 = 4 * 1024 * 1024;

/// Known models, smallest first. RAM is the rough peak while transcribing.
pub const MODELS: &[(&str, &str, u64)] = &[
    (
        "tiny.en",
        "75 MB on disk, ~250 MB RAM, fastest, weakest in noise",
        1,
    ),
    (
        "base.en",
        "142 MB on disk, ~300 MB RAM, good for 8 GB machines",
        2,
    ),
    (
        "small.en",
        "466 MB on disk, ~850 MB RAM, best accuracy/speed balance",
        4,
    ),
    ("medium.en", "1.5 GB on disk, ~2.5 GB RAM, slow on CPU", 8),
];

/// Pick a model for this machine: the largest whose RAM need fits comfortably.
pub fn recommend_for_this_machine() -> &'static str {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let total_gb = sys.total_memory() / (1024 * 1024 * 1024);
    let mut choice = "tiny.en";
    for (name, _, min_gb) in MODELS {
        if total_gb >= *min_gb * 2 {
            choice = name;
        }
    }
    choice
}

pub fn model_url(name: &str) -> String {
    format!("https://huggingface.co/{HF_REPO}/resolve/main/ggml-{name}.bin")
}

/// Download `name` into the models directory. Idempotent: a complete,
/// verified file is left alone; partial chunks are resumed.
pub async fn download(name: &str, url_override: Option<&str>, connections: u64) -> Result<PathBuf> {
    let dest = config::model_path(name);
    std::fs::create_dir_all(config::models_dir())?;
    let client = reqwest::Client::builder().user_agent("voice-mcp").build()?;
    let url = url_override
        .map(str::to_string)
        .unwrap_or_else(|| model_url(name));
    let expected_sha = if url_override.is_none() {
        fetch_expected_sha(&client, name).await.ok()
    } else {
        None
    };

    if dest.exists() {
        match &expected_sha {
            Some(sha) if sha256_of(&dest)? == *sha => {
                println!("✓ {} already downloaded and verified", dest.display());
                return Ok(dest);
            }
            Some(_) => println!(
                "! {} is incomplete or corrupt, re-downloading",
                dest.display()
            ),
            None => {
                println!(
                    "✓ {} already present (checksum unavailable)",
                    dest.display()
                );
                return Ok(dest);
            }
        }
    }

    let total = content_length(&client, &url).await?;
    let part_dir = dest.with_extension("parts");
    std::fs::create_dir_all(&part_dir)?;
    let connections = connections
        .clamp(1, 16)
        .min((total / MIN_CHUNK).max(1))
        .min(CHUNKS * 2);
    let chunk = total.div_ceil(connections);

    let bar = ProgressBar::new(total);
    bar.set_style(
        ProgressStyle::with_template(
            "{msg} [{bar:30}] {bytes}/{total_bytes} {bytes_per_sec} eta {eta}",
        )?
        .progress_chars("=> "),
    );
    bar.set_message(format!("ggml-{name}.bin"));
    for i in 0..connections {
        let start = i * chunk;
        let end = ((i + 1) * chunk).min(total) - 1;
        let have = std::fs::metadata(part_path(&part_dir, i))
            .map(|m| m.len())
            .unwrap_or(0);
        bar.inc(have.min(end - start + 1));
    }

    let mut tasks = Vec::new();
    for i in 0..connections {
        let start = i * chunk;
        let end = ((i + 1) * chunk).min(total) - 1;
        if start > end {
            continue;
        }
        let (client, url, bar, part) = (
            client.clone(),
            url.clone(),
            bar.clone(),
            part_path(&part_dir, i),
        );
        tasks.push(tokio::spawn(async move {
            fetch_range_with_retry(&client, &url, &part, start, end, &bar).await
        }));
    }
    for t in tasks {
        t.await.context("download task panicked")??;
    }
    bar.finish_with_message(format!("ggml-{name}.bin downloaded"));

    assemble(&part_dir, connections, &dest).await?;
    if let Some(sha) = expected_sha {
        let got = sha256_of(&dest)?;
        if got != sha {
            std::fs::remove_file(&dest).ok();
            bail!(
                "checksum mismatch for {}: expected {sha}, got {got}. Run setup again.",
                dest.display()
            );
        }
        println!("✓ checksum verified");
    }
    std::fs::remove_dir_all(&part_dir).ok();
    Ok(dest)
}

fn part_path(dir: &Path, i: u64) -> PathBuf {
    dir.join(format!("{i:02}.part"))
}

/// Ask for the first byte only: the `Content-Range` reply carries the total
/// size and proves the server honours range requests. Hugging Face's CDN
/// redirect does not answer HEAD requests with a size, so HEAD is not used.
async fn content_length(client: &reqwest::Client, url: &str) -> Result<u64> {
    let resp = client
        .get(url)
        .header(reqwest::header::RANGE, "bytes=0-0")
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await?
        .error_for_status()?;
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        bail!("server does not support range requests; use --connections 1 or a different --url");
    }
    let range = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| anyhow!("server did not report a file size for {url}"))?;
    range
        .rsplit('/')
        .next()
        .and_then(|n| n.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| anyhow!("could not parse Content-Range {range:?}"))
}

async fn fetch_range_with_retry(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    start: u64,
    end: u64,
    bar: &ProgressBar,
) -> Result<()> {
    let mut attempt = 0;
    loop {
        match fetch_range(client, url, part, start, end, bar).await {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 20 => {
                attempt += 1;
                tracing::warn!(attempt, error = %e, "chunk failed, retrying");
                tokio::time::sleep(std::time::Duration::from_secs(2u64.pow(attempt.min(4)))).await;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn fetch_range(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    start: u64,
    end: u64,
    bar: &ProgressBar,
) -> Result<()> {
    let want = end - start + 1;
    let have = tokio::fs::metadata(part)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if have >= want {
        return Ok(());
    }
    let resp = client
        .get(url)
        .header(
            reqwest::header::RANGE,
            format!("bytes={}-{end}", start + have),
        )
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await?
        .error_for_status()?;
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        bail!("server ignored the range request");
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .await?;
    file.seek(std::io::SeekFrom::End(0)).await?;
    let mut stream = resp.bytes_stream();
    let mut written = have;
    while let Some(bytes) = stream.next().await {
        let bytes = bytes?;
        let room = (want - written) as usize;
        let slice = &bytes[..bytes.len().min(room)];
        file.write_all(slice).await?;
        written += slice.len() as u64;
        bar.inc(slice.len() as u64);
        if written >= want {
            break;
        }
    }
    file.flush().await?;
    if written < want {
        bail!("connection closed early at byte {}", start + written);
    }
    Ok(())
}

async fn assemble(part_dir: &Path, connections: u64, dest: &Path) -> Result<()> {
    let tmp = dest.with_extension("tmp");
    let mut out = tokio::fs::File::create(&tmp).await?;
    for i in 0..connections {
        let p = part_path(part_dir, i);
        if !p.exists() {
            continue;
        }
        let mut f = tokio::fs::File::open(&p).await?;
        tokio::io::copy(&mut f, &mut out).await?;
    }
    out.flush().await?;
    drop(out);
    tokio::fs::rename(&tmp, dest).await?;
    Ok(())
}

/// Hugging Face stores big files in LFS and exposes their sha256 in the tree API.
async fn fetch_expected_sha(client: &reqwest::Client, name: &str) -> Result<String> {
    let api = format!("https://huggingface.co/api/models/{HF_REPO}/tree/main");
    let entries: Vec<serde_json::Value> = client
        .get(&api)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let file = format!("ggml-{name}.bin");
    entries
        .iter()
        .find(|e| e.get("path").and_then(|p| p.as_str()) == Some(file.as_str()))
        .and_then(|e| e.pointer("/lfs/oid").and_then(|o| o.as_str()))
        .map(str::to_string)
        .ok_or_else(|| anyhow!("no checksum published for {file}"))
}

pub fn sha256_of(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_point_at_the_whisper_repo() {
        assert_eq!(
            model_url("base.en"),
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin"
        );
    }

    #[test]
    fn recommendation_is_a_known_model() {
        let rec = recommend_for_this_machine();
        assert!(MODELS.iter().any(|(n, _, _)| *n == rec));
    }
}

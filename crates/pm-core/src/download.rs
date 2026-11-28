//! Resumable downloads. Sample libraries are several GB, so an interrupted
//! download continues from where it stopped (HTTP Range) instead of restarting.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::error::IoContext;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Size from the Content-Length header. (reqwest's `content_length()` reports
/// the body it received, which is 0 for a HEAD request, not the file size.)
fn header_len(resp: &reqwest::Response) -> Option<u64> {
    resp.headers()
        .get(reqwest::header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
        .filter(|n| *n > 0)
}

/// Size of a remote file without downloading it.
pub async fn remote_size(client: &reqwest::Client, url: &str) -> Option<u64> {
    let resp = client.head(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    header_len(&resp)
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("PluginManager/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .build()
        .expect("static client config")
}

fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Download `url` to `dest`. Returns early if `dest` already exists with the
/// server's size. `on_progress` is called at most ~4 times a second.
pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(Progress) + Send,
) -> Result<PathBuf> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.at(parent)?;
    }

    let remote_len = remote_size(client, url).await;

    if let (Ok(meta), Some(len)) = (tokio::fs::metadata(dest).await, remote_len) {
        if meta.len() == len {
            on_progress(Progress { downloaded: len, total: Some(len) });
            return Ok(dest.to_path_buf());
        }
    }

    let part = part_path(dest);
    let have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);

    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req.send().await?;
    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && remote_len == Some(have) {
        tokio::fs::rename(&part, dest).await.at(dest)?;
        return Ok(dest.to_path_buf());
    }
    let resp = resp.error_for_status()?;
    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT;

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(&part)
        .await
        .at(&part)?;

    let mut downloaded = if resumed { have } else { 0 };
    let total = remote_len.or_else(|| header_len(&resp).map(|l| if resumed { l + have } else { l }));
    let mut stream = resp.bytes_stream();
    let mut last = Instant::now() - Duration::from_secs(1);

    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            file.flush().await.at(&part)?;
            return Err(Error::Invalid("download cancelled".into()));
        }
        let chunk = chunk?;
        file.write_all(&chunk).await.at(&part)?;
        downloaded += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(250) {
            last = Instant::now();
            on_progress(Progress { downloaded, total });
        }
    }
    file.flush().await.at(&part)?;
    drop(file);

    if let Some(t) = total.filter(|t| *t > 0) {
        if downloaded != t {
            return Err(Error::Invalid(format!(
                "download of {url} stopped at {downloaded} of {t} bytes; it will resume next time"
            )));
        }
    }
    tokio::fs::rename(&part, dest).await.at(dest)?;
    on_progress(Progress { downloaded, total });
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A tiny HTTP server for one file: answers HEAD with the real size, and
    /// GET with or without a Range header.
    fn serve(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let start = req
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(|r| r.trim_end_matches('-').parse::<usize>().unwrap_or(0)));
                let head = req.starts_with("HEAD");
                let (status, slice) = match start {
                    Some(st) if st >= body.len() => ("416 Range Not Satisfiable", &body[0..0]),
                    Some(st) => ("206 Partial Content", &body[st..]),
                    None => ("200 OK", &body[..]),
                };
                let hdr = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if head { body.len() } else { slice.len() });
                let _ = s.write_all(hdr.as_bytes());
                if !head {
                    let _ = s.write_all(slice);
                }
            }
        });
        format!("http://{addr}/file.bin")
    }

    #[test]
    fn downloads_resumes_and_finishes_complete_parts() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let url = serve(body.clone());
        let c = client();
        let t = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));

        // Size comes from the header, not from the empty HEAD body.
        assert_eq!(rt.block_on(remote_size(&c, &url)), Some(body.len() as u64));

        // Fresh download.
        let a = t.path().join("a.bin");
        rt.block_on(download(&c, &url, &a, cancel.clone(), |_| {})).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), body);

        // Resume from a partial file.
        let b = t.path().join("b.bin");
        std::fs::write(part_path(&b), &body[..40_000]).unwrap();
        rt.block_on(download(&c, &url, &b, cancel.clone(), |_| {})).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), body);

        // A .part that is already complete (what the old bug left behind).
        let d = t.path().join("d.bin");
        std::fs::write(part_path(&d), &body).unwrap();
        rt.block_on(download(&c, &url, &d, cancel, |_| {})).unwrap();
        assert_eq!(std::fs::read(&d).unwrap(), body);
    }
}

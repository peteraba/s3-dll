use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http::{HeaderMap, HeaderValue};
use s3::bucket::CHUNK_SIZE;
use s3::error::S3Error;
use s3::{Bucket, Region, creds::Credentials};

use crate::rules::{self, Creds, DESC_SUFFIX};

const QUICK_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PUT_ATTEMPTS: usize = 10;
const DESC_READERS: usize = 8;

type Res<T> = Result<T, String>;

fn bucket(creds: &str, timeout: Option<Duration>) -> Res<Box<Bucket>> {
    let Creds {
        endpoint,
        bucket,
        key,
        secret,
        region,
    } = rules::parse_creds(creds)?;
    let c =
        Credentials::new(Some(&key), Some(&secret), None, None, None).map_err(|e| e.to_string())?;
    s3::set_retries(0);
    let mut b = Bucket::new(&bucket, Region::Custom { region, endpoint }, c)
        .map_err(err)?
        .with_path_style();
    // Replaces rust-s3's 60 s default; None = no total limit (the 30 s read timeout still applies).
    b.set_request_timeout(timeout);
    Ok(b)
}

fn status(e: &S3Error) -> Option<u16> {
    match e {
        S3Error::HttpFailWithBody(code, _) => Some(*code),
        _ => None,
    }
}

fn err(e: S3Error) -> String {
    match &e {
        S3Error::HttpFailWithBody(code, body) => {
            let tag = |t: &str| {
                let (open, close) = (format!("<{t}>"), format!("</{t}>"));
                body.split_once(&open)?
                    .1
                    .split_once(&close)
                    .map(|(v, _)| v.to_string())
            };
            match tag("Message").or_else(|| tag("Code")) {
                Some(m) => format!("HTTP {code}: {m}"),
                None => format!("HTTP {code}"),
            }
        }
        _ => e.to_string(),
    }
}

/// Lowercase stored names of all documents in the bucket.
fn taken_names(b: &Bucket) -> Res<HashSet<String>> {
    let pages = b.list(String::new(), None).map_err(err)?;
    Ok(pages
        .iter()
        .flat_map(|p| &p.contents)
        .filter(|o| !o.key.ends_with('/') && !rules::is_description(&o.key))
        .map(|o| o.key.rsplit('/').next().unwrap_or(&o.key).to_lowercase())
        .collect())
}

fn if_none_match() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert("If-None-Match", HeaderValue::from_static("*"));
    h
}

/// Uploads a file to `key` only if `key` does not exist. Returns false if it exists (HTTP 412).
/// Files above one part go up as multipart, so memory use stays at one part.
#[doc(hidden)]
pub fn put_new(b: &Bucket, key: &str, local_path: &str) -> Res<bool> {
    const CT: &str = "application/octet-stream";
    let read_err = |e: std::io::Error| format!("cannot read '{local_path}': {e}");
    let mut f = fs::File::open(local_path).map_err(read_err)?;
    let mut buf = Vec::with_capacity(CHUNK_SIZE);
    let taken = |e: S3Error| match status(&e) {
        // 412: the key exists; 409: another upload to the key is in progress (AWS).
        Some(412 | 409) => Ok(false),
        _ => Err(err(e)),
    };

    f.by_ref()
        .take(CHUNK_SIZE as u64)
        .read_to_end(&mut buf)
        .map_err(read_err)?;
    if buf.len() < CHUNK_SIZE {
        return b
            .put_object_with_content_type_and_headers(key, &buf, CT, Some(if_none_match()))
            .map_or_else(taken, |_| Ok(true));
    }

    let id = b.initiate_multipart_upload(key, CT).map_err(err)?.upload_id;
    let result = (|| {
        let mut parts = Vec::new();
        while !buf.is_empty() {
            let n = parts.len() as u32 + 1;
            parts.push(b.put_multipart_chunk(&buf, key, n, &id, CT).map_err(err)?);
            buf.clear();
            f.by_ref()
                .take(CHUNK_SIZE as u64)
                .read_to_end(&mut buf)
                .map_err(read_err)?;
        }
        let guarded = b.with_extra_headers(if_none_match()).map_err(err)?;
        guarded
            .complete_multipart_upload(key, &id, parts)
            .map_or_else(taken, |_| Ok(true))
    })();
    if !matches!(result, Ok(true)) {
        let _ = b.abort_upload(key, &id);
    }
    result
}

pub fn upload(
    local_path: &str,
    description: &str,
    category: &str,
    subcategory: &str,
    creds: &str,
) -> Res<String> {
    let prefix = rules::prefixes(category, subcategory)?
        .pop()
        .expect("at least one prefix");
    let name = Path::new(local_path)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("not a file path: '{local_path}'"))?;
    rules::check_file_name(name)?;
    fs::File::open(local_path)
        .and_then(|f| f.metadata())
        .ok()
        .filter(|m| m.is_file())
        .ok_or_else(|| format!("cannot read file '{local_path}'"))?;
    let b = bucket(creds, None)?;

    let mut key = None;
    let mut refused = HashSet::new(); // in case the listing does not show them yet
    for _ in 0..MAX_PUT_ATTEMPTS {
        let mut taken = taken_names(&b)?;
        taken.extend(refused.iter().cloned());
        let stored = rules::unique_name(name, &taken);
        rules::check_file_name(&stored)?; // the added " (N)" can make it too long
        let candidate = format!("{prefix}{stored}");
        if put_new(&b, &candidate, local_path)? {
            key = Some(candidate);
            break;
        }
        refused.insert(stored.to_lowercase());
    }
    let key = key.ok_or("could not find a free file name, try again")?;

    let desc_key = format!("{key}{DESC_SUFFIX}");
    if let Err(e) = b.put_object_with_content_type(
        &desc_key,
        description.as_bytes(),
        "text/plain; charset=utf-8",
    ) {
        let rollback = match b.delete_object(&key) {
            Ok(_) => String::new(),
            Err(d) => format!("; also could not remove '{key}': {}", err(d)),
        };
        return Err(format!("description upload failed: {}{rollback}", err(e)));
    }
    Ok(key)
}

pub fn list(category: &str, subcategory: &str, creds: &str) -> Res<String> {
    let b = bucket(creds, Some(QUICK_TIMEOUT))?;
    let mut docs = Vec::new();
    let mut descs = HashMap::new();
    let mut total = 0;
    for prefix in rules::prefixes(category, subcategory)? {
        for page in b.list(prefix, Some("/".into())).map_err(err)? {
            for o in page.contents {
                if o.key.ends_with('/') {
                    continue;
                } else if rules::is_description(&o.key) {
                    total += o.size as usize;
                    descs.insert(o.key, o.size);
                } else {
                    total += o.key.len() + 40; // row without its description
                    docs.push(o);
                }
            }
        }
    }
    // Stop before reading descriptions into memory if the result cannot fit in a VFP string.
    if total > crate::VFP_MAX_STRING {
        return Err("result too large".into());
    }
    docs.sort_by(|a, b| a.key.cmp(&b.key));

    let failed = AtomicBool::new(false); // after one error, skip the remaining reads
    let read = |key: &str| -> Res<String> {
        let d = format!("{key}{DESC_SUFFIX}");
        let size = descs.get(&d).copied().unwrap_or(0);
        if size == 0 || failed.load(Ordering::Relaxed) {
            return Ok(String::new());
        }
        let r = match b.get_object(&d) {
            // The HTTP client treats a cut connection as the end of the body.
            Ok(r) if r.as_slice().len() as u64 != size => Err(format!("incomplete read of {d}")),
            Ok(r) => Ok(String::from_utf8_lossy(r.as_slice()).into_owned()),
            Err(e) if status(&e) == Some(404) => Ok(String::new()), // deleted meanwhile
            Err(e) => Err(err(e)),
        };
        if r.is_err() {
            failed.store(true, Ordering::Relaxed);
        }
        r
    };
    let chunk = docs.len().div_ceil(DESC_READERS).max(1);
    let texts: Vec<Res<String>> = std::thread::scope(|s| {
        let handles: Vec<_> = docs
            .chunks(chunk)
            .map(|c| s.spawn(|| c.iter().map(|o| read(&o.key)).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("reader thread panicked"))
            .collect()
    });

    let mut out = String::new();
    for (o, text) in docs.iter().zip(texts) {
        let text = text?;
        out += &format!(
            "{}\t{}\t{}\t{}\r\n",
            o.key,
            rules::format_time(&o.last_modified),
            o.size,
            rules::escape(&text)
        );
    }
    Ok(out)
}

pub fn download(document_path: &str, target_dir: &str, creds: &str) -> Res<String> {
    let name = rules::check_document_path(document_path)?;
    let dir = Path::new(target_dir);
    if !dir.is_dir() {
        return Err(format!("directory does not exist: '{target_dir}'"));
    }
    // No total timeout: a large download may take long. The client's 30 s read timeout stops a stalled one.
    let b = bucket(creds, None)?;
    let not_found = |e: S3Error| match status(&e) {
        Some(404) => format!("not found: {document_path}"),
        _ => err(e),
    };
    // object_exists, unlike head_object, does not try to read the body of a 404 (AWS sends a chunked empty one).
    if !b.object_exists(document_path).map_err(err)? {
        return Err(format!("not found: {document_path}"));
    }
    let (head, _) = b.head_object(document_path).map_err(not_found)?;
    let tmp = dir.join(format!("~s3dll-{}.tmp", std::process::id()));
    let result = (|| {
        let mut f =
            fs::File::create(&tmp).map_err(|e| format!("cannot write '{}': {e}", tmp.display()))?;
        b.get_object_to_writer(document_path, &mut f)
            .map_err(not_found)?;
        f.sync_all().map_err(|e| e.to_string())?;
        // The HTTP client treats a cut connection as the end of the body.
        let got = f.metadata().map_err(|e| e.to_string())?.len();
        if head.content_length.is_some_and(|want| want as u64 != got) {
            return Err(format!("download incomplete ({got} bytes), try again"));
        }
        drop(f);
        let target = dir.join(name);
        fs::rename(&tmp, &target).map_err(|e| format!("cannot write '{}': {e}", target.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map(|_| "OK".into())
}

pub fn delete(document_path: &str, creds: &str) -> Res<String> {
    rules::check_document_path(document_path)?;
    let b = bucket(creds, Some(QUICK_TIMEOUT))?;
    if !b.object_exists(document_path).map_err(err)? {
        return Err(format!("not found: {document_path}"));
    }
    b.delete_object(document_path).map_err(err)?;
    b.delete_object(format!("{document_path}{DESC_SUFFIX}"))
        .map_err(|e| format!("document deleted, but not its description: {}", err(e)))?;
    Ok("OK".into())
}

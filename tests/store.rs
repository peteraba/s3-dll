//! Integration tests. `make test` runs them against a local S3 fake, `make r2` against R2.
//! Env: S3DLL_TEST_ENDPOINT, S3DLL_TEST_KEY, S3DLL_TEST_SECRET, optional S3DLL_TEST_REGION.
//! With S3DLL_TEST_BUCKET each test empties and reuses that bucket (run with --test-threads=1),
//! else each test creates its own bucket.

use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use s3::{Bucket, BucketConfiguration, Region, creds::Credentials};
use s3dll::store;

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set; run `make test`"))
}

/// Creates a fresh bucket and returns its credentials string.
fn fresh_bucket() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "t{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let (endpoint, key, secret) = (
        env("S3DLL_TEST_ENDPOINT"),
        env("S3DLL_TEST_KEY"),
        env("S3DLL_TEST_SECRET"),
    );
    let region = Region::Custom {
        region: test_region(),
        endpoint: endpoint.clone(),
    };
    let c = Credentials::new(Some(&key), Some(&secret), None, None, None).unwrap();
    let name = match std::env::var("S3DLL_TEST_BUCKET") {
        Ok(shared) => {
            let b = Bucket::new(&shared, region, c).unwrap().with_path_style();
            for o in b
                .list(String::new(), None)
                .unwrap()
                .into_iter()
                .flat_map(|p| p.contents)
            {
                b.delete_object(&o.key).unwrap();
            }
            shared
        }
        Err(_) => {
            Bucket::create_with_path_style(&name, region, c, BucketConfiguration::default())
                .unwrap();
            name
        }
    };
    let r = test_region();
    format!("endpoint={endpoint};bucket={name};key={key};secret={secret};region={r}")
}

fn test_region() -> String {
    std::env::var("S3DLL_TEST_REGION").unwrap_or_else(|_| "us-east-1".into())
}

fn tmpdir() -> std::path::PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "s3dll-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    fs::create_dir_all(&d).unwrap();
    d
}

fn file(dir: &std::path::Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    fs::write(&p, body).unwrap();
    p.to_str().unwrap().to_string()
}

fn paths(tsv: &str) -> Vec<&str> {
    tsv.split("\r\n")
        .filter(|l| !l.is_empty())
        .map(|l| l.split('\t').next().unwrap())
        .collect()
}

#[test]
fn upload_renames_across_whole_bucket() {
    let c = fresh_bucket();
    let d = tmpdir();
    let f = file(&d, "report.pdf", "one");
    assert_eq!(
        store::upload(&f, "d1", "A", "", &c).unwrap(),
        "A/report.pdf"
    );
    assert_eq!(
        store::upload(&f, "d2", "B", "3", &c).unwrap(),
        "B/3/report (2).pdf"
    );
    let upper = file(&d, "REPORT.pdf", "x");
    assert_eq!(
        store::upload(&upper, "", "A", "", &c).unwrap(),
        "A/REPORT (3).pdf"
    );
    let bad = file(&d, "x.description", "x");
    assert!(
        store::upload(&bad, "", "A", "", &c)
            .unwrap_err()
            .contains(".description")
    );
    assert!(store::upload(&f, "", "A/B", "", &c).is_err());
    assert!(
        store::upload(&d.join("missing").to_string_lossy(), "", "A", "", &c)
            .unwrap_err()
            .contains("cannot read")
    );
}

#[test]
fn list_union_format_and_escaping() {
    let c = fresh_bucket();
    let d = tmpdir();
    store::upload(
        &file(&d, "a.txt", "aaa"),
        "line1\r\nline2\twith tab \\ end",
        "A",
        "",
        &c,
    )
    .unwrap();
    store::upload(&file(&d, "b.txt", "b"), "", "A", "3", &c).unwrap();
    store::upload(&file(&d, "c.txt", "c"), "other", "A", "4", &c).unwrap();
    store::upload(&file(&d, "e.txt", "e"), "other", "B", "", &c).unwrap();

    assert_eq!(paths(&store::list("A", "", &c).unwrap()), ["A/a.txt"]);
    let tsv = store::list("A", "3", &c).unwrap();
    assert_eq!(paths(&tsv), ["A/3/b.txt", "A/a.txt"]);
    assert!(tsv.ends_with("\r\n"));
    let row: Vec<&str> = tsv
        .split("\r\n")
        .find(|l| l.starts_with("A/a.txt"))
        .unwrap()
        .split('\t')
        .collect();
    assert_eq!(row.len(), 4);
    assert_eq!(row[1].len(), "2024-05-01 10:20:30".len(), "{}", row[1]);
    assert_eq!(row[2], "3");
    assert_eq!(row[3], "line1\\nline2\\twith tab \\\\ end");
    assert_eq!(store::list("Z", "9", &c).unwrap(), "");
}

#[test]
fn download_and_delete() {
    let c = fresh_bucket();
    let d = tmpdir();
    let key = store::upload(&file(&d, "doc.bin", "payload"), "desc", "A", "1", &c).unwrap();
    let out = tmpdir();
    fs::write(out.join("doc.bin"), "old").unwrap();
    assert_eq!(
        store::download(&key, out.to_str().unwrap(), &c).unwrap(),
        "OK"
    );
    assert_eq!(fs::read_to_string(out.join("doc.bin")).unwrap(), "payload");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1, "no temp file left");

    assert!(
        store::download("A/1/nope.bin", out.to_str().unwrap(), &c)
            .unwrap_err()
            .contains("not found")
    );
    assert_eq!(
        fs::read_dir(&out).unwrap().count(),
        1,
        "no temp file left after failure"
    );
    assert!(
        store::download(&key, out.join("missing").to_str().unwrap(), &c)
            .unwrap_err()
            .contains("does not exist")
    );

    assert_eq!(store::delete(&key, &c).unwrap(), "OK");
    assert_eq!(store::list("A", "1", &c).unwrap(), "");
    assert!(store::delete(&key, &c).unwrap_err().contains("not found"));
    // the stored name is free again
    assert_eq!(
        store::upload(&file(&d, "doc.bin", "p"), "", "B", "", &c).unwrap(),
        "B/doc.bin"
    );
}

#[test]
fn bad_credentials_give_errors() {
    assert!(
        store::list("A", "", "bucket=b")
            .unwrap_err()
            .contains("endpoint")
    );
    let c = fresh_bucket().replace("secret=", "secret=wrong");
    assert!(
        store::list("A", "", &c)
            .unwrap_err()
            .starts_with("HTTP 403")
    );
}

#[test]
fn server_honours_if_none_match() {
    let c = fresh_bucket();
    let name = c
        .split(';')
        .find_map(|p| p.strip_prefix("bucket="))
        .unwrap();
    let region = Region::Custom {
        region: test_region(),
        endpoint: env("S3DLL_TEST_ENDPOINT"),
    };
    let creds = Credentials::new(
        Some(&env("S3DLL_TEST_KEY")),
        Some(&env("S3DLL_TEST_SECRET")),
        None,
        None,
        None,
    )
    .unwrap();
    let b = Bucket::new(name, region, creds).unwrap().with_path_style();
    let mut h = http::HeaderMap::new();
    h.insert("If-None-Match", http::HeaderValue::from_static("*"));
    b.put_object_with_headers("A/x", b"1", Some(h.clone()))
        .unwrap();
    match b.put_object_with_headers("A/x", b"2", Some(h)) {
        Err(s3::error::S3Error::HttpFailWithBody(412, _)) => {}
        other => panic!("expected 412, got {:?}", other.map(|r| r.status_code())),
    }
}

fn bucket_of(c: &str) -> Box<Bucket> {
    let name = c
        .split(';')
        .find_map(|p| p.strip_prefix("bucket="))
        .unwrap();
    let region = Region::Custom {
        region: test_region(),
        endpoint: env("S3DLL_TEST_ENDPOINT"),
    };
    let creds = Credentials::new(
        Some(&env("S3DLL_TEST_KEY")),
        Some(&env("S3DLL_TEST_SECRET")),
        None,
        None,
        None,
    )
    .unwrap();
    Bucket::new(name, region, creds).unwrap().with_path_style()
}

#[test]
fn large_file_goes_multipart_and_round_trips() {
    let c = fresh_bucket();
    let d = tmpdir();
    let body: Vec<u8> = (0..s3::bucket::CHUNK_SIZE * 2 + 123)
        .map(|i| (i % 251) as u8)
        .collect();
    let p = d.join("big.bin");
    fs::write(&p, &body).unwrap();
    let p = p.to_str().unwrap();
    assert_eq!(store::upload(p, "big", "A", "", &c).unwrap(), "A/big.bin");
    // the multipart completion must also refuse an existing key
    assert!(!store::put_new(&bucket_of(&c), "A/big.bin", p).unwrap());
    assert!(store::put_new(&bucket_of(&c), "A/big2.bin", p).unwrap());
    let out = tmpdir();
    store::download("A/big.bin", out.to_str().unwrap(), &c).unwrap();
    assert!(fs::read(out.join("big.bin")).unwrap() == body);
}

#[test]
fn unsafe_file_names_are_rejected() {
    let c = fresh_bucket();
    let d = tmpdir();
    let p = file(&d, "x.txt", "x");
    for bad in [format!("{p} "), format!("{p}.")] {
        // Linux keeps these names as given; Windows would strip them silently.
        fs::write(&bad, "x").unwrap();
        assert!(
            store::upload(&bad, "", "A", "", &c)
                .unwrap_err()
                .contains("file name is not valid"),
            "{bad:?}"
        );
    }
}

#[test]
fn list_ignores_markers_and_orphans_delete_removes_description() {
    let c = fresh_bucket();
    let b = bucket_of(&c);
    b.put_object("A/", b"").unwrap();
    b.put_object("A/orphan.txt.description", b"x").unwrap();
    let d = tmpdir();
    let key = store::upload(&file(&d, "k.txt", "k"), "kd", "A", "", &c).unwrap();
    assert_eq!(paths(&store::list("A", "", &c).unwrap()), ["A/k.txt"]);
    store::delete(&key, &c).unwrap();
    let left: Vec<String> = b
        .list("A/".into(), None)
        .unwrap()
        .into_iter()
        .flat_map(|p| p.contents)
        .map(|o| o.key)
        .collect();
    assert_eq!(left, ["A/", "A/orphan.txt.description"]);
}

#[test]
fn small_file_put_refuses_existing_key() {
    let c = fresh_bucket();
    let d = tmpdir();
    let p = file(&d, "s.txt", "s");
    assert!(store::put_new(&bucket_of(&c), "A/s.txt", &p).unwrap());
    assert!(!store::put_new(&bucket_of(&c), "A/s.txt", &p).unwrap());
}

#[test]
fn rename_that_makes_name_too_long_is_an_error() {
    let c = fresh_bucket();
    let d = tmpdir();
    let p = file(&d, &format!("{}.txt", "n".repeat(236)), "x");
    store::upload(&p, "", "A", "", &c).unwrap();
    assert!(
        store::upload(&p, "", "A", "", &c)
            .unwrap_err()
            .contains("file name is not valid")
    );
}

#[test]
fn read_only_key_can_read_but_not_write() {
    let (Ok(ro_key), Ok(ro_secret)) = (
        std::env::var("S3DLL_TEST_RO_KEY"),
        std::env::var("S3DLL_TEST_RO_SECRET"),
    ) else {
        eprintln!("skipped: S3DLL_TEST_RO_KEY is not set");
        return;
    };
    let c = fresh_bucket();
    let d = tmpdir();
    let p = file(&d, "r.txt", "r");
    let key = store::upload(&p, "rd", "A", "", &c).unwrap();
    let ro = c
        .replace(&env("S3DLL_TEST_KEY"), &ro_key)
        .replace(&env("S3DLL_TEST_SECRET"), &ro_secret);
    assert_eq!(paths(&store::list("A", "", &ro).unwrap()), ["A/r.txt"]);
    let out = tmpdir();
    assert_eq!(
        store::download(&key, out.to_str().unwrap(), &ro).unwrap(),
        "OK"
    );
    assert!(
        store::upload(&p, "", "A", "", &ro)
            .unwrap_err()
            .starts_with("HTTP 403")
    );
    assert!(
        store::delete(&key, &ro)
            .unwrap_err()
            .starts_with("HTTP 403")
    );
    assert_eq!(paths(&store::list("A", "", &c).unwrap()), ["A/r.txt"]);
}

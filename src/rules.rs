use std::collections::HashSet;

pub const DESC_SUFFIX: &str = ".description";

pub struct Creds {
    pub endpoint: String,
    pub bucket: String,
    pub key: String,
    pub secret: String,
    pub region: String,
}

/// Parses `endpoint=...;bucket=...;key=...;secret=...[;region=...]`.
pub fn parse_creds(s: &str) -> Result<Creds, String> {
    let (mut endpoint, mut bucket, mut key, mut secret) = (None, None, None, None);
    let mut region = "auto".to_string();
    for part in s.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (k, v) = part
            .split_once('=')
            .ok_or("credentials: a field has no '='")?;
        let v = v.trim().to_string();
        match k.trim() {
            "endpoint" => endpoint = Some(v),
            "bucket" => bucket = Some(v),
            "key" => key = Some(v),
            "secret" => secret = Some(v),
            "region" if !v.is_empty() => region = v,
            "region" => {}
            other => return Err(format!("credentials: unknown field '{other}'")),
        }
    }
    let need = |v: Option<String>, name: &str| {
        v.filter(|v| !v.is_empty())
            .ok_or_else(|| format!("credentials: missing '{name}'"))
    };
    let endpoint = need(endpoint, "endpoint")?;
    let host_part = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_, h)| h);
    if host_part.trim_end_matches('/').contains('/') {
        return Err(
            "credentials: 'endpoint' must not have a path; remove the bucket name from it".into(),
        );
    }
    Ok(Creds {
        endpoint,
        bucket: need(bucket, "bucket")?,
        key: need(key, "key")?,
        secret: need(secret, "secret")?,
        region,
    })
}

fn check_segment(what: &str, s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err(format!("{what} is empty"));
    }
    let stem = s.split('.').next().unwrap_or(s).trim_end().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
    // Must also be a safe Windows file name, as DOWNLOAD writes it to disk.
    if s.contains(['/', '\\', '<', '>', ':', '"', '|', '?', '*'])
        || s.chars().any(char::is_control)
        || s.trim() != s
        || s.ends_with('.')
        // 255 minus ".description"; bytes >= UTF-16 units, so this also fits Windows' 255.
        || s.len() > 255 - DESC_SUFFIX.len()
        || reserved
    {
        return Err(format!("{what} is not valid: '{s}'"));
    }
    Ok(())
}

/// Checks the base name of a file to upload.
pub fn check_file_name(name: &str) -> Result<(), String> {
    check_segment("file name", name)?;
    if is_description(name) {
        return Err(format!(
            "file names ending in '{DESC_SUFFIX}' are not allowed"
        ));
    }
    Ok(())
}

/// Returns the prefixes to read: `cat/`, and `cat/sub/` if `sub` is set.
pub fn prefixes(category: &str, subcategory: &str) -> Result<Vec<String>, String> {
    check_segment("category", category)?;
    let mut out = vec![format!("{category}/")];
    if !subcategory.is_empty() {
        check_segment("subcategory", subcategory)?;
        out.push(format!("{category}/{subcategory}/"));
    }
    Ok(out)
}

pub fn is_description(name: &str) -> bool {
    name.to_lowercase().ends_with(DESC_SUFFIX)
}

/// Checks a document path: `cat/name` or `cat/sub/name`. Returns the stored name.
pub fn check_document_path(path: &str) -> Result<&str, String> {
    let parts: Vec<&str> = path.split('/').collect();
    if !(2..=3).contains(&parts.len()) {
        return Err(format!("document path is not valid: '{path}'"));
    }
    for p in &parts {
        check_segment("document path part", p)?;
    }
    let name = parts[parts.len() - 1];
    if is_description(name) {
        return Err(format!("document path is not valid: '{path}'"));
    }
    Ok(name)
}

/// The smallest `stem (N).ext`, N >= 2, not in `taken` (lowercase names). Returns `name` if free.
pub fn unique_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(&name.to_lowercase()) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !taken.contains(&c.to_lowercase()))
        .expect("unbounded range")
}

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace("\r\n", "\\n")
        .replace(['\r', '\n'], "\\n")
}

/// `2024-05-01T10:20:30.000Z` -> `2024-05-01 10:20:30`.
pub fn format_time(iso: &str) -> String {
    match (iso.get(..10), iso.get(11..19)) {
        (Some(d), Some(t)) => format!("{d} {t}"),
        _ => iso.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_lowercase()).collect()
    }

    #[test]
    fn unique_names() {
        let cases: &[(&str, &[&str], &str)] = &[
            ("report.pdf", &[], "report.pdf"),
            ("report.pdf", &["report.pdf"], "report (2).pdf"),
            ("report.pdf", &["REPORT.PDF"], "report (2).pdf"),
            (
                "report.pdf",
                &["report.pdf", "report (2).pdf"],
                "report (3).pdf",
            ),
            (
                "report.pdf",
                &["report.pdf", "report (3).pdf"],
                "report (2).pdf",
            ),
            ("report (2).pdf", &["report (2).pdf"], "report (2) (2).pdf"),
            (
                "Invoice (2024).pdf",
                &["invoice (2024).pdf"],
                "Invoice (2024) (2).pdf",
            ),
            ("archive.tar.gz", &["archive.tar.gz"], "archive.tar (2).gz"),
            ("README", &["readme"], "README (2)"),
            (".env", &[".env"], ".env (2)"),
        ];
        for (name, t, want) in cases {
            assert_eq!(unique_name(name, &taken(t)), *want, "{name} {t:?}");
        }
    }

    #[test]
    fn creds() {
        let c = parse_creds("endpoint=http://h:9000; bucket=b;key=k;secret=a=b").unwrap();
        assert_eq!(
            (c.endpoint.as_str(), c.secret.as_str(), c.region.as_str()),
            ("http://h:9000", "a=b", "auto")
        );
        assert!(
            parse_creds("endpoint=e;bucket=b;key=k")
                .err()
                .unwrap()
                .contains("secret")
        );
        assert!(parse_creds("endpoint=e;bucket=b;key=k;secret=s;bogus=1").is_err());
        assert!(parse_creds("nonsense").is_err());
        assert!(
            parse_creds("endpoint=https://h.com/b;bucket=b;key=k;secret=s")
                .err()
                .unwrap()
                .contains("path")
        );
        assert!(parse_creds("endpoint=https://h.com/;bucket=b;key=k;secret=s").is_ok());
    }

    #[test]
    fn folders_and_paths() {
        assert_eq!(prefixes("A", "").unwrap(), ["A/"]);
        assert_eq!(prefixes("A", "3").unwrap(), ["A/", "A/3/"]);
        for (c, s) in [
            ("", ""),
            ("A/B", ""),
            ("..", ""),
            (" A", ""),
            ("A", "x\\y"),
            ("A", "."),
        ] {
            assert!(prefixes(c, s).is_err(), "{c:?} {s:?}");
        }
        assert_eq!(check_document_path("A/3/x.pdf").unwrap(), "x.pdf");
        assert_eq!(check_document_path("A/x.pdf").unwrap(), "x.pdf");
        assert_eq!(check_document_path("A/console.txt").unwrap(), "console.txt");
        assert_eq!(check_document_path("A/COM10.txt").unwrap(), "COM10.txt");
        assert!(check_file_name("x.Description").is_err());
        assert!(check_file_name(&"x".repeat(243)).is_ok());
        assert!(check_file_name(&"é".repeat(122)).is_err());
        for p in [
            "x.pdf",
            "A/1/2/x.pdf",
            "A/../x",
            "A/x.pdf.description",
            "A//x",
            "/A/x",
            "A/C:evil.txt",
            "A/a.pdf:ads",
            "A/CON",
            "A/nul.txt",
            "A/com1.log",
            "A/COM¹.txt",
            "A/lpt³",
            "A/x.",
            "A/x ",
            "A/a\tb",
            "ERROR: x/y",
        ] {
            assert!(check_document_path(p).is_err(), "{p}");
        }
    }

    #[test]
    fn escaping_and_time() {
        assert_eq!(escape("a\tb\r\nc\nd\re\\f"), "a\\tb\\nc\\nd\\ne\\\\f");
        assert_eq!(
            format_time("2024-05-01T10:20:30.000Z"),
            "2024-05-01 10:20:30"
        );
        assert!(is_description("x.PDF.Description"));
    }
}

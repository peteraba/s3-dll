//! End-to-end check of the real s3dll.dll through its exports, as VFP calls it. Run under Wine
//! with `make e2e`. Strings are passed as ANSI bytes; 0xE9 is 'é' in both CP1250 and CP1252.

#[cfg(windows)]
fn main() {
    use std::ffi::{CStr, CString, c_char};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    type F2 = unsafe extern "system" fn(*const c_char, *const c_char) -> *const c_char;
    type F3 =
        unsafe extern "system" fn(*const c_char, *const c_char, *const c_char) -> *const c_char;
    type F5 = unsafe extern "system" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
    ) -> *const c_char;

    let lib = unsafe { LoadLibraryA(c"s3dll.dll".as_ptr().cast()) };
    assert!(!lib.is_null(), "LoadLibrary failed");
    type Sym = unsafe extern "system" fn() -> isize;
    let sym = |n: &CStr| unsafe {
        GetProcAddress(lib, n.as_ptr().cast()).unwrap_or_else(|| panic!("missing export {n:?}"))
    };
    let (upload, list, download, delete): (F5, F3, F3, F2) = unsafe {
        (
            std::mem::transmute::<Sym, F5>(sym(c"S3Upload")),
            std::mem::transmute::<Sym, F3>(sym(c"S3List")),
            std::mem::transmute::<Sym, F3>(sym(c"S3Download")),
            std::mem::transmute::<Sym, F2>(sym(c"S3Delete")),
        )
    };
    let s = |b: &[u8]| CString::new(b).unwrap();
    let out = |p: *const c_char| unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
    let show = |b: &[u8]| String::from_utf8_lossy(b).into_owned();

    let env =
        |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set; run `make e2e`"));
    let (endpoint, key, secret) = (
        env("S3DLL_TEST_ENDPOINT"),
        env("S3DLL_TEST_KEY"),
        env("S3DLL_TEST_SECRET"),
    );
    let region_name = std::env::var("S3DLL_TEST_REGION").unwrap_or_else(|_| "us-east-1".into());
    let region = s3::Region::Custom {
        region: region_name.clone(),
        endpoint: endpoint.clone(),
    };
    let c = s3::creds::Credentials::new(Some(&key), Some(&secret), None, None, None).unwrap();
    // A shared bucket (S3DLL_TEST_BUCKET) is emptied first; otherwise a new one is created.
    let bucket = match std::env::var("S3DLL_TEST_BUCKET") {
        Ok(shared) => {
            let b = s3::Bucket::new(&shared, region, c)
                .unwrap()
                .with_path_style();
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
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap();
            let name = format!("e2e-{}", now.as_millis());
            s3::Bucket::create_with_path_style(
                &name,
                region,
                c,
                s3::BucketConfiguration::default(),
            )
            .unwrap();
            name
        }
    };
    let creds = s(format!(
        "endpoint={endpoint};bucket={bucket};key={key};secret={secret};region={region_name}"
    )
    .as_bytes());
    let tmp = std::env::temp_dir().join(format!("s3dll-e2e-{}", std::process::id()));
    let (up, down) = (tmp.join("up"), tmp.join("down"));
    std::fs::create_dir_all(&up).unwrap();
    std::fs::create_dir_all(&down).unwrap();
    std::fs::write(up.join("café.txt"), "payload").unwrap();
    let ascii = |p: &std::path::Path| {
        p.to_str()
            .filter(|s| s.is_ascii())
            .expect("temp path is ASCII")
            .as_bytes()
            .to_vec()
    };
    let src = [ascii(&up), b"\\caf\xe9.txt".to_vec()].concat();

    let r = out(unsafe {
        upload(
            s(&src).as_ptr(),
            s(b"Le\xe9r\xe1s\r\nline2").as_ptr(),
            s(b"A").as_ptr(),
            s(b"").as_ptr(),
            creds.as_ptr(),
        )
    });
    assert_eq!(r, b"A/caf\xe9.txt", "upload: {}", show(&r));

    let r = out(unsafe { list(s(b"A").as_ptr(), s(b"").as_ptr(), creds.as_ptr()) });
    assert!(
        r.starts_with(b"A/caf\xe9.txt\t") && r.ends_with(b"\t7\tLe\xe9r\xe1s\\nline2\r\n"),
        "list: {}",
        show(&r)
    );

    let r = out(unsafe {
        download(
            s(b"A/caf\xe9.txt").as_ptr(),
            s(&ascii(&down)).as_ptr(),
            creds.as_ptr(),
        )
    });
    assert_eq!(r, b"OK", "download: {}", show(&r));
    assert_eq!(
        std::fs::read_to_string(down.join("café.txt")).unwrap(),
        "payload"
    );

    let r = out(unsafe { delete(s(b"A/caf\xe9.txt").as_ptr(), creds.as_ptr()) });
    assert_eq!(r, b"OK", "delete: {}", show(&r));
    assert_eq!(
        out(unsafe { list(s(b"A").as_ptr(), s(b"").as_ptr(), creds.as_ptr()) }),
        b""
    );

    let r = out(unsafe { list(s(b"").as_ptr(), std::ptr::null(), creds.as_ptr()) });
    assert!(r.starts_with(b"ERROR: "), "error: {}", show(&r));

    std::fs::remove_dir_all(&tmp).unwrap();
    println!("e2e OK");
}

#[cfg(not(windows))]
fn main() {}

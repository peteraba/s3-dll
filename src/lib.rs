//! Win32 `__stdcall` exports for Visual FoxPro. Strings are ANSI (CP_ACP) in and out.

use std::cell::RefCell;
use std::ffi::{CStr, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub mod rules;
pub mod store;

/// The longest string VFP can hold.
pub(crate) const VFP_MAX_STRING: usize = 16_777_184;

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[cfg(windows)]
mod ansi {
    use windows_sys::Win32::Globalization::{
        CP_ACP, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
    };

    pub fn decode(bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return String::new();
        }
        unsafe {
            let n = MultiByteToWideChar(
                CP_ACP,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                std::ptr::null_mut(),
                0,
            );
            let mut wide = vec![0u16; n as usize];
            MultiByteToWideChar(
                CP_ACP,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                wide.as_mut_ptr(),
                n,
            );
            String::from_utf16_lossy(&wide)
        }
    }

    /// Characters missing from the code page become '?', never a look-alike that may name another document.
    /// None if Windows cannot convert the text.
    pub fn encode(s: &str) -> Option<Vec<u8>> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        if wide.is_empty() {
            return Some(Vec::new());
        }
        let len = i32::try_from(wide.len()).ok()?;
        // Some code pages (e.g. UTF-8) reject WC_NO_BEST_FIT_CHARS; they then get flags 0.
        [WC_NO_BEST_FIT_CHARS, 0]
            .into_iter()
            .find_map(|flags| unsafe {
                let w = wide.as_ptr();
                let (none, unused) = (std::ptr::null(), std::ptr::null_mut());
                let n = WideCharToMultiByte(
                    CP_ACP,
                    flags,
                    w,
                    len,
                    std::ptr::null_mut(),
                    0,
                    none,
                    unused,
                );
                if n <= 0 {
                    return None;
                }
                let mut out = vec![0u8; n as usize];
                let m =
                    WideCharToMultiByte(CP_ACP, flags, w, len, out.as_mut_ptr(), n, none, unused);
                (m == n).then_some(out)
            })
    }
}

#[cfg(not(windows))]
mod ansi {
    pub fn decode(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }
    pub fn encode(s: &str) -> Option<Vec<u8>> {
        Some(s.as_bytes().to_vec())
    }
}

/// # Safety
/// `p` is null or a NUL-terminated string.
unsafe fn arg(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    ansi::decode(unsafe { CStr::from_ptr(p) }.to_bytes())
}

/// Runs `f`, keeps its text in a per-thread buffer until the next call and returns a pointer to it.
fn respond(f: impl FnOnce() -> Result<String, String>) -> *const c_char {
    let mut bytes = catch_unwind(AssertUnwindSafe(|| {
        let text = f().unwrap_or_else(|e| format!("ERROR: {e}"));
        let mut bytes =
            ansi::encode(&text).unwrap_or_else(|| b"ERROR: text conversion failed".to_vec());
        bytes.retain(|&b| b != 0);
        if bytes.len() > VFP_MAX_STRING {
            bytes = b"ERROR: result too large".to_vec();
        }
        bytes
    }))
    .unwrap_or_else(|_| b"ERROR: internal error".to_vec());
    bytes.push(0);
    RESULT.with_borrow_mut(|r| {
        *r = bytes;
        r.as_ptr().cast()
    })
}

/// # Safety
/// All arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn S3Upload(
    local_path: *const c_char,
    description: *const c_char,
    category: *const c_char,
    subcategory: *const c_char,
    credentials: *const c_char,
) -> *const c_char {
    respond(|| unsafe {
        let (c, s) = (arg(category), arg(subcategory));
        store::upload(
            &arg(local_path),
            &arg(description),
            &c,
            &s,
            &arg(credentials),
        )
    })
}

/// # Safety
/// All arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn S3List(
    category: *const c_char,
    subcategory: *const c_char,
    credentials: *const c_char,
) -> *const c_char {
    respond(|| unsafe { store::list(&arg(category), &arg(subcategory), &arg(credentials)) })
}

/// # Safety
/// All arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn S3Download(
    document_path: *const c_char,
    target_dir: *const c_char,
    credentials: *const c_char,
) -> *const c_char {
    respond(|| unsafe { store::download(&arg(document_path), &arg(target_dir), &arg(credentials)) })
}

/// # Safety
/// All arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn S3Delete(
    document_path: *const c_char,
    credentials: *const c_char,
) -> *const c_char {
    respond(|| unsafe { store::delete(&arg(document_path), &arg(credentials)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respond_formats_and_keeps_buffer() {
        let read = |p: *const c_char| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
        assert_eq!(read(respond(|| Ok("OK".into()))), "OK");
        assert_eq!(read(respond(|| Err("boom".into()))), "ERROR: boom");
        assert_eq!(read(respond(|| panic!("x"))), "ERROR: internal error");
        let big = "x".repeat(VFP_MAX_STRING + 1);
        assert_eq!(read(respond(move || Ok(big))), "ERROR: result too large");
    }
}

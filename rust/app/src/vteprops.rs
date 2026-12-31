//! VTE termprops at run time (VTE >= 0.78), looked up with libloading.
//!
//! The crate feature stays v0_72, so the two C functions are taken from the
//! running program's symbol table. `install()` must run before the first
//! terminal exists.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::OnceLock;

use gtk4::glib;
use gtk4::prelude::*;

use crate::shellint;

type InstallFn = unsafe extern "C" fn(*const c_char, c_int, c_int) -> c_int;
type DupFn = unsafe extern "C" fn(*mut c_void, *const c_char, *mut usize) -> *mut c_char;

const PROP_TYPE_STRING: c_int = 7;

struct Fns {
    install: InstallFn,
    dup: DupFn,
}

unsafe impl Send for Fns {}
unsafe impl Sync for Fns {}

static FNS: OnceLock<Option<Fns>> = OnceLock::new();
static INSTALLED: OnceLock<bool> = OnceLock::new();

fn fns() -> Option<&'static Fns> {
    FNS.get_or_init(|| {
        // SAFETY: looking up symbols in the running program's own symbol table.
        let lib = libloading::os::unix::Library::this();
        // SAFETY: symbol lookup in the current process; the symbols are only
        // called with the documented VTE signatures.
        let install = unsafe { lib.get::<InstallFn>(b"vte_install_termprop\0") }.ok()?;
        // SAFETY: symbol lookup in the current process.
        let dup = unsafe { lib.get::<DupFn>(b"vte_terminal_dup_termprop_string\0") }.ok()?;
        Some(Fns {
            install: *install,
            dup: *dup,
        })
    })
    .as_ref()
}

/// Install the three shell-integration termprops. Runs once; false when a
/// symbol is missing or an install fails.
pub fn install() -> bool {
    *INSTALLED.get_or_init(|| {
        let f = match fns() {
            Some(f) => f,
            None => {
                eprintln!("vaanam-rs: shell events off: vte termprop symbols missing");
                return false;
            }
        };
        for name in [
            shellint::PROP_PRE,
            shellint::PROP_POST,
            shellint::PROP_PROMPT,
            shellint::PROP_WAIT,
            shellint::PROP_FED,
            crate::rowgate::PROP_ROW,
        ] {
            let c = match CString::new(name) {
                Ok(c) => c,
                Err(_) => {
                    eprintln!("vaanam-rs: shell events off: bad property name");
                    return false;
                }
            };
            // SAFETY: c is a valid null-terminated string; type and flags are
            // the documented VtePropertyType::STRING and 0.
            let r = unsafe { (f.install)(c.as_ptr(), PROP_TYPE_STRING, 0) };
            if r < 0 {
                eprintln!("vaanam-rs: shell events off: install {} failed", name);
                return false;
            }
        }
        true
    })
}

/// True when the termprops were installed.
pub fn available() -> bool {
    INSTALLED.get().copied().unwrap_or(false)
}

/// Prefix of the termprops this program installs.
const PROP_PREFIX: &str = "vte.ext.vaanam.";

/// Read a string termprop from a terminal. None when unset or unavailable.
/// Names outside our own prefix are refused before the C call: VTE's own
/// properties have other types and dup_termprop_string would warn.
pub fn string(term: &vte4::Terminal, name: &str) -> Option<String> {
    if !name.starts_with(PROP_PREFIX) {
        return None;
    }
    let f = fns()?;
    let c = CString::new(name).ok()?;
    let mut size: usize = 0;
    // SAFETY: term is a valid VteTerminal pointer; c is a valid C string; size
    // is a valid out pointer. The returned pointer is owned by us and freed
    // with g_free.
    let ptr = unsafe { (f.dup)(term.as_ptr() as *mut c_void, c.as_ptr(), &mut size) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is a null-terminated string returned by VTE.
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    // SAFETY: ptr came from vte_terminal_dup_termprop_string, freed with g_free.
    unsafe { glib::ffi::g_free(ptr as *mut c_void) };
    Some(s)
}

/// Connect the `termprop-changed` signal when it exists. The handler gets the
/// property name.
pub fn connect<F: Fn(&str) + 'static>(term: &vte4::Terminal, f: F) {
    let ty = term.type_();
    if glib::subclass::signal::SignalId::lookup("termprop-changed", ty).is_none() {
        return;
    }
    term.connect_local("termprop-changed", false, move |vals| {
        let name = vals
            .get(1)
            .and_then(|v| v.get::<glib::GString>().ok())
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !name.is_empty() {
            crate::crash::guard("termprop", || f(&name));
        }
        None
    });
}

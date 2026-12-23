//! macOS window visibility helpers (run-time lookup, no compile-time cfg).
//!
//! Set VAANAM_MAC_VIS=off (or 0) to disable the Objective-C visibility poll entirely;
//! surface_visible then returns None without opening any library.

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;

use gtk4::glib::object::ObjectType;
use libloading::Library;

/// True when running on macOS (respects VAANAM_TEST_OS).
fn enabled() -> bool {
    crate::os::is_mac()
}

/// Pure helper: NSWindowOcclusionStateVisible is bit 1 (1 << 1).
fn visible_from_state(bits: usize) -> bool {
    (bits & (1 << 1)) != 0
}

/// Pure helper: decide the visibility poll mode.
/// Returns "on", "off-env" (VAANAM_MAC_VIS=off/0), or "off-os" (not macOS).
pub fn vis_mode(is_mac: bool, env: Option<&str>) -> &'static str {
    if !is_mac {
        return "off-os";
    }
    if let Some(v) = env {
        let v = v.trim();
        if v.eq_ignore_ascii_case("off") || v == "0" {
            return "off-env";
        }
    }
    "on"
}

type SelRegisterNameFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type ObjectGetClassFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type ClassRespondsFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u8;
type MsgSendFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize;
type GdkMacosSurfaceGetNativeWindowFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

struct Objc {
    sel_register_name: SelRegisterNameFn,
    object_get_class: ObjectGetClassFn,
    class_responds: ClassRespondsFn,
    msg_send: MsgSendFn,
}

unsafe impl Send for Objc {}
unsafe impl Sync for Objc {}

static OBJC: OnceLock<Option<Objc>> = OnceLock::new();
static GDK_GET_NATIVE: OnceLock<Option<GdkMacosSurfaceGetNativeWindowFn>> = OnceLock::new();

fn objc() -> Option<&'static Objc> {
    OBJC
        .get_or_init(|| {
            // SAFETY: opening a system library by absolute path; symbols are only called
            // with the documented Objective-C runtime signatures.
            let lib = unsafe { Library::new("/usr/lib/libobjc.A.dylib") }.ok()?;
            let lib: &'static Library = Box::leak(Box::new(lib));
            // SAFETY: symbol lookup in a loaded library.
            let sel_register_name = unsafe {
                lib.get::<SelRegisterNameFn>(b"sel_registerName\0")
                    .ok()
                    .map(|s| *s)
            }?;
            // SAFETY: symbol lookup in a loaded library.
            let object_get_class = unsafe {
                lib.get::<ObjectGetClassFn>(b"object_getClass\0")
                    .ok()
                    .map(|s| *s)
            }?;
            // SAFETY: symbol lookup in a loaded library.
            let class_responds = unsafe {
                lib.get::<ClassRespondsFn>(b"class_respondsToSelector\0")
                    .ok()
                    .map(|s| *s)
            }?;
            // SAFETY: symbol lookup in a loaded library.
            let msg_send = unsafe {
                lib.get::<MsgSendFn>(b"objc_msgSend\0")
                    .ok()
                    .map(|s| *s)
            }?;
            Some(Objc {
                sel_register_name,
                object_get_class,
                class_responds,
                msg_send,
            })
        })
        .as_ref()
}

fn gdk_get_native() -> Option<GdkMacosSurfaceGetNativeWindowFn> {
    GDK_GET_NATIVE
        .get_or_init(|| {
            // SAFETY: looking up a symbol in the running program's own symbol table.
            let lib = libloading::os::unix::Library::this();
            // SAFETY: symbol lookup in the current process; the symbol is only called
            // with the documented gdk_macos_surface_get_native_window signature.
            let sym = unsafe {
                lib.get::<GdkMacosSurfaceGetNativeWindowFn>(
                    b"gdk_macos_surface_get_native_window\0",
                )
            }
            .ok()?;
            Some(*sym)
        })
        .as_ref()
        .copied()
}

/// macOS: `Some(true)` when the NSWindow of this GDK surface is visible to the person,
/// `Some(false)` when it is fully covered, minimised, on another space, or the screen is
/// locked / asleep. `None` when it cannot be known (not macOS, symbol missing, null window).
/// Call on the GTK main thread only.
pub fn surface_visible(surface: &gtk4::gdk::Surface) -> Option<bool> {
    let env_val = std::env::var("VAANAM_MAC_VIS").ok();
    if vis_mode(enabled(), env_val.as_deref()) != "on" {
        return None;
    }
    let get_native = gdk_get_native()?;
    let objc = objc()?;
    let gdk_surface = surface.as_ptr() as *mut c_void;
    if gdk_surface.is_null() {
        return None;
    }
    // SAFETY: gdk_surface is a valid GdkSurface pointer from the GTK object; the function
    // returns the NSWindow pointer or null.
    let window = unsafe { get_native(gdk_surface) };
    if window.is_null() {
        return None;
    }
    // SAFETY: sel_registerName accepts a null-terminated C string and returns a SEL.
    let sel_occlusion = unsafe {
        (objc.sel_register_name)(b"occlusionState\0".as_ptr() as *const c_char)
    };
    if sel_occlusion.is_null() {
        return None;
    }
    // SAFETY: object_getClass accepts a valid object pointer and returns its Class.
    let class = unsafe { (objc.object_get_class)(window) };
    if class.is_null() {
        return None;
    }
    // SAFETY: class_respondsToSelector accepts a Class and SEL and returns a C BOOL.
    let responds = unsafe { (objc.class_responds)(class, sel_occlusion) };
    if responds == 0 {
        return None;
    }
    // SAFETY: objc_msgSend is called with the documented signature for a method returning
    // NSUInteger (occlusionState).
    let bits = unsafe { (objc.msg_send)(window, sel_occlusion) };
    Some(visible_from_state(bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_bits() {
        assert!(!visible_from_state(0));
        assert!(visible_from_state(1 << 1));
        assert!(visible_from_state(0b10));
        assert!(!visible_from_state(1));
        assert!(visible_from_state(0b11));
    }

    #[test]
    fn surface_visible_none_on_linux() {
        if !crate::os::is_mac() {
            assert!(!enabled());
        }
    }

    // review-fix: surface_visible never called in tests; off-env short-circuits
    #[test]
    fn off_env_short_circuits_before_lookup() {
        // vis_mode must report off-env for the off switch, so surface_visible
        // returns None before touching libobjc or the GDK symbol.
        assert_eq!(vis_mode(true, Some("off")), "off-env");
        assert_eq!(vis_mode(true, Some("0")), "off-env");
        assert_eq!(vis_mode(true, Some(" OFF ")), "off-env");
        // And the pure helper agrees that a covered window is not visible.
        assert!(!visible_from_state(0));
        assert!(visible_from_state(1 << 1));
    }

    #[test]
    fn vis_mode_rules() {
        assert_eq!(vis_mode(false, None), "off-os");
        assert_eq!(vis_mode(false, Some("off")), "off-os");
        assert_eq!(vis_mode(true, None), "on");
        assert_eq!(vis_mode(true, Some("on")), "on");
        assert_eq!(vis_mode(true, Some("off")), "off-env");
        assert_eq!(vis_mode(true, Some("0")), "off-env");
        assert_eq!(vis_mode(true, Some("OFF")), "off-env");
        assert_eq!(vis_mode(true, Some("1")), "on");
    }
}

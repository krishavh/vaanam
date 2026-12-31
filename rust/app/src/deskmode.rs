use std::cell::RefCell;
use std::ffi::OsStr;
use std::rc::Rc;

use gtk4::gio;
use gtk4::glib;
use gtk4::glib::variant::ToVariant;

struct State {
    cb: Option<Rc<dyn Fn(bool)>>,
    started: bool,
    test_mode: bool,
    wants: bool,
    conn: Option<gio::DBusConnection>,
    sub: Option<gio::SignalSubscription>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        cb: None,
        started: false,
        test_mode: false,
        wants: false,
        conn: None,
        sub: None,
    });
}

/// True only when the desktop asks for light (portal value 2, a Mac that is not Dark,
/// or the test switch). A portal answer of 0 ("no preference") is not a request.
pub fn wants_light() -> bool {
    STATE.with(|s| s.borrow().wants)
}

fn set_wants(wants: bool) {
    STATE.with(|s| s.borrow_mut().wants = wants);
}

fn emit(light: bool) {
    let cb = STATE.with(|s| s.borrow().cb.clone());
    if let Some(cb) = cb {
        crate::crash::guard("desk", || cb(light));
    }
}

pub fn light_of_mac(out: &str) -> bool {
    !out.starts_with("Dark")
}

pub fn light_from(v: &glib::Variant) -> Option<bool> {
    let mut cur = v.clone();
    loop {
        if let Some(n) = cur.get::<u32>() {
            return Some(match n {
                1 => false,
                2 => true,
                0 => true,
                _ => true,
            });
        }
        if cur.type_().as_str() == "v" {
            if let Some(inner) = cur.as_variant() {
                cur = inner;
                continue;
            }
        }
        if cur.n_children() == 1 && cur.type_().as_str().starts_with('(') {
            cur = cur.child_value(0);
            continue;
        }
        return None;
    }
}

fn wants_from(v: &glib::Variant) -> Option<bool> {
    let mut cur = v.clone();
    loop {
        if let Some(n) = cur.get::<u32>() {
            return Some(n == 2);
        }
        if cur.type_().as_str() == "v" {
            if let Some(inner) = cur.as_variant() {
                cur = inner;
                continue;
            }
        }
        if cur.n_children() == 1 && cur.type_().as_str().starts_with('(') {
            cur = cur.child_value(0);
            continue;
        }
        return None;
    }
}

fn query_mac() {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let argv: [&OsStr; 4] = [
        OsStr::new("/usr/bin/defaults"),
        OsStr::new("read"),
        OsStr::new("-g"),
        OsStr::new("AppleInterfaceStyle"),
    ];
    let sub = match gio::Subprocess::newv(&argv, flags) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("desk: defaults spawn failed: {e}");
            set_wants(true);
            emit(true);
            return;
        }
    };
    sub.communicate_utf8_async(
        None,
        gio::Cancellable::NONE,
        move |res| {
            crate::crash::guard("desk", || {
                let light = match res {
                    Ok((stdout, _stderr)) => {
                        let out = stdout.map(|s| s.to_string()).unwrap_or_default();
                        light_of_mac(&out)
                    }
                    Err(_) => true,
                };
                set_wants(light);
                emit(light);
            });
        },
    );
}

fn query_portal(conn: &gio::DBusConnection) {
    let params = ("org.freedesktop.appearance", "color-scheme").to_variant();
    conn.call(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        "Read",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
        move |res| {
            crate::crash::guard("desk", || {
                let (light, wants) = match res {
                    Ok(v) => (
                        light_from(&v).unwrap_or(true),
                        wants_from(&v).unwrap_or(false),
                    ),
                    Err(_) => (false, false),
                };
                set_wants(wants);
                emit(light);
            });
        },
    );
}

fn connect_portal() {
    gio::bus_get(
        gio::BusType::Session,
        gio::Cancellable::NONE,
        move |res| {
            crate::crash::guard("desk", || {
                let conn = match res {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("desk: session bus failed: {e}");
                        set_wants(false);
                        emit(false);
                        return;
                    }
                };
                let sub = conn.subscribe_to_signal(
                    Some("org.freedesktop.portal.Desktop"),
                    Some("org.freedesktop.portal.Settings"),
                    Some("SettingChanged"),
                    Some("/org/freedesktop/portal/desktop"),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |sig| {
                        crate::crash::guard("desk", || {
                            if let Some((ns, key, val)) =
                                sig.parameters.get::<(String, String, glib::Variant)>()
                            {
                                if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                                    if let Some(light) = light_from(&val) {
                                        set_wants(wants_from(&val).unwrap_or(false));
                                        emit(light);
                                    }
                                }
                            }
                        });
                    },
                );
                STATE.with(|s| {
                    let mut st = s.borrow_mut();
                    st.conn = Some(conn.clone());
                    st.sub = Some(sub);
                });
                query_portal(&conn);
            });
        },
    );
}

pub fn start<F: Fn(bool) + 'static>(f: F) {
    let cb: Rc<dyn Fn(bool)> = Rc::new(f);
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.cb = Some(cb);
        st.started = true;
        st.test_mode = false;
    });

    if let Ok(v) = std::env::var("VAANAM_TEST_DESKTOP") {
        if v == "light" || v == "dark" {
            STATE.with(|s| s.borrow_mut().test_mode = true);
            set_wants(v == "light");
            emit(v == "light");
            return;
        }
    }

    if crate::os::is_mac() {
        query_mac();
    } else {
        connect_portal();
    }
}

/// The script step `desk:light` / `desk:dark` sets the raw answer too.
pub fn set_wants_for_test(light: bool) {
    set_wants(light);
}

pub fn check() {
    let (started, test_mode, mac) = STATE.with(|s| {
        let st = s.borrow();
        (st.started, st.test_mode, crate::os::is_mac())
    });
    if !started || test_mode {
        return;
    }
    if mac {
        query_mac();
    } else {
        let conn = STATE.with(|s| s.borrow().conn.clone());
        if let Some(conn) = conn {
            query_portal(&conn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_dark() {
        assert!(!light_of_mac("Dark\n"));
    }

    #[test]
    fn mac_light() {
        assert!(light_of_mac(""));
        assert!(light_of_mac("Light\n"));
    }

    #[test]
    fn variant_u32() {
        let v = 2u32.to_variant();
        assert_eq!(light_from(&v), Some(true));
        let v = 1u32.to_variant();
        assert_eq!(light_from(&v), Some(false));
        let v = 0u32.to_variant();
        assert_eq!(light_from(&v), Some(true));
    }

    #[test]
    fn variant_nested() {
        let inner = 1u32.to_variant();
        let outer = inner.to_variant();
        assert_eq!(light_from(&outer), Some(false));
    }

    #[test]
    fn variant_tuple() {
        let v1 = (1u32.to_variant().to_variant(),).to_variant();
        assert_eq!(light_from(&v1), Some(false));
        let v2 = (2u32.to_variant().to_variant(),).to_variant();
        assert_eq!(light_from(&v2), Some(true));
    }

    #[test]
    fn wants_only_for_value_two() {
        assert_eq!(wants_from(&2u32.to_variant()), Some(true));
        assert_eq!(wants_from(&1u32.to_variant()), Some(false));
        assert_eq!(wants_from(&0u32.to_variant()), Some(false));
        let nested = (2u32.to_variant().to_variant(),).to_variant();
        assert_eq!(wants_from(&nested), Some(true));
    }
}

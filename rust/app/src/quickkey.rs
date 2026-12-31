//! Global key through the desktop portal.
//!
//! The desktop asks the person and owns the key; only "pressed" comes in, no
//! text and no command. The connection is private because the portal takes the
//! name of the program only before the first other portal call on a connection,
//! and `deskmode.rs` uses the shared one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gio;
use gtk4::glib;
use gtk4::glib::variant::ToVariant;

use crate::crash::guard;
use crate::timers;

/// What the desktop said about the global key.
#[derive(Debug, Clone, PartialEq)]
pub enum Say {
    /// The key is bound; the text is the trigger description.
    On(String),
    /// The key is not bound; the text says why.
    No(String),
}

struct State {
    gen: u64,
    trigger: String,
    words: String,
    why: String,
    presses: u64,
    phase: Phase,
    conn: Option<gio::DBusConnection>,
    subs: Vec<gio::SignalSubscription>,
    session: Option<String>,
    on_press: Option<Rc<dyn Fn()>>,
    on_say: Option<Rc<dyn Fn(&Say)>>,
    said: bool,
    timer: Option<glib::SourceId>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Off,
    Starting,
    Asking,
    On,
    No,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::Starting => "starting",
            Phase::Asking => "asking",
            Phase::On => "on",
            Phase::No => "no",
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        gen: 0,
        trigger: String::new(),
        words: String::new(),
        why: String::new(),
        presses: 0,
        phase: Phase::Off,
        conn: None,
        subs: Vec::new(),
        session: None,
        on_press: None,
        on_say: None,
        said: false,
        timer: None,
    });
}

fn emit_say(say: &Say) {
    let cb = STATE.with(|s| s.borrow().on_say.clone());
    if let Some(cb) = cb {
        guard("quickkey", || cb(say));
    }
}

fn emit_press() {
    let cb = STATE.with(|s| s.borrow().on_press.clone());
    if let Some(cb) = cb {
        guard("quickkey", || cb());
    }
}

fn set_phase(phase: Phase) {
    STATE.with(|s| s.borrow_mut().phase = phase);
}

fn set_words(words: String) {
    STATE.with(|s| s.borrow_mut().words = words);
}

fn set_why(why: &str) {
    STATE.with(|s| s.borrow_mut().why = why.to_string());
}

fn set_session(session: Option<String>) {
    STATE.with(|s| s.borrow_mut().session = session);
}

fn set_conn(conn: Option<gio::DBusConnection>) {
    STATE.with(|s| s.borrow_mut().conn = conn);
}

fn set_subs(subs: Vec<gio::SignalSubscription>) {
    STATE.with(|s| s.borrow_mut().subs = subs);
}

fn clear_timer() {
    let id = STATE.with(|s| s.borrow_mut().timer.take());
    if let Some(id) = id {
        timers::Stop::stop(id);
    }
}

fn set_timer(id: glib::SourceId) {
    clear_timer();
    STATE.with(|s| s.borrow_mut().timer = Some(id));
}

fn is_current(gen: u64) -> bool {
    STATE.with(|s| s.borrow().gen == gen)
}

fn fail(gen: u64, why: &str) {
    if !is_current(gen) {
        return;
    }
    clear_timer();
    set_phase(Phase::No);
    set_why(why);
    let said = STATE.with(|s| s.borrow().said);
    if !said {
        STATE.with(|s| s.borrow_mut().said = true);
        emit_say(&Say::No(why.to_string()));
    }
}

fn succeed(gen: u64, words: String) {
    if !is_current(gen) {
        return;
    }
    clear_timer();
    set_phase(Phase::On);
    set_words(words.clone());
    set_why("");
    let said = STATE.with(|s| s.borrow().said);
    if !said {
        STATE.with(|s| s.borrow_mut().said = true);
        emit_say(&Say::On(words));
    }
}

/// The portal id of a trigger.
pub fn id_of(trigger: &str) -> String {
    format!("quick-{}", trigger.to_lowercase().replace('+', "-"))
}

/// A short reason for a portal error.
pub fn why_of(error_text: &str) -> &'static str {
    if error_text.contains("UnknownInterface")
        || error_text.contains("UnknownMethod")
        || error_text.contains("ServiceUnknown")
    {
        "this desktop has no global keys for programs"
    } else if error_text.contains("app id") {
        "the desktop does not know Vaanam (net.hd.Vaanam.desktop is not installed)"
    } else {
        "the desktop said no"
    }
}

fn request_path(sender: &str, token: &str) -> String {
    let s = sender.trim_start_matches(':').replace('.', "_");
    format!("/org/freedesktop/portal/desktop/request/{}/{}", s, token)
}

fn own_name() -> String {
    STATE.with(|s| {
        s.borrow()
            .conn
            .as_ref()
            .and_then(|c| c.unique_name())
            .map(|n| n.to_string())
            .unwrap_or_default()
    })
}

fn session_of(v: &glib::Variant) -> Option<String> {
    let (_, dict) = v.get::<(u32, HashMap<String, glib::Variant>)>()?;
    let handle = dict.get("session_handle")?;
    handle.get::<String>()
}

fn words_of(v: &glib::Variant, id: &str) -> Option<String> {
    let (_, dict) = v.get::<(u32, HashMap<String, glib::Variant>)>()?;
    let shortcuts = dict.get("shortcuts")?;
    let arr = shortcuts.get::<Vec<(String, HashMap<String, glib::Variant>)>>()?;
    for (sid, sdict) in arr {
        if sid == id {
            if let Some(desc) = sdict.get("trigger_description") {
                return desc.get::<String>();
            }
        }
    }
    None
}

fn bind_args(session: &str, id: &str, trigger: &str) -> glib::Variant {
    let dict = glib::VariantDict::new(None);
    dict.insert_value(
        "description",
        &"Show or hide the quick window of Vaanam".to_variant(),
    );
    dict.insert_value("preferred_trigger", &trigger.to_variant());
    let dict_variant = dict.end();
    let shortcut = glib::Variant::tuple_from_iter([id.to_variant(), dict_variant]);
    let shortcuts = match glib::VariantTy::new("(sa{sv})") {
        Ok(ty) => glib::Variant::array_from_iter_with_type(ty, [shortcut]),
        Err(_) => glib::Variant::array_from_iter::<(String, HashMap<String, glib::Variant>)>(
            [shortcut],
        ),
    };
    let opts = glib::VariantDict::new(None);
    opts.insert_value("handle_token", &"vaanam2".to_variant());
    let opts_variant = opts.end();
    let session_path = glib::variant::ObjectPath::try_from(session.to_string())
        .map(|p| p.to_variant())
        .unwrap_or_else(|_| session.to_variant());
    glib::Variant::tuple_from_iter([
        session_path,
        shortcuts,
        "".to_variant(),
        opts_variant,
    ])
}

fn create_session_args() -> glib::Variant {
    let d = glib::VariantDict::new(None);
    d.insert_value("handle_token", &"vaanam1".to_variant());
    d.insert_value("session_handle_token", &"vaanamquick".to_variant());
    glib::Variant::tuple_from_iter([d.end()])
}

fn register_args() -> glib::Variant {
    let d = glib::VariantDict::new(None);
    glib::Variant::tuple_from_iter(["net.hd.Vaanam".to_variant(), d.end()])
}

fn call_portal(
    conn: &gio::DBusConnection,
    interface: &str,
    method: &str,
    params: &glib::Variant,
    gen: u64,
    on_ok: impl FnOnce(glib::Variant) + 'static,
    on_err: impl FnOnce(String) + 'static,
) {
    let conn = conn.clone();
    conn.call(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        interface,
        method,
        Some(params),
        None,
        gio::DBusCallFlags::NONE,
        10000,
        gio::Cancellable::NONE,
        move |res| {
            guard("quickkey", || {
                if !is_current(gen) {
                    return;
                }
                match res {
                    Ok(v) => on_ok(v),
                    Err(e) => on_err(e.to_string()),
                }
            });
        },
    );
}

fn subscribe_all(conn: &gio::DBusConnection, gen: u64) -> Vec<gio::SignalSubscription> {
    let mut subs = Vec::new();

    let c = conn.clone();
    let sub = c.subscribe_to_signal(
        Some("org.freedesktop.portal.Desktop"),
        Some("org.freedesktop.portal.Request"),
        Some("Response"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            guard("quickkey", || {
                if !is_current(gen) {
                    return;
                }
                let path = sig.object_path;
                let params = &sig.parameters;
                let code = params.get::<(u32, HashMap<String, glib::Variant>)>()
                    .map(|(c, _)| c)
                    .unwrap_or(2);
                let expected_create = request_path(&own_name(), "vaanam1");
                let expected_bind = request_path(&own_name(), "vaanam2");
                if path == expected_create.as_str() {
                    if code != 0 {
                        let why = if code == 1 {
                            "you said no"
                        } else {
                            "the desktop said no"
                        };
                        fail(gen, why);
                        return;
                    }
                    let session = match session_of(params) {
                        Some(s) => s,
                        None => {
                            fail(gen, "the desktop said no");
                            return;
                        }
                    };
                    set_session(Some(session.clone()));
                    let trigger = STATE.with(|s| s.borrow().trigger.clone());
                    let id = id_of(&trigger);
                    let args = bind_args(&session, &id, &trigger);
                    set_phase(Phase::Asking);
                    let conn = STATE.with(|s| s.borrow().conn.clone());
                    if let Some(conn) = conn {
                        call_portal(
                            &conn,
                            "org.freedesktop.portal.GlobalShortcuts",
                            "BindShortcuts",
                            &args,
                            gen,
                            |_| {},
                            move |e| {
                                fail(gen, why_of(&e));
                            },
                        );
                    } else {
                        fail(gen, "no desktop bus");
                    }
                } else if path == expected_bind.as_str() {
                    if code != 0 {
                        let why = if code == 1 {
                            "you said no"
                        } else {
                            "the desktop said no"
                        };
                        fail(gen, why);
                        return;
                    }
                    let trigger = STATE.with(|s| s.borrow().trigger.clone());
                    let id = id_of(&trigger);
                    match words_of(params, &id) {
                        Some(words) => succeed(gen, words),
                        None => fail(gen, "the desktop gave no key"),
                    }
                }
            });
        },
    );
    subs.push(sub);

    let c = conn.clone();
    let sub = c.subscribe_to_signal(
        Some("org.freedesktop.portal.Desktop"),
        Some("org.freedesktop.portal.GlobalShortcuts"),
        Some("Activated"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            guard("quickkey", || {
                if !is_current(gen) {
                    return;
                }
                let (session, id) = match sig
                    .parameters
                    .get::<(glib::variant::ObjectPath, String, u64, HashMap<String, glib::Variant>)>()
                {
                    Some((s, i, _, _)) => (s.to_string(), i),
                    None => return,
                };
                let ours = STATE.with(|s| {
                    let st = s.borrow();
                    st.session.as_deref() == Some(session.as_str())
                        && st.trigger.as_str() != ""
                        && id == id_of(&st.trigger)
                });
                if ours {
                    STATE.with(|s| s.borrow_mut().presses += 1);
                    emit_press();
                }
            });
        },
    );
    subs.push(sub);

    let c = conn.clone();
    let sub = c.subscribe_to_signal(
        Some("org.freedesktop.portal.Desktop"),
        Some("org.freedesktop.portal.Session"),
        Some("Closed"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |_sig| {
            guard("quickkey", || {
                if !is_current(gen) {
                    return;
                }
                let phase = STATE.with(|s| s.borrow().phase);
                if phase == Phase::On {
                    set_phase(Phase::No);
                    set_why("the desktop closed it");
                    let said = STATE.with(|s| s.borrow().said);
                    if said {
                        emit_say(&Say::No("the desktop closed it".to_string()));
                    }
                }
            });
        },
    );
    subs.push(sub);

    subs
}

fn create_session(conn: &gio::DBusConnection, gen: u64) {
    let args = create_session_args();
    let conn2 = conn.clone();
    call_portal(
        &conn2,
        "org.freedesktop.portal.GlobalShortcuts",
        "CreateSession",
        &args,
        gen,
        |_| {},
        move |e| {
            fail(gen, why_of(&e));
        },
    );
}

fn start_portal(gen: u64) {
    let addr = match gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("quickkey: session bus address failed: {e}");
            fail(gen, "no desktop bus");
            return;
        }
    };
    let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
        | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
    gio::DBusConnection::for_address(
        &addr,
        flags,
        None,
        gio::Cancellable::NONE,
        move |res| {
            guard("quickkey", || {
                if !is_current(gen) {
                    return;
                }
                let conn = match res {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("quickkey: private bus failed: {e}");
                        fail(gen, "no desktop bus");
                        return;
                    }
                };
                conn.set_exit_on_close(false);
                set_conn(Some(conn.clone()));
                let subs = subscribe_all(&conn, gen);
                set_subs(subs);

                let timer_gen = gen;
                let id = timers::timeout_add_local_once(Duration::from_secs(10), move || {
                    guard("quickkey", || {
                        if !is_current(timer_gen) {
                            return;
                        }
                        let phase = STATE.with(|s| s.borrow().phase);
                        if phase == Phase::Starting {
                            fail(timer_gen, "the desktop does not answer");
                        }
                    });
                });
                set_timer(id);

                let reg = register_args();
                let conn_ok = conn.clone();
                let conn_err = conn.clone();
                call_portal(
                    &conn,
                    "org.freedesktop.host.portal.Registry",
                    "Register",
                    &reg,
                    gen,
                    move |_| {
                        create_session(&conn_ok, gen);
                    },
                    move |e| {
                        eprintln!("quickkey: registry: {e}");
                        create_session(&conn_err, gen);
                    },
                );
            });
        },
    );
}

/// Bind a global key for `trigger` and report presses and the answer.
pub fn set(trigger: &str, on_press: impl Fn() + 'static, on_say: impl Fn(&Say) + 'static) {
    let same = STATE.with(|s| {
        let st = s.borrow();
        st.phase != Phase::Off && st.trigger == trigger
    });
    if same {
        return;
    }
    off();
    let gen = STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.gen += 1;
        st.trigger = trigger.to_string();
        st.words.clear();
        st.why.clear();
        st.presses = 0;
        st.phase = Phase::Starting;
        st.said = false;
        st.on_press = Some(Rc::new(on_press));
        st.on_say = Some(Rc::new(on_say));
        st.gen
    });
    start_portal(gen);
}

/// Release the global key and close the private bus connection.
pub fn off() {
    let (conn, subs) = STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.gen += 1;
        let conn = st.conn.take();
        let subs = std::mem::take(&mut st.subs);
        st.phase = Phase::Off;
        st.trigger.clear();
        st.words.clear();
        st.why.clear();
        st.presses = 0;
        st.said = false;
        st.on_press = None;
        st.on_say = None;
        (conn, subs)
    });
    clear_timer();
    drop(subs);
    if let Some(conn) = conn {
        conn.close(gio::Cancellable::NONE, |_| {});
    }
}

/// True while the desktop is asking the person for the key.
pub fn asking() -> bool {
    STATE.with(|s| s.borrow().phase == Phase::Asking)
}

/// One line of state for the script checks.
pub fn state_line() -> String {
    STATE.with(|s| {
        let st = s.borrow();
        format!(
            "QUICKKEY state={} trigger=\"{}\" words=\"{}\" why=\"{}\" presses={}",
            st.phase.as_str(),
            st.trigger,
            st.words,
            st.why,
            st.presses
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_of_works() {
        assert_eq!(id_of("CTRL+ALT+space"), "quick-ctrl-alt-space");
    }

    #[test]
    fn why_of_works() {
        assert_eq!(
            why_of("org.freedesktop.DBus.Error.UnknownInterface"),
            "this desktop has no global keys for programs"
        );
        assert_eq!(
            why_of("org.freedesktop.DBus.Error.UnknownMethod"),
            "this desktop has no global keys for programs"
        );
        assert_eq!(
            why_of("org.freedesktop.DBus.Error.ServiceUnknown"),
            "this desktop has no global keys for programs"
        );
        assert_eq!(
            why_of("app id not found"),
            "the desktop does not know Vaanam (net.hd.Vaanam.desktop is not installed)"
        );
        assert_eq!(why_of("something else"), "the desktop said no");
    }

    #[test]
    fn request_path_works() {
        assert_eq!(
            request_path(":1.42", "vaanam1"),
            "/org/freedesktop/portal/desktop/request/1_42/vaanam1"
        );
    }

    #[test]
    fn session_of_works() {
        let d = glib::VariantDict::new(None);
        d.insert_value("session_handle", &"/org/freedesktop/portal/desktop/session/1_42/vaanamquick".to_variant());
        let v = glib::Variant::tuple_from_iter([0u32.to_variant(), d.end()]);
        assert_eq!(
            session_of(&v),
            Some("/org/freedesktop/portal/desktop/session/1_42/vaanamquick".to_string())
        );
    }

    #[test]
    fn words_of_works() {
        let sd = glib::VariantDict::new(None);
        sd.insert_value("trigger_description", &"Press <Control><Alt>space".to_variant());
        let shortcut = glib::Variant::tuple_from_iter([
            "quick-ctrl-alt-space".to_variant(),
            sd.end(),
        ]);
        let ty = match glib::VariantTy::new("(sa{sv})") {
            Ok(ty) => ty,
            Err(_) => return,
        };
        let arr = glib::Variant::array_from_iter_with_type(ty, [shortcut]);
        let d = glib::VariantDict::new(None);
        d.insert_value("shortcuts", &arr);
        let v = glib::Variant::tuple_from_iter([0u32.to_variant(), d.end()]);
        assert_eq!(
            words_of(&v, "quick-ctrl-alt-space"),
            Some("Press <Control><Alt>space".to_string())
        );
        assert_eq!(words_of(&v, "other"), None);
    }

    #[test]
    fn bind_args_type() {
        let v = bind_args(
            "/org/freedesktop/portal/desktop/session/1_42/vaanamquick",
            "quick-ctrl-alt-space",
            "CTRL+ALT+space",
        );
        assert_eq!(v.type_().as_str(), "(oa(sa{sv})sa{sv})");
    }

    #[test]
    fn fresh_state_line() {
        assert_eq!(
            state_line(),
            "QUICKKEY state=off trigger=\"\" words=\"\" why=\"\" presses=0"
        );
    }
}

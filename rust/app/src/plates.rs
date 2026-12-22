//! Plates: a picture that lies over the drawn sky (a garden, palms, clouds).
//!
//! Two files for each: `<name>.jpg` = colour, already multiplied by the coverage, and
//! `<name>-a.png` = coverage, 8 bit gray, the same size. The shader reads both as one RGBA texture.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Once;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

pub struct Plate {
    pub w: i32,
    pub h: i32,
    /// RGBA8 rows from the BOTTOM up, as OpenGL wants them.
    pub rgba: Vec<u8>,
}

/// The files of a scene, or None when the scene has no plate.
pub fn files(scene: &str) -> Option<(&'static [u8], &'static [u8])> {
    match scene {
        "ursid" => Some((
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/plates/ursid.jpg")),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/plates/ursid-a.png")),
        )),
        _ => None,
    }
}

/// One picture as BGRA8 rows from the top down.
fn pixels(bytes: &'static [u8]) -> Option<(i32, i32, Vec<u8>)> {
    let tex = match gdk::Texture::from_bytes(&glib::Bytes::from_static(bytes)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("vaanam-rs: plate: {}", e);
            return None;
        }
    };
    let (w, h) = (tex.width(), tex.height());
    if w <= 0 || h <= 0 {
        return None;
    }
    let stride = w as usize * 4;
    let mut data = vec![0u8; stride * h as usize];
    tex.download(&mut data, stride); // the default format of GDK: B8G8R8A8 on little endian
    Some((w, h, data))
}

pub fn decode(scene: &str) -> Option<Plate> {
    let (jpg, png) = files(scene)?;
    let (w, h, colour) = pixels(jpg)?;
    let (aw, ah, cover) = pixels(png)?;
    if (w, h) != (aw, ah) {
        eprintln!("vaanam-rs: plate {}: colour {}x{}, coverage {}x{}", scene, w, h, aw, ah);
        return None;
    }
    let row = w as usize * 4;
    let mut rgba = vec![0u8; colour.len()];
    for y in 0..h as usize {
        let src = y * row;
        let dst = (h as usize - 1 - y) * row;
        for x in (0..row).step_by(4) {
            rgba[dst + x] = colour[src + x + 2];
            rgba[dst + x + 1] = colour[src + x + 1];
            rgba[dst + x + 2] = colour[src + x];
            rgba[dst + x + 3] = cover[src + x + 1];
        }
    }
    Some(Plate { w, h, rgba })
}

/// Threads that decode at this moment.
static BUSY: AtomicUsize = AtomicUsize::new(0);
static AT_EXIT: Once = Once::new();

/// The program may end while a plate is still being decoded (a quick --self-test). GLib is taken down
/// then under the hands of the thread, and the program aborts. So the end waits for it, at most 1 s.
extern "C" fn wait_for_threads() {
    for _ in 0..200 {
        if BUSY.load(Ordering::Acquire) == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Decode in a thread (about 60 ms), so that the first frame is not late.
pub fn load(scene: &str) -> Option<Receiver<Option<Plate>>> {
    files(scene)?;
    let (tx, rx) = channel();
    let name = scene.to_string();
    // SAFETY: a plain function without arguments that does not unwind.
    AT_EXIT.call_once(|| unsafe {
        libc::atexit(wait_for_threads);
    });
    BUSY.fetch_add(1, Ordering::AcqRel);
    let spawned = std::thread::Builder::new()
        .name("vaanam-plate".to_string())
        .spawn(move || {
            let plate = decode(&name);
            BUSY.fetch_sub(1, Ordering::AcqRel);
            let _ = tx.send(plate);
        });
    if let Err(e) = spawned {
        BUSY.fetch_sub(1, Ordering::AcqRel);
        eprintln!("vaanam-rs: plate thread: {}", e);
        return None;
    }
    Some(rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ursid_plate_is_complete() {
        let p = decode("ursid").expect("plate");
        assert_eq!((p.w, p.h), (3800, 1284));
        assert_eq!(p.rgba.len(), 3800 * 1284 * 4);
        // the lowest row is ground, the highest row at the left is open sky
        assert!(p.rgba[3] > 250, "ground is not solid: {}", p.rgba[3]);
        let top = (1283 * 3800) * 4;
        assert!(p.rgba[top + 3] < 5, "sky is not open: {}", p.rgba[top + 3]);
        // colour is multiplied by the coverage: where nothing is, it is black
        let bad = p
            .rgba
            .chunks_exact(4)
            .filter(|q| q[3] == 0 && q[0].max(q[1]).max(q[2]) > 24)
            .count();
        assert!(bad < 3800 * 1284 / 500, "colour outside of the coverage: {}", bad);
    }

    #[test]
    fn other_scenes_have_none() {
        assert!(files("aurora").is_none());
        assert!(decode("post").is_none());
    }
}

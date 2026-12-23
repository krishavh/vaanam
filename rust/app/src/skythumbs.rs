//! Sky thumbnails for the settings window: one JPEG per theme.

macro_rules! thumb {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/data/skies/",
            $name,
            ".jpg"
        ))
    };
}

/// The thumbnail of a theme, or None for an unknown name.
#[allow(dead_code)]
pub fn get(name: &str) -> Option<&'static [u8]> {
    let b: &'static [u8] = match name {
        "ursid" => thumb!("ursid"),
        "sky" => thumb!("sky"),
        "aurora" => thumb!("aurora"),
        "nebula" => thumb!("nebula"),
        "horizon" => thumb!("horizon"),
        "abyss" => thumb!("abyss"),
        "ember" => thumb!("ember"),
        "void" => thumb!("void"),
        "mecha" => thumb!("mecha"),
        "singularity" => thumb!("singularity"),
        "monsoon" => thumb!("monsoon"),
        "kolam" => thumb!("kolam"),
        "karthigai" => thumb!("karthigai"),
        "kurinji" => thumb!("kurinji"),
        "mullai" => thumb!("mullai"),
        "marutham" => thumb!("marutham"),
        "neithal" => thumb!("neithal"),
        "paalai" => thumb!("paalai"),
        "margazhi" => thumb!("margazhi"),
        "koodal" => thumb!("koodal"),
        "vizha" => thumb!("vizha"),
        _ => return None,
    };
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::get;
    use crate::themes;

    #[test]
    fn every_theme_has_a_jpeg() {
        for name in themes::ORDER.iter() {
            let n: &str = *name;
            let bytes = get(n).unwrap_or_else(|| panic!("no thumb for {}", n));
            assert!(bytes.len() >= 2, "thumb too short for {}", n);
            assert_eq!(&bytes[..2], &[0xFF, 0xD8], "not a JPEG for {}", n);
        }
    }
}

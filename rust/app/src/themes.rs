// Port of vaanam/themes.py: theme definitions, ANSI palettes and shader bindings.

pub struct Theme {
    pub name: &'static str,
    pub shader: &'static str,
    pub c1: [f32; 3],
    pub c2: [f32; 3],
    pub c3: [f32; 3],
    pub bg: [f32; 3],
    pub fg: &'static str,
    pub cursor: &'static str,
    pub accent: &'static str,
    pub palette: [&'static str; 16],
    pub dim: f32,
    pub glass: f32,
    pub own_fireball: bool,
}

pub const ORDER: [&str; 21] = [
    "kolam", "ursid", "sky", "aurora", "nebula", "horizon", "abyss", "ember", "void",
    "mecha", "singularity", "monsoon",
    "karthigai", "kurinji", "mullai", "marutham", "neithal",
    "paalai", "margazhi", "koodal", "vizha",
];

static THEMES: [Theme; 21] = [
    Theme {
        name: "ursid",
        shader: "ursid",
        c1: [0.98, 0.72, 0.40],
        c2: [0.10, 0.45, 1.00],
        c3: [0.10, 0.85, 0.80],
        bg: [0.030, 0.035, 0.070],
        fg: "#edf0f7",
        cursor: "#7fe6e0",
        accent: "#5fd6e0",
        palette: [
            "#0d1220", "#ff7f86", "#86e0b4", "#ffd18a",
            "#7db4ff", "#c0a6ff", "#5fd6e0", "#d8dfec",
            "#66728c", "#ff9ea4", "#a6eecb", "#ffe0aa",
            "#a3ccff", "#d6c4ff", "#96ecf0", "#f6f9ff",
        ],
        dim: 0.08,
        glass: 0.48,
        own_fireball: true,
    },
    Theme {
        name: "sky",
        shader: "sky",
        c1: [1.00, 0.74, 0.45],
        c2: [0.30, 0.52, 0.95],
        c3: [0.78, 0.84, 1.00],
        bg: [0.015, 0.020, 0.060],
        fg: "#e8eeff",
        cursor: "#ffd9a8",
        accent: "#8fb8ff",
        palette: [
            "#0a1020", "#ff6f8a", "#6fe0b0", "#ffd98a",
            "#7fb0ff", "#b89bff", "#5fd8ff", "#d6e2f5",
            "#5f6f8f", "#ff8fa8", "#8ff0c8", "#ffe6a8",
            "#9cc4ff", "#d0b8ff", "#8fe8ff", "#f2f7ff",
        ],
        dim: 0.10,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "aurora",
        shader: "aurora",
        c1: [0.10, 0.95, 0.60],
        c2: [0.15, 0.55, 0.95],
        c3: [0.62, 0.30, 0.95],
        bg: [0.010, 0.020, 0.045],
        fg: "#d6f5ec",
        cursor: "#5cffc8",
        accent: "#5cffc8",
        palette: [
            "#0b1220", "#ff6b8a", "#5cffc8", "#ffe08a",
            "#6fb8ff", "#c79bff", "#5fe6ff", "#cfe6e0",
            "#6b7a94", "#ff8fa8", "#8dffd8", "#ffeaa8",
            "#9ccfff", "#dbb8ff", "#8ff0ff", "#f2fffb",
        ],
        dim: 0.42,
        glass: 0.55,
        own_fireball: false,
    },
    Theme {
        name: "nebula",
        shader: "nebula",
        c1: [0.95, 0.25, 0.65],
        c2: [0.30, 0.28, 0.95],
        c3: [1.00, 0.62, 0.28],
        bg: [0.030, 0.018, 0.055],
        fg: "#eadff5",
        cursor: "#c78bff",
        accent: "#c78bff",
        palette: [
            "#120c1e", "#ff6f9c", "#7fe6a8", "#ffd27a",
            "#8f9bff", "#d18bff", "#6fd8ff", "#d9cfe8",
            "#6d6a86", "#ff92b4", "#a3f0c2", "#ffe0a3",
            "#b0b8ff", "#e4b3ff", "#9ae6ff", "#f6f0ff",
        ],
        dim: 0.45,
        glass: 0.58,
        own_fireball: false,
    },
    Theme {
        name: "horizon",
        shader: "horizon",
        c1: [1.00, 0.30, 0.62],
        c2: [1.00, 0.62, 0.18],
        c3: [0.25, 0.92, 1.00],
        bg: [0.055, 0.020, 0.075],
        fg: "#f6e6f2",
        cursor: "#ff6ec7",
        accent: "#ff6ec7",
        palette: [
            "#1a0f24", "#ff5f8f", "#6ff0b0", "#ffcf6a",
            "#7aa8ff", "#ff7ad9", "#4fe6ff", "#e8d8ea",
            "#6f6a88", "#ff86a8", "#93f5c8", "#ffdf8f",
            "#9dc0ff", "#ff9ee6", "#7ff0ff", "#fff2fb",
        ],
        dim: 0.48,
        glass: 0.60,
        own_fireball: false,
    },
    Theme {
        name: "abyss",
        shader: "abyss",
        c1: [0.15, 0.90, 0.85],
        c2: [0.08, 0.35, 0.85],
        c3: [0.35, 0.95, 0.55],
        bg: [0.008, 0.028, 0.038],
        fg: "#d5f2f0",
        cursor: "#4fd8ff",
        accent: "#4fd8ff",
        palette: [
            "#08161c", "#ff6f7f", "#5fe6b0", "#ffe08a",
            "#5aa8ff", "#9f9bff", "#4fd8ff", "#cfe6e6",
            "#5f7a86", "#ff8f9c", "#86f0c8", "#ffeaa8",
            "#86c0ff", "#b8b4ff", "#7fe6ff", "#eefcfb",
        ],
        dim: 0.40,
        glass: 0.55,
        own_fireball: false,
    },
    Theme {
        name: "ember",
        shader: "ember",
        c1: [1.00, 0.48, 0.12],
        c2: [0.72, 0.12, 0.10],
        c3: [1.00, 0.78, 0.30],
        bg: [0.045, 0.022, 0.015],
        fg: "#f5e6d8",
        cursor: "#ffa24a",
        accent: "#ffa24a",
        palette: [
            "#1a0f0a", "#ff6a5a", "#8fd88a", "#ffc46a",
            "#7fa8d8", "#e08fb0", "#6fd0c8", "#e8d6c6",
            "#7a6a60", "#ff8f7f", "#aae6a4", "#ffd68f",
            "#9dc0e6", "#f0aac8", "#8fe0d8", "#fff2e6",
        ],
        dim: 0.46,
        glass: 0.60,
        own_fireball: false,
    },
    Theme {
        name: "void",
        shader: "void",
        c1: [0.55, 0.65, 0.85],
        c2: [0.30, 0.36, 0.48],
        c3: [0.85, 0.92, 1.00],
        bg: [0.020, 0.024, 0.039],
        fg: "#dfe6f5",
        cursor: "#9fb4ff",
        accent: "#9fb4ff",
        palette: [
            "#0c0f16", "#ff7a8a", "#8fe0b0", "#ffe0a0",
            "#8fb0ff", "#c0a8ff", "#8fd8ff", "#d8dee8",
            "#5f6a80", "#ff9aa8", "#a8ecc4", "#ffeab8",
            "#a8c4ff", "#d4c0ff", "#a8e6ff", "#f2f6ff",
        ],
        dim: 0.30,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "mecha",
        shader: "mecha",
        c1: [0.95, 0.20, 0.16],
        c2: [0.16, 0.48, 1.00],
        c3: [0.76, 0.86, 1.00],
        bg: [0.012, 0.016, 0.034],
        fg: "#dfe8f7",
        cursor: "#ff5a4a",
        accent: "#4d9bff",
        palette: [
            "#0b1018", "#ff6a5a", "#6fe0a8", "#ffc46a",
            "#4d9bff", "#b08fff", "#5fd8ff", "#d6e2f5",
            "#6b7a90", "#ff8f80", "#8ff0c0", "#ffd98f",
            "#7fb8ff", "#c8aaff", "#8fe8ff", "#f2f7ff",
        ],
        dim: 0.14,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "singularity",
        shader: "singularity",
        c1: [1.00, 0.58, 0.24],
        c2: [0.52, 0.24, 0.14],
        c3: [1.00, 0.90, 0.74],
        bg: [0.008, 0.008, 0.014],
        fg: "#f3ebe0",
        cursor: "#ffb56b",
        accent: "#ffb56b",
        palette: [
            "#0d0c10", "#ff7a6b", "#9fd8a4", "#ffd08a",
            "#8fb4e8", "#d0a4e0", "#8fd4dc", "#e6dccf",
            "#756d66", "#ff9a8c", "#b8e8bc", "#ffdfa6",
            "#aeccf5", "#e2bff0", "#aee8ee", "#fff8ee",
        ],
        dim: 0.10,
        glass: 0.46,
        own_fireball: false,
    },
    Theme {
        name: "monsoon",
        shader: "monsoon",
        c1: [1.00, 0.66, 0.30],
        c2: [0.22, 0.52, 0.86],
        c3: [0.95, 0.32, 0.42],
        bg: [0.016, 0.026, 0.044],
        fg: "#e6edf4",
        cursor: "#ffc37a",
        accent: "#7fc4ff",
        palette: [
            "#0c131c", "#ff7f86", "#86dcb0", "#ffd08a",
            "#7fb8ff", "#c4a4f4", "#7fdcec", "#d6e0ea",
            "#64758a", "#ff9ca2", "#a4ecc6", "#ffdfa8",
            "#a2ccff", "#d8c0fc", "#a4ecf8", "#f4f9ff",
        ],
        dim: 0.16,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "kolam",
        shader: "kolam",
        c1: [0.96, 0.62, 0.36],
        c2: [0.72, 0.22, 0.36],
        c3: [1.00, 0.93, 0.82],
        bg: [0.032, 0.014, 0.020],
        fg: "#f7ebe2",
        cursor: "#ffcf9a",
        accent: "#ff9f7a",
        palette: [
            "#1a0d10", "#ff7480", "#a4dc9c", "#ffcb82",
            "#9cb4f0", "#e89ccc", "#8cd6cc", "#ecdcd0",
            "#84706c", "#ff96a0", "#bcecb4", "#ffdc9e",
            "#b8ccff", "#f6b8de", "#a8e8e0", "#fff6ee",
        ],
        dim: 0.14,
        glass: 0.48,
        own_fireball: false,
    },
    Theme {
        name: "karthigai",
        shader: "karthigai",
        c1: [1.00, 0.62, 0.20],
        c2: [0.80, 0.26, 0.10],
        c3: [1.00, 0.90, 0.66],
        bg: [0.012, 0.010, 0.024],
        fg: "#f6ecdc",
        cursor: "#ffc06a",
        accent: "#ffb45a",
        palette: [
            "#120d14", "#ff7a66", "#a6d896", "#ffcf7a",
            "#9ab4ee", "#dca2d2", "#92d2d0", "#eaded0",
            "#7e7070", "#ff9a88", "#bee8b0", "#ffdf9e",
            "#b6cbff", "#eebfe4", "#aee6e4", "#fff6ea",
        ],
        dim: 0.10,
        glass: 0.46,
        own_fireball: false,
    },
    Theme {
        name: "kurinji",
        shader: "kurinji",
        c1: [1.00, 0.72, 0.26],
        c2: [0.36, 0.34, 0.92],
        c3: [0.93, 0.92, 1.00],
        bg: [0.010, 0.012, 0.034],
        fg: "#eae8fb",
        cursor: "#ffd07a",
        accent: "#a99cff",
        palette: [
            "#0e0e1e", "#ff7e90", "#92d8ac", "#ffd27e",
            "#96a4ff", "#c49cff", "#8cd2ee", "#dcdaf0",
            "#6c6c94", "#ff9eac", "#b0e8c4", "#ffe2a4",
            "#b6c0ff", "#dabeff", "#aee4f8", "#f7f5ff",
        ],
        dim: 0.12,
        glass: 0.48,
        own_fireball: false,
    },
    Theme {
        name: "mullai",
        shader: "mullai",
        c1: [0.55, 0.85, 0.50],
        c2: [0.80, 0.30, 0.34],
        c3: [0.97, 0.98, 0.92],
        bg: [0.010, 0.022, 0.020],
        fg: "#e8f2e6",
        cursor: "#c8f0b0",
        accent: "#9fdc8c",
        palette: [
            "#0b1512", "#ff7f7c", "#96dc8c", "#f2d27e",
            "#90b8e8", "#d4a4d0", "#88d8c4", "#d8e4d6",
            "#647a6e", "#ff9f9a", "#b4ecaa", "#ffe2a0",
            "#b0ccf6", "#e6c0e2", "#a8ead8", "#f6fdf3",
        ],
        dim: 0.12,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "marutham",
        shader: "marutham",
        c1: [0.98, 0.55, 0.50],
        c2: [0.34, 0.50, 0.62],
        c3: [1.00, 0.90, 0.80],
        bg: [0.012, 0.022, 0.036],
        fg: "#ecf0f2",
        cursor: "#ffb8a4",
        accent: "#ff9e90",
        palette: [
            "#0d151d", "#ff7c80", "#90d8a8", "#fccc88",
            "#88b8ee", "#cca8ec", "#82d4e0", "#dae2e6",
            "#687c8c", "#ff9c9e", "#aeeac0", "#ffdea8",
            "#a8ccfa", "#dec2f8", "#a6e6ee", "#f7fbfd",
        ],
        dim: 0.14,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "neithal",
        shader: "neithal",
        c1: [1.00, 0.50, 0.26],
        c2: [0.22, 0.40, 0.62],
        c3: [1.00, 0.88, 0.72],
        bg: [0.020, 0.024, 0.040],
        fg: "#f4ebe4",
        cursor: "#ffb27a",
        accent: "#ff9e66",
        palette: [
            "#12131c", "#ff7a72", "#94d6a4", "#ffcc84",
            "#8ab2ee", "#d0a2da", "#84d0dc", "#e6dcd6",
            "#747886", "#ff9a92", "#b2e8be", "#ffdea6",
            "#aac8fa", "#e4c0ec", "#a6e4ec", "#fff7f1",
        ],
        dim: 0.14,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "paalai",
        shader: "paalai",
        c1: [1.00, 0.42, 0.14],
        c2: [0.50, 0.24, 0.12],
        c3: [1.00, 0.82, 0.52],
        bg: [0.034, 0.018, 0.012],
        fg: "#f8e8d6",
        cursor: "#ffb060",
        accent: "#ff9a4c",
        palette: [
            "#1a100b", "#ff7a5c", "#b0d08a", "#ffc868",
            "#a4b4dc", "#dca0b4", "#a0ccbc", "#ecd8c4",
            "#887060", "#ff9a80", "#c8e2a6", "#ffda92",
            "#becdf0", "#f0bfce", "#bce2d4", "#fff4e6",
        ],
        dim: 0.18,
        glass: 0.54,
        own_fireball: false,
    },
    Theme {
        name: "margazhi",
        shader: "margazhi",
        c1: [1.00, 0.70, 0.30],
        c2: [0.30, 0.42, 0.66],
        c3: [0.95, 0.95, 0.92],
        bg: [0.010, 0.014, 0.026],
        fg: "#eceff6",
        cursor: "#ffca7c",
        accent: "#ffc06c",
        palette: [
            "#0e121c", "#ff7e80", "#96dcaa", "#ffd084",
            "#90b0f2", "#c8a6ee", "#8cd4e6", "#dce2ec",
            "#6a7690", "#ff9e9e", "#b4ecc2", "#ffe0a8",
            "#b0c8fc", "#dcc2f8", "#aee6f2", "#f8faff",
        ],
        dim: 0.10,
        glass: 0.48,
        own_fireball: false,
    },
    Theme {
        name: "koodal",
        shader: "koodal",
        c1: [0.62, 0.72, 0.95],
        c2: [0.26, 0.32, 0.50],
        c3: [0.96, 0.94, 0.86],
        bg: [0.016, 0.020, 0.036],
        fg: "#ebeef6",
        cursor: "#ffdca4",
        accent: "#b4c6f6",
        palette: [
            "#10141e", "#ff8490", "#9adab2", "#f8d694",
            "#9cb4f4", "#c8acee", "#94d2e8", "#dde2ec",
            "#6e7892", "#ffa2aa", "#b6eac6", "#ffe6b4",
            "#b8cafc", "#dcc6f8", "#b2e4f2", "#f9faff",
        ],
        dim: 0.16,
        glass: 0.50,
        own_fireball: false,
    },
    Theme {
        name: "vizha",
        shader: "vizha",
        c1: [1.00, 0.74, 0.32],
        c2: [0.62, 0.12, 0.10],
        c3: [1.00, 0.94, 0.84],
        bg: [0.030, 0.014, 0.014],
        fg: "#faeee0",
        cursor: "#ffce7a",
        accent: "#ffbe62",
        palette: [
            "#1a0e0e", "#ff7466", "#a8d692", "#ffd078",
            "#a2b4ee", "#e89cbc", "#9cd0c4", "#f0dfcf",
            "#8a7068", "#ff968a", "#c0e8ae", "#ffe0a0",
            "#bccbff", "#f8bed4", "#b6e6da", "#fff7ed",
        ],
        dim: 0.16,
        glass: 0.52,
        own_fireball: false,
    },
];

/// The skies to choose from: the one that follows the desktop theme first, where there is one.
pub fn choices() -> Vec<&'static str> {
    let follow = crate::omarchy::live().map(|l| l.theme.name);
    follow.into_iter().chain(ORDER).collect()
}

/// Return the theme for `name`, falling back to kolam.
pub fn get(name: &str) -> &'static Theme {
    if name == crate::omarchy::SKY {
        if let Some(l) = crate::omarchy::live() {
            return &l.theme;
        }
    }
    for t in THEMES.iter() {
        if t.name == name {
            return t;
        }
    }
    for t in THEMES.iter() {
        if t.name == "kolam" {
            return t;
        }
    }
    &THEMES[1]
}

/// Return the theme one step after `name` in `choices`, wrapping around.
pub fn next(name: &str) -> &'static Theme {
    let all = choices();
    let idx = all.iter().position(|n| *n == name).unwrap_or(0);
    get(all[(idx + 1) % all.len()])
}

/// Convert "#rrggbb" (or "#rgb") to an [r, g, b] array of floats 0..1.
/// Bad input returns [1.0, 1.0, 1.0].
pub fn hex_rgb(hex: &str) -> [f32; 3] {
    let s = hex.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    let expanded: String;
    let s = if s.len() == 3 {
        expanded = s.chars().flat_map(|c| [c, c]).collect();
        expanded.as_str()
    } else {
        s
    };
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return [1.0, 1.0, 1.0];
    }
    let v = match u32::from_str_radix(s, 16) {
        Ok(v) => v,
        Err(_) => return [1.0, 1.0, 1.0],
    };
    [
        ((v >> 16) & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        (v & 0xFF) as f32 / 255.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_hex(h: &str) -> bool {
        let s = h.strip_prefix('#').unwrap_or(h);
        s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
    }

    #[test]
    fn twenty_one_themes() {
        assert_eq!(THEMES.len(), 21);
        assert_eq!(ORDER.len(), 21);
        for name in ORDER {
            let t = get(name);
            assert_eq!(t.name, name);
        }
    }

    #[test]
    fn palettes_have_16_valid_colors() {
        for t in THEMES.iter() {
            assert_eq!(t.palette.len(), 16);
            for c in t.palette.iter() {
                assert!(valid_hex(c), "bad palette color {} in {}", c, t.name);
            }
            assert!(valid_hex(t.fg), "bad fg in {}", t.name);
            assert!(valid_hex(t.cursor), "bad cursor in {}", t.name);
            assert!(valid_hex(t.accent), "bad accent in {}", t.name);
        }
    }

    #[test]
    fn next_cycles_all_twenty_one() {
        let mut seen: Vec<&str> = Vec::new();
        let mut cur = get("ursid");
        for _ in 0..21 {
            seen.push(cur.name);
            cur = next(cur.name);
        }
        assert_eq!(cur.name, "ursid");
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 21);
    }

    #[test]
    fn unknown_falls_back_to_kolam() {
        assert_eq!(get("nope").name, "kolam");
        assert_eq!(next("nope").name, ORDER[1]);
    }

    #[test]
    fn hex_parsing() {
        let c = hex_rgb("#ff8000");
        assert!((c[0] - 1.0).abs() < 1e-6);
        assert!((c[1] - 128.0 / 255.0).abs() < 1e-6);
        assert!(c[2].abs() < 1e-6);
        assert_eq!(hex_rgb("zzz"), [1.0, 1.0, 1.0]);
        let short = hex_rgb("#f80");
        assert!((short[0] - 1.0).abs() < 1e-6);
        assert!((short[1] - 136.0 / 255.0).abs() < 1e-6);
        assert!(short[2].abs() < 1e-6);
    }

    #[test]
    fn hex_empty_and_whitespace() {
        assert_eq!(hex_rgb(""), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("   "), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("\t\n\r "), [1.0, 1.0, 1.0]);
        let c = hex_rgb("  #ff8000  ");
        assert!((c[0] - 1.0).abs() < 1e-6);
        assert!((c[1] - 128.0 / 255.0).abs() < 1e-6);
        assert!(c[2].abs() < 1e-6);
        let d = hex_rgb("\t#123456\n");
        assert!((d[0] - 0x12 as f32 / 255.0).abs() < 1e-6);
        assert!((d[1] - 0x34 as f32 / 255.0).abs() < 1e-6);
        assert!((d[2] - 0x56 as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn hex_short_forms() {
        assert_eq!(hex_rgb("#000"), [0.0, 0.0, 0.0]);
        assert_eq!(hex_rgb("#fff"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#f00"), [1.0, 0.0, 0.0]);
        assert_eq!(hex_rgb("#0f0"), [0.0, 1.0, 0.0]);
        assert_eq!(hex_rgb("#00f"), [0.0, 0.0, 1.0]);
        let c = hex_rgb("#123");
        assert!((c[0] - 0x11 as f32 / 255.0).abs() < 1e-6);
        assert!((c[1] - 0x22 as f32 / 255.0).abs() < 1e-6);
        assert!((c[2] - 0x33 as f32 / 255.0).abs() < 1e-6);
        let d = hex_rgb("f80");
        assert!((d[0] - 1.0).abs() < 1e-6);
        assert!((d[1] - 136.0 / 255.0).abs() < 1e-6);
        assert!(d[2].abs() < 1e-6);
    }

    #[test]
    fn hex_case_insensitive() {
        let lower = hex_rgb("#abcdef");
        let upper = hex_rgb("#ABCDEF");
        let mixed = hex_rgb("#aBcDeF");
        assert_eq!(lower, upper);
        assert_eq!(lower, mixed);
        assert!((lower[0] - 0xab as f32 / 255.0).abs() < 1e-6);
        assert!((lower[1] - 0xcd as f32 / 255.0).abs() < 1e-6);
        assert!((lower[2] - 0xef as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn hex_wrong_lengths() {
        assert_eq!(hex_rgb("#f"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff80"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff800"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff80000"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff8000ff"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("##ff8000"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("####"), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn hex_invalid_digits() {
        assert_eq!(hex_rgb("#gggggg"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#12345g"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#-12345"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#+12345"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("# 12345"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#123 45"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#12345 "), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("xyz"), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn hex_non_ascii_input() {
        assert_eq!(hex_rgb("தமிழ்"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#தமிழ்"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("😀"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#😀😀"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#ff80😀"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("a\u{0301}"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("#a\u{0301}b"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("ééé"), [1.0, 1.0, 1.0]);
    }

    // hex_rgb byte-length check with multi-byte three-byte input
    #[test]
    fn hex_three_byte_multibyte_inputs() {
        assert_eq!(hex_rgb("a\u{00e9}"), [1.0, 1.0, 1.0]);
        assert_eq!(hex_rgb("\u{20ac}"), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn hex_very_long_input() {
        let long = "a".repeat(100_000);
        assert_eq!(hex_rgb(&long), [1.0, 1.0, 1.0]);
        let long_hash = format!("#{}", "f".repeat(100_000));
        assert_eq!(hex_rgb(&long_hash), [1.0, 1.0, 1.0]);
        let long_short = "f".repeat(3);
        let c = hex_rgb(&long_short);
        assert!((c[0] - 1.0).abs() < 1e-6);
        assert!((c[1] - 1.0).abs() < 1e-6);
        assert!((c[2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn hex_repeated_calls_are_stable() {
        let a = hex_rgb("#ff8000");
        let b = hex_rgb("#ff8000");
        assert_eq!(a, b);
        let c = hex_rgb("#000000");
        assert_eq!(c, [0.0, 0.0, 0.0]);
        let d = hex_rgb("#ffffff");
        assert_eq!(d, [1.0, 1.0, 1.0]);
        let e = hex_rgb("#010203");
        assert!((e[0] - 1.0 / 255.0).abs() < 1e-6);
        assert!((e[1] - 2.0 / 255.0).abs() < 1e-6);
        assert!((e[2] - 3.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn get_empty_and_unknown_names() {
        assert_eq!(get("").name, "kolam");
        assert_eq!(get(" ").name, "kolam");
        assert_eq!(get("SKY").name, "kolam");
        assert_eq!(get(" sky").name, "kolam");
        assert_eq!(get("sky ").name, "kolam");
        assert_eq!(get("sky\n").name, "kolam");
        assert_eq!(get("sk").name, "kolam");
        assert_eq!(get("sky2").name, "kolam");
    }

    #[test]
    fn get_non_ascii_and_long_names() {
        assert_eq!(get("தமிழ்").name, "kolam");
        assert_eq!(get("😀").name, "kolam");
        assert_eq!(get("a\u{0301}").name, "kolam");
        let long = "x".repeat(100_000);
        assert_eq!(get(&long).name, "kolam");
        let long_sky = format!("sky{}", "x".repeat(100_000));
        assert_eq!(get(&long_sky).name, "kolam");
    }

    #[test]
    fn get_repeated_calls_same_pointer() {
        let a = get("sky");
        let b = get("sky");
        assert!(std::ptr::eq(a, b));
        let c = get("nope");
        let d = get("nope");
        assert!(std::ptr::eq(c, d));
        assert_eq!(c.name, "kolam");
        let e = get("mecha");
        let f = get("mecha");
        assert!(std::ptr::eq(e, f));
    }

    #[test]
    fn next_unknown_and_empty() {
        assert_eq!(next("").name, "ursid");
        assert_eq!(next(" ").name, "ursid");
        assert_eq!(next("SKY").name, "ursid");
        assert_eq!(next(" sky").name, "ursid");
        assert_eq!(next("sky ").name, "ursid");
        assert_eq!(next("தமிழ்").name, "ursid");
        assert_eq!(next("😀").name, "ursid");
        let long = "x".repeat(100_000);
        assert_eq!(next(&long).name, "ursid");
    }

    #[test]
    fn next_wraps_from_last_to_first() {
        assert_eq!(next("vizha").name, "kolam");
        assert_eq!(next("koodal").name, "vizha");
        assert_eq!(next("margazhi").name, "koodal");
        assert_eq!(next("paalai").name, "margazhi");
        assert_eq!(next("neithal").name, "paalai");
        assert_eq!(next("marutham").name, "neithal");
        assert_eq!(next("mullai").name, "marutham");
        assert_eq!(next("kurinji").name, "mullai");
        assert_eq!(next("karthigai").name, "kurinji");
        assert_eq!(next("kolam").name, "ursid");
        assert_eq!(next("monsoon").name, "karthigai");
        assert_eq!(next("singularity").name, "monsoon");
        assert_eq!(next("mecha").name, "singularity");
        assert_eq!(next("void").name, "mecha");
        assert_eq!(next("ember").name, "void");
        assert_eq!(next("abyss").name, "ember");
        assert_eq!(next("horizon").name, "abyss");
        assert_eq!(next("nebula").name, "horizon");
        assert_eq!(next("aurora").name, "nebula");
        assert_eq!(next("sky").name, "aurora");
        assert_eq!(next("ursid").name, "sky");
    }

    #[test]
    fn next_repeated_calls_are_stable() {
        let a = next("sky");
        let b = next("sky");
        assert!(std::ptr::eq(a, b));
        assert_eq!(a.name, "aurora");
        let c = next("nope");
        let d = next("nope");
        assert!(std::ptr::eq(c, d));
        assert_eq!(c.name, "ursid");
    }

    #[test]
    fn order_contains_all_theme_names() {
        for name in ORDER {
            let t = get(name);
            assert_eq!(t.name, name);
            assert!(THEMES.iter().any(|x| x.name == name));
        }
        for t in THEMES.iter() {
            assert!(ORDER.contains(&t.name));
        }
    }

    #[test]
    fn only_ursid_owns_fireball() {
        for t in THEMES.iter() {
            assert_eq!(t.own_fireball, t.name == "ursid", "theme {}", t.name);
        }
    }
}

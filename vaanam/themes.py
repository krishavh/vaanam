"""Theme definitions: colors, ANSI palettes and shader scene bindings."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Theme:
    name: str
    label: str
    shader: str
    c1: tuple
    c2: tuple
    c3: tuple
    bg: tuple
    fg: str
    cursor: str
    accent: str
    palette: tuple
    dim: float
    glass: float


THEMES = {
    "ursid": Theme(
        name="ursid",
        label="Ursid",
        shader="ursid",
        c1=(0.98, 0.72, 0.40),
        c2=(0.10, 0.45, 1.00),
        c3=(0.10, 0.85, 0.80),
        bg=(0.030, 0.035, 0.070),
        fg="#edf0f7",
        cursor="#7fe6e0",
        accent="#5fd6e0",
        palette=(
            "#0d1220", "#ff7f86", "#86e0b4", "#ffd18a",
            "#7db4ff", "#c0a6ff", "#5fd6e0", "#d8dfec",
            "#66728c", "#ff9ea4", "#a6eecb", "#ffe0aa",
            "#a3ccff", "#d6c4ff", "#96ecf0", "#f6f9ff",
        ),
        dim=0.08,
        glass=0.48,
    ),
    "sky": Theme(
        name="sky",
        label="Sky",
        shader="sky",
        c1=(1.00, 0.74, 0.45),
        c2=(0.30, 0.52, 0.95),
        c3=(0.78, 0.84, 1.00),
        bg=(0.015, 0.020, 0.060),
        fg="#e8eeff",
        cursor="#ffd9a8",
        accent="#8fb8ff",
        palette=(
            "#0a1020", "#ff6f8a", "#6fe0b0", "#ffd98a",
            "#7fb0ff", "#b89bff", "#5fd8ff", "#d6e2f5",
            "#5f6f8f", "#ff8fa8", "#8ff0c8", "#ffe6a8",
            "#9cc4ff", "#d0b8ff", "#8fe8ff", "#f2f7ff",
        ),
        dim=0.10,
        glass=0.50,
    ),
    "aurora": Theme(
        name="aurora",
        label="Aurora",
        shader="aurora",
        c1=(0.10, 0.95, 0.60),
        c2=(0.15, 0.55, 0.95),
        c3=(0.62, 0.30, 0.95),
        bg=(0.010, 0.020, 0.045),
        fg="#d6f5ec",
        cursor="#5cffc8",
        accent="#5cffc8",
        palette=(
            "#0b1220", "#ff6b8a", "#5cffc8", "#ffe08a",
            "#6fb8ff", "#c79bff", "#5fe6ff", "#cfe6e0",
            "#6b7a94", "#ff8fa8", "#8dffd8", "#ffeaa8",
            "#9ccfff", "#dbb8ff", "#8ff0ff", "#f2fffb",
        ),
        dim=0.42,
        glass=0.55,
    ),
    "nebula": Theme(
        name="nebula",
        label="Nebula",
        shader="nebula",
        c1=(0.95, 0.25, 0.65),
        c2=(0.30, 0.28, 0.95),
        c3=(1.00, 0.62, 0.28),
        bg=(0.030, 0.018, 0.055),
        fg="#eadff5",
        cursor="#c78bff",
        accent="#c78bff",
        palette=(
            "#120c1e", "#ff6f9c", "#7fe6a8", "#ffd27a",
            "#8f9bff", "#d18bff", "#6fd8ff", "#d9cfe8",
            "#6d6a86", "#ff92b4", "#a3f0c2", "#ffe0a3",
            "#b0b8ff", "#e4b3ff", "#9ae6ff", "#f6f0ff",
        ),
        dim=0.45,
        glass=0.58,
    ),
    "horizon": Theme(
        name="horizon",
        label="Horizon",
        shader="horizon",
        c1=(1.00, 0.30, 0.62),
        c2=(1.00, 0.62, 0.18),
        c3=(0.25, 0.92, 1.00),
        bg=(0.055, 0.020, 0.075),
        fg="#f6e6f2",
        cursor="#ff6ec7",
        accent="#ff6ec7",
        palette=(
            "#1a0f24", "#ff5f8f", "#6ff0b0", "#ffcf6a",
            "#7aa8ff", "#ff7ad9", "#4fe6ff", "#e8d8ea",
            "#6f6a88", "#ff86a8", "#93f5c8", "#ffdf8f",
            "#9dc0ff", "#ff9ee6", "#7ff0ff", "#fff2fb",
        ),
        dim=0.48,
        glass=0.60,
    ),
    "abyss": Theme(
        name="abyss",
        label="Abyss",
        shader="abyss",
        c1=(0.15, 0.90, 0.85),
        c2=(0.08, 0.35, 0.85),
        c3=(0.35, 0.95, 0.55),
        bg=(0.008, 0.028, 0.038),
        fg="#d5f2f0",
        cursor="#4fd8ff",
        accent="#4fd8ff",
        palette=(
            "#08161c", "#ff6f7f", "#5fe6b0", "#ffe08a",
            "#5aa8ff", "#9f9bff", "#4fd8ff", "#cfe6e6",
            "#5f7a86", "#ff8f9c", "#86f0c8", "#ffeaa8",
            "#86c0ff", "#b8b4ff", "#7fe6ff", "#eefcfb",
        ),
        dim=0.40,
        glass=0.55,
    ),
    "ember": Theme(
        name="ember",
        label="Ember",
        shader="ember",
        c1=(1.00, 0.48, 0.12),
        c2=(0.72, 0.12, 0.10),
        c3=(1.00, 0.78, 0.30),
        bg=(0.045, 0.022, 0.015),
        fg="#f5e6d8",
        cursor="#ffa24a",
        accent="#ffa24a",
        palette=(
            "#1a0f0a", "#ff6a5a", "#8fd88a", "#ffc46a",
            "#7fa8d8", "#e08fb0", "#6fd0c8", "#e8d6c6",
            "#7a6a60", "#ff8f7f", "#aae6a4", "#ffd68f",
            "#9dc0e6", "#f0aac8", "#8fe0d8", "#fff2e6",
        ),
        dim=0.46,
        glass=0.60,
    ),
    "void": Theme(
        name="void",
        label="Void",
        shader="void",
        c1=(0.55, 0.65, 0.85),
        c2=(0.30, 0.36, 0.48),
        c3=(0.85, 0.92, 1.00),
        bg=(0.020, 0.024, 0.039),
        fg="#dfe6f5",
        cursor="#9fb4ff",
        accent="#9fb4ff",
        palette=(
            "#0c0f16", "#ff7a8a", "#8fe0b0", "#ffe0a0",
            "#8fb0ff", "#c0a8ff", "#8fd8ff", "#d8dee8",
            "#5f6a80", "#ff9aa8", "#a8ecc4", "#ffeab8",
            "#a8c4ff", "#d4c0ff", "#a8e6ff", "#f2f6ff",
        ),
        dim=0.30,
        glass=0.50,
    ),
    "mecha": Theme(
        name="mecha",
        label="Mecha",
        shader="mecha",
        c1=(0.95, 0.20, 0.16),
        c2=(0.16, 0.48, 1.00),
        c3=(0.76, 0.86, 1.00),
        bg=(0.012, 0.016, 0.034),
        fg="#dfe8f7",
        cursor="#ff5a4a",
        accent="#4d9bff",
        palette=(
            "#0b1018", "#ff6a5a", "#6fe0a8", "#ffc46a",
            "#4d9bff", "#b08fff", "#5fd8ff", "#d6e2f5",
            "#6b7a90", "#ff8f80", "#8ff0c0", "#ffd98f",
            "#7fb8ff", "#c8aaff", "#8fe8ff", "#f2f7ff",
        ),
        dim=0.14,
        glass=0.50,
    ),
    "singularity": Theme(
        name="singularity",
        label="Singularity",
        shader="singularity",
        c1=(1.00, 0.58, 0.24),
        c2=(0.52, 0.24, 0.14),
        c3=(1.00, 0.90, 0.74),
        bg=(0.008, 0.008, 0.014),
        fg="#f3ebe0",
        cursor="#ffb56b",
        accent="#ffb56b",
        palette=(
            "#0d0c10", "#ff7a6b", "#9fd8a4", "#ffd08a",
            "#8fb4e8", "#d0a4e0", "#8fd4dc", "#e6dccf",
            "#756d66", "#ff9a8c", "#b8e8bc", "#ffdfa6",
            "#aeccf5", "#e2bff0", "#aee8ee", "#fff8ee",
        ),
        dim=0.10,
        glass=0.46,
    ),
    "monsoon": Theme(
        name="monsoon",
        label="Monsoon",
        shader="monsoon",
        c1=(1.00, 0.66, 0.30),
        c2=(0.22, 0.52, 0.86),
        c3=(0.95, 0.32, 0.42),
        bg=(0.016, 0.026, 0.044),
        fg="#e6edf4",
        cursor="#ffc37a",
        accent="#7fc4ff",
        palette=(
            "#0c131c", "#ff7f86", "#86dcb0", "#ffd08a",
            "#7fb8ff", "#c4a4f4", "#7fdcec", "#d6e0ea",
            "#64758a", "#ff9ca2", "#a4ecc6", "#ffdfa8",
            "#a2ccff", "#d8c0fc", "#a4ecf8", "#f4f9ff",
        ),
        dim=0.16,
        glass=0.50,
    ),
    "kolam": Theme(
        name="kolam",
        label="Kolam",
        shader="kolam",
        c1=(0.96, 0.62, 0.36),
        c2=(0.72, 0.22, 0.36),
        c3=(1.00, 0.93, 0.82),
        bg=(0.032, 0.014, 0.020),
        fg="#f7ebe2",
        cursor="#ffcf9a",
        accent="#ff9f7a",
        palette=(
            "#1a0d10", "#ff7480", "#a4dc9c", "#ffcb82",
            "#9cb4f0", "#e89ccc", "#8cd6cc", "#ecdcd0",
            "#84706c", "#ff96a0", "#bcecb4", "#ffdc9e",
            "#b8ccff", "#f6b8de", "#a8e8e0", "#fff6ee",
        ),
        dim=0.14,
        glass=0.48,
    ),
    "karthigai": Theme(
        name="karthigai",
        label="Karthigai",
        shader="karthigai",
        c1=(1.00, 0.62, 0.20),
        c2=(0.80, 0.26, 0.10),
        c3=(1.00, 0.90, 0.66),
        bg=(0.012, 0.010, 0.024),
        fg="#f6ecdc",
        cursor="#ffc06a",
        accent="#ffb45a",
        palette=(
            "#120d14", "#ff7a66", "#a6d896", "#ffcf7a",
            "#9ab4ee", "#dca2d2", "#92d2d0", "#eaded0",
            "#7e7070", "#ff9a88", "#bee8b0", "#ffdf9e",
            "#b6cbff", "#eebfe4", "#aee6e4", "#fff6ea",
        ),
        dim=0.10,
        glass=0.46,
    ),
    "kurinji": Theme(
        name="kurinji",
        label="Kurinji",
        shader="kurinji",
        c1=(1.00, 0.72, 0.26),
        c2=(0.36, 0.34, 0.92),
        c3=(0.93, 0.92, 1.00),
        bg=(0.010, 0.012, 0.034),
        fg="#eae8fb",
        cursor="#ffd07a",
        accent="#a99cff",
        palette=(
            "#0e0e1e", "#ff7e90", "#92d8ac", "#ffd27e",
            "#96a4ff", "#c49cff", "#8cd2ee", "#dcdaf0",
            "#6c6c94", "#ff9eac", "#b0e8c4", "#ffe2a4",
            "#b6c0ff", "#dabeff", "#aee4f8", "#f7f5ff",
        ),
        dim=0.12,
        glass=0.48,
    ),
    "mullai": Theme(
        name="mullai",
        label="Mullai",
        shader="mullai",
        c1=(0.55, 0.85, 0.50),
        c2=(0.80, 0.30, 0.34),
        c3=(0.97, 0.98, 0.92),
        bg=(0.010, 0.022, 0.020),
        fg="#e8f2e6",
        cursor="#c8f0b0",
        accent="#9fdc8c",
        palette=(
            "#0b1512", "#ff7f7c", "#96dc8c", "#f2d27e",
            "#90b8e8", "#d4a4d0", "#88d8c4", "#d8e4d6",
            "#647a6e", "#ff9f9a", "#b4ecaa", "#ffe2a0",
            "#b0ccf6", "#e6c0e2", "#a8ead8", "#f6fdf3",
        ),
        dim=0.12,
        glass=0.50,
    ),
    "marutham": Theme(
        name="marutham",
        label="Marutham",
        shader="marutham",
        c1=(0.98, 0.55, 0.50),
        c2=(0.34, 0.50, 0.62),
        c3=(1.00, 0.90, 0.80),
        bg=(0.012, 0.022, 0.036),
        fg="#ecf0f2",
        cursor="#ffb8a4",
        accent="#ff9e90",
        palette=(
            "#0d151d", "#ff7c80", "#90d8a8", "#fccc88",
            "#88b8ee", "#cca8ec", "#82d4e0", "#dae2e6",
            "#687c8c", "#ff9c9e", "#aeeac0", "#ffdea8",
            "#a8ccfa", "#dec2f8", "#a6e6ee", "#f7fbfd",
        ),
        dim=0.14,
        glass=0.50,
    ),
    "neithal": Theme(
        name="neithal",
        label="Neithal",
        shader="neithal",
        c1=(1.00, 0.50, 0.26),
        c2=(0.22, 0.40, 0.62),
        c3=(1.00, 0.88, 0.72),
        bg=(0.020, 0.024, 0.040),
        fg="#f4ebe4",
        cursor="#ffb27a",
        accent="#ff9e66",
        palette=(
            "#12131c", "#ff7a72", "#94d6a4", "#ffcc84",
            "#8ab2ee", "#d0a2da", "#84d0dc", "#e6dcd6",
            "#747886", "#ff9a92", "#b2e8be", "#ffdea6",
            "#aac8fa", "#e4c0ec", "#a6e4ec", "#fff7f1",
        ),
        dim=0.14,
        glass=0.50,
    ),
    "paalai": Theme(
        name="paalai",
        label="Paalai",
        shader="paalai",
        c1=(1.00, 0.42, 0.14),
        c2=(0.50, 0.24, 0.12),
        c3=(1.00, 0.82, 0.52),
        bg=(0.034, 0.018, 0.012),
        fg="#f8e8d6",
        cursor="#ffb060",
        accent="#ff9a4c",
        palette=(
            "#1a100b", "#ff7a5c", "#b0d08a", "#ffc868",
            "#a4b4dc", "#dca0b4", "#a0ccbc", "#ecd8c4",
            "#887060", "#ff9a80", "#c8e2a6", "#ffda92",
            "#becdf0", "#f0bfce", "#bce2d4", "#fff4e6",
        ),
        dim=0.18,
        glass=0.54,
    ),
    "margazhi": Theme(
        name="margazhi",
        label="Margazhi",
        shader="margazhi",
        c1=(1.00, 0.70, 0.30),
        c2=(0.30, 0.42, 0.66),
        c3=(0.95, 0.95, 0.92),
        bg=(0.010, 0.014, 0.026),
        fg="#eceff6",
        cursor="#ffca7c",
        accent="#ffc06c",
        palette=(
            "#0e121c", "#ff7e80", "#96dcaa", "#ffd084",
            "#90b0f2", "#c8a6ee", "#8cd4e6", "#dce2ec",
            "#6a7690", "#ff9e9e", "#b4ecc2", "#ffe0a8",
            "#b0c8fc", "#dcc2f8", "#aee6f2", "#f8faff",
        ),
        dim=0.10,
        glass=0.48,
    ),
    "koodal": Theme(
        name="koodal",
        label="Koodal",
        shader="koodal",
        c1=(0.62, 0.72, 0.95),
        c2=(0.26, 0.32, 0.50),
        c3=(0.96, 0.94, 0.86),
        bg=(0.016, 0.020, 0.036),
        fg="#ebeef6",
        cursor="#ffdca4",
        accent="#b4c6f6",
        palette=(
            "#10141e", "#ff8490", "#9adab2", "#f8d694",
            "#9cb4f4", "#c8acee", "#94d2e8", "#dde2ec",
            "#6e7892", "#ffa2aa", "#b6eac6", "#ffe6b4",
            "#b8cafc", "#dcc6f8", "#b2e4f2", "#f9faff",
        ),
        dim=0.16,
        glass=0.50,
    ),
    "vizha": Theme(
        name="vizha",
        label="Vizha",
        shader="vizha",
        c1=(1.00, 0.74, 0.32),
        c2=(0.62, 0.12, 0.10),
        c3=(1.00, 0.94, 0.84),
        bg=(0.030, 0.014, 0.014),
        fg="#faeee0",
        cursor="#ffce7a",
        accent="#ffbe62",
        palette=(
            "#1a0e0e", "#ff7466", "#a8d692", "#ffd078",
            "#a2b4ee", "#e89cbc", "#9cd0c4", "#f0dfcf",
            "#8a7068", "#ff968a", "#c0e8ae", "#ffe0a0",
            "#bccbff", "#f8bed4", "#b6e6da", "#fff7ed",
        ),
        dim=0.16,
        glass=0.52,
    ),
}

ORDER = ["ursid", "sky", "aurora", "nebula", "horizon", "abyss", "ember", "void",
         "mecha", "singularity", "monsoon", "kolam",
         "karthigai", "kurinji", "mullai", "marutham", "neithal",
         "paalai", "margazhi", "koodal", "vizha"]


def get(name: str) -> Theme:
    """Return the theme for `name`, falling back to aurora."""
    return THEMES.get(name, THEMES["aurora"])


def next_name(name: str, delta: int = 1) -> str:
    """Return the theme key `delta` steps away in ORDER, wrapping around."""
    try:
        idx = ORDER.index(name)
    except ValueError:
        idx = 0
    return ORDER[(idx + delta) % len(ORDER)]


def hex_to_rgb(h: str) -> tuple:
    """Convert "#rrggbb" (or "#rgb") to an (r, g, b) tuple of floats 0..1."""
    s = h.strip()
    if s.startswith("#"):
        s = s[1:]
    if len(s) == 3:
        s = s[0] * 2 + s[1] * 2 + s[2] * 2
    if len(s) != 6:
        raise ValueError("bad hex color: %r" % (h,))
    try:
        v = int(s, 16)
    except ValueError:
        raise ValueError("bad hex color: %r" % (h,))
    return (((v >> 16) & 0xFF) / 255.0,
            ((v >> 8) & 0xFF) / 255.0,
            (v & 0xFF) / 255.0)


def rgba(h: str, alpha: float = 1.0):
    """Build a Gdk.RGBA from a hex color string and an alpha 0..1."""
    import gi
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk
    r, g, b = hex_to_rgb(h)
    c = Gdk.RGBA()
    c.red = r
    c.green = g
    c.blue = b
    c.alpha = float(alpha)
    return c

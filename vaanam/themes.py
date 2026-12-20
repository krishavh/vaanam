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
}

ORDER = ["sky", "aurora", "nebula", "horizon", "abyss", "ember", "void", "mecha"]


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

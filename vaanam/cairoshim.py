"""Bridge between GTK and pycairo for systems without python3-gi-cairo.

PyGObject needs the `gi._gi_cairo` extension to pass `cairo_t*` between GTK and pycairo. When it is missing,
"draw" signal handlers cannot be called and PangoCairo functions cannot take a context. This module does the
same job with ctypes: it wraps the raw `cairo_t*` with pycairo's own C API. When gi-cairo is present, the
plain PyGObject path is used.

    connect_draw(widget, handler)     # handler(widget, cr) -> bool, like the "draw" signal
    show_layout(cr, layout)           # like PangoCairo.show_layout
    update_layout(cr, layout)         # like PangoCairo.update_layout
    draw_widget(widget, cr)           # like widget.draw(cr)
"""
import ctypes
import sys
import traceback

import cairo
import gi

from . import platform

try:
    gi.require_foreign("cairo")
    HAVE_GI_CAIRO = True
except Exception:  # noqa: BLE001
    HAVE_GI_CAIRO = False

_c_void_p = ctypes.c_void_p
_keep = []          # ctypes callbacks must outlive their signal connection
_libs = {}


_LIB_KEYS = {
    "libcairo.so.2": "cairo",
    "libgobject-2.0.so.0": "gobject",
    "libpangocairo-1.0.so.0": "pangocairo",
    "libgtk-3.so.0": "gtk3",
}


def _lib(name):
    lib = _libs.get(name)
    if lib is None:
        key = _LIB_KEYS.get(name)
        if key is None:
            lib = ctypes.CDLL(name)
        else:
            lib = platform.load_lib(key)
        _libs[name] = lib
    return lib


def _ptr(obj):
    """C pointer of a GObject wrapper."""
    return _c_void_p(hash(obj))


def _ctx_ptr(cr):
    """cairo_t* inside a pycairo Context (the first field after the object header)."""
    return _c_void_p(_c_void_p.from_address(id(cr) + object.__basicsize__).value)


_wrap = None


def wrap_context(ptr):
    """pycairo Context for a raw cairo_t* (takes its own reference)."""
    global _wrap
    if _wrap is None:
        api = ctypes.pythonapi
        api.PyCapsule_GetPointer.restype = _c_void_p
        api.PyCapsule_GetPointer.argtypes = [ctypes.py_object, ctypes.c_char_p]
        capi = api.PyCapsule_GetPointer(cairo.CAPI, b"cairo.CAPI")
        ctx_type = _c_void_p.from_address(capi).value                       # Pycairo_CAPI_t.Context_Type
        from_ctx = ctypes.PYFUNCTYPE(ctypes.py_object, _c_void_p, _c_void_p, _c_void_p)(
            _c_void_p.from_address(capi + ctypes.sizeof(_c_void_p)).value)  # .Context_FromContext
        ref = _lib("libcairo.so.2").cairo_reference
        ref.restype = _c_void_p
        ref.argtypes = [_c_void_p]
        _wrap = lambda p: from_ctx(ref(p), ctx_type, None)                  # noqa: E731
    return _wrap(ptr)


_DRAWFUNC = ctypes.CFUNCTYPE(ctypes.c_int, _c_void_p, _c_void_p, _c_void_p)


def connect_draw(widget, handler):
    """Connect `handler(widget, cr)` to the widget's "draw" signal."""
    if HAVE_GI_CAIRO:
        return widget.connect("draw", handler)

    def trampoline(_wptr, crptr, _data):
        try:
            return 1 if handler(widget, wrap_context(crptr)) else 0
        except Exception:  # noqa: BLE001
            traceback.print_exc(file=sys.stderr)
            return 0

    cb = _DRAWFUNC(trampoline)
    _keep.append(cb)
    connect = _lib("libgobject-2.0.so.0").g_signal_connect_data
    connect.restype = ctypes.c_ulong
    connect.argtypes = [_c_void_p, ctypes.c_char_p, _DRAWFUNC, _c_void_p, _c_void_p, ctypes.c_int]
    return connect(_ptr(widget), b"draw", cb, None, None, 0)


def show_layout(cr, layout):
    """Draw a Pango layout at the current point."""
    if HAVE_GI_CAIRO:
        gi.require_version("PangoCairo", "1.0")
        from gi.repository import PangoCairo
        PangoCairo.show_layout(cr, layout)
        return
    fn = _lib("libpangocairo-1.0.so.0").pango_cairo_show_layout
    fn.restype = None
    fn.argtypes = [_c_void_p, _c_void_p]
    fn(_ctx_ptr(cr), _ptr(layout))


def update_layout(cr, layout):
    """Tell a layout that the context's transform changed."""
    if HAVE_GI_CAIRO:
        gi.require_version("PangoCairo", "1.0")
        from gi.repository import PangoCairo
        PangoCairo.update_layout(cr, layout)
        return
    fn = _lib("libpangocairo-1.0.so.0").pango_cairo_update_layout
    fn.restype = None
    fn.argtypes = [_c_void_p, _c_void_p]
    fn(_ctx_ptr(cr), _ptr(layout))


def draw_widget(widget, cr):
    """Draw a widget and its children into a cairo context (for screenshots)."""
    if HAVE_GI_CAIRO:
        widget.draw(cr)
        return
    fn = _lib("libgtk-3.so.0").gtk_widget_draw
    fn.restype = None
    fn.argtypes = [_c_void_p, _c_void_p]
    fn(_ptr(widget), _ctx_ptr(cr))


class DrawCache:
    """Draw a widget from a cached image; re-render only after invalidate() or a size change.

    The window repaints every animation frame (the backdrop is below everything), so a Python cairo "draw"
    handler would run 30 times a second. With the cache it runs only when the content changes.
    `render(cr, width, height)` draws the content with pycairo in widget pixels.
    """

    def __init__(self, widget, render):
        self.widget = widget
        self.render = render
        self._surface = None
        self._key = None
        self._dirty = True
        connect_draw(widget, self._on_draw)

    def invalidate(self):
        self._dirty = True
        _queue_draw(self.widget)

    def _on_draw(self, widget, cr):
        w = widget.get_allocated_width()
        h = widget.get_allocated_height()
        if w <= 0 or h <= 0:
            return False
        scale = max(1, widget.get_scale_factor())
        key = (w, h, scale)
        if self._dirty or self._surface is None or key != self._key:
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w * scale, h * scale)
            c = cairo.Context(surface)
            c.scale(scale, scale)
            try:
                self.render(c, w, h)
            except Exception:  # noqa: BLE001
                traceback.print_exc(file=sys.stderr)
            self._surface, self._key, self._dirty = surface, key, False
        cr.save()
        cr.scale(1.0 / scale, 1.0 / scale)
        cr.set_source_surface(self._surface, 0, 0)
        cr.paint()
        cr.restore()
        return False


def _queue_draw(widget):
    """The real GTK queue_draw, also when a subclass overrides the Python method."""
    from gi.repository import Gtk
    Gtk.Widget.queue_draw(widget)

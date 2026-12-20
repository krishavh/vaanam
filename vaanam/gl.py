"""Minimal OpenGL 3.3 core / GLES 3.0 binding via libepoxy (ctypes)."""

import ctypes

from . import platform


class GLError(Exception):
    """Raised when a GL call or shader compilation fails."""


# GL types
GLenum = ctypes.c_uint
GLuint = ctypes.c_uint
GLint = ctypes.c_int
GLsizei = ctypes.c_int
GLfloat = ctypes.c_float
GLboolean = ctypes.c_ubyte
GLsizeiptr = ctypes.c_ssize_t
GLchar_p = ctypes.c_char_p

_U = ctypes.c_uint
_I = ctypes.c_int
_F = ctypes.c_float
_B = ctypes.c_ubyte
_P = ctypes.c_void_p
_S = ctypes.c_ssize_t
_CP = ctypes.c_char_p
_PI = ctypes.POINTER(ctypes.c_int)
_PU = ctypes.POINTER(ctypes.c_uint)
_PF = ctypes.POINTER(ctypes.c_float)
_PCP = ctypes.POINTER(ctypes.c_char_p)

# GL constants
GL_VERTEX_SHADER = 0x8B31
GL_FRAGMENT_SHADER = 0x8B30
GL_COMPILE_STATUS = 0x8B81
GL_LINK_STATUS = 0x8B82
GL_TRIANGLES = 0x0004
GL_COLOR_BUFFER_BIT = 0x00004000
GL_FRAMEBUFFER = 0x8D40
GL_DRAW_FRAMEBUFFER = 0x8CA9
GL_READ_FRAMEBUFFER = 0x8CA8
GL_FRAMEBUFFER_BINDING = 0x8CA6
GL_DRAW_FRAMEBUFFER_BINDING = 0x8CA6
GL_COLOR_ATTACHMENT0 = 0x8CE0
GL_FRAMEBUFFER_COMPLETE = 0x8CD5
GL_TEXTURE_2D = 0x0DE1
GL_TEXTURE0 = 0x84C0
GL_RGBA = 0x1908
GL_RGBA8 = 0x8058
GL_RGBA16F = 0x881A
GL_UNSIGNED_BYTE = 0x1401
GL_FLOAT = 0x1406
GL_HALF_FLOAT = 0x140B
GL_LINEAR = 0x2601
GL_NEAREST = 0x2600
GL_CLAMP_TO_EDGE = 0x812F
GL_TEXTURE_MIN_FILTER = 0x2801
GL_TEXTURE_MAG_FILTER = 0x2800
GL_TEXTURE_WRAP_S = 0x2802
GL_TEXTURE_WRAP_T = 0x2803
GL_BLEND = 0x0BE2
GL_DEPTH_TEST = 0x0B71
GL_SCISSOR_TEST = 0x0C11
GL_VERSION = 0x1F02
GL_RENDERER = 0x1F01
GL_SHADING_LANGUAGE_VERSION = 0x8B8C
GL_NO_ERROR = 0
GL_VIEWPORT = 0x0BA2

# name -> (restype, argtypes)
_TABLE = {
    "glCreateShader": (_U, [_U]),
    "glShaderSource": (None, [_U, _I, _PCP, _PI]),
    "glCompileShader": (None, [_U]),
    "glGetShaderiv": (None, [_U, _U, _PI]),
    "glGetShaderInfoLog": (None, [_U, _I, _PI, _CP]),
    "glCreateProgram": (_U, []),
    "glAttachShader": (None, [_U, _U]),
    "glLinkProgram": (None, [_U]),
    "glGetProgramiv": (None, [_U, _U, _PI]),
    "glGetProgramInfoLog": (None, [_U, _I, _PI, _CP]),
    "glUseProgram": (None, [_U]),
    "glDeleteShader": (None, [_U]),
    "glDeleteProgram": (None, [_U]),
    "glGetUniformLocation": (_I, [_U, _CP]),
    "glUniform1f": (None, [_I, _F]),
    "glUniform2f": (None, [_I, _F, _F]),
    "glUniform3f": (None, [_I, _F, _F, _F]),
    "glUniform4f": (None, [_I, _F, _F, _F, _F]),
    "glUniform1i": (None, [_I, _I]),
    "glUniform4fv": (None, [_I, _I, _PF]),
    "glGenVertexArrays": (None, [_I, _PU]),
    "glBindVertexArray": (None, [_U]),
    "glDeleteVertexArrays": (None, [_I, _PU]),
    "glDrawArrays": (None, [_U, _I, _I]),
    "glViewport": (None, [_I, _I, _I, _I]),
    "glClearColor": (None, [_F, _F, _F, _F]),
    "glClear": (None, [_U]),
    "glGenFramebuffers": (None, [_I, _PU]),
    "glBindFramebuffer": (None, [_U, _U]),
    "glDeleteFramebuffers": (None, [_I, _PU]),
    "glCheckFramebufferStatus": (_U, [_U]),
    "glFramebufferTexture2D": (None, [_U, _U, _U, _U, _I]),
    "glGenTextures": (None, [_I, _PU]),
    "glBindTexture": (None, [_U, _U]),
    "glDeleteTextures": (None, [_I, _PU]),
    "glTexImage2D": (None, [_U, _I, _I, _I, _I, _I, _U, _U, _P]),
    "glTexParameteri": (None, [_U, _U, _I]),
    "glActiveTexture": (None, [_U]),
    "glGetIntegerv": (None, [_U, _PI]),
    "glEnable": (None, [_U]),
    "glDisable": (None, [_U]),
    "glBlendFunc": (None, [_U, _U]),
    "glGetError": (_U, []),
    "glGetString": (_CP, [_U]),
    "glReadPixels": (None, [_I, _I, _I, _I, _U, _U, _P]),
}

_lib = None
_fns = {}


def _load_lib():
    global _lib
    if _lib is None:
        try:
            _lib = platform.load_lib("epoxy")
        except OSError as exc:
            raise GLError("cannot load libepoxy.so.0: %s" % exc)
    return _lib


def _get(name):
    fn = _fns.get(name)
    if fn is not None:
        return fn
    lib = _load_lib()
    try:
        addr = ctypes.c_void_p.in_dll(lib, "epoxy_" + name).value
    except ValueError as exc:
        raise GLError("missing GL symbol epoxy_%s: %s" % (name, exc))
    if not addr:
        raise GLError("null GL entry point: epoxy_" + name)
    restype, argtypes = _TABLE[name]
    fn = ctypes.CFUNCTYPE(restype, *argtypes)(addr)
    _fns[name] = fn
    return fn


def glCreateShader(shader_type):
    return int(_get("glCreateShader")(shader_type))


def glShaderSource(shader, source_str):
    if isinstance(source_str, bytes):
        src = source_str
    else:
        src = str(source_str).encode("utf-8")
    arr = (ctypes.c_char_p * 1)(src)
    _get("glShaderSource")(shader, 1, arr, None)


def glCompileShader(shader):
    _get("glCompileShader")(shader)


def glGetShaderiv(shader, pname):
    out = ctypes.c_int(0)
    _get("glGetShaderiv")(shader, pname, ctypes.byref(out))
    return int(out.value)


def glGetShaderInfoLog(shader):
    buf = ctypes.create_string_buffer(16384)
    _get("glGetShaderInfoLog")(
        shader, 16384, None, ctypes.cast(buf, ctypes.c_char_p)
    )
    return buf.value.decode("utf-8", "replace")


def glCreateProgram():
    return int(_get("glCreateProgram")())


def glAttachShader(program, shader):
    _get("glAttachShader")(program, shader)


def glLinkProgram(program):
    _get("glLinkProgram")(program)


def glGetProgramiv(program, pname):
    out = ctypes.c_int(0)
    _get("glGetProgramiv")(program, pname, ctypes.byref(out))
    return int(out.value)


def glGetProgramInfoLog(program):
    buf = ctypes.create_string_buffer(16384)
    _get("glGetProgramInfoLog")(
        program, 16384, None, ctypes.cast(buf, ctypes.c_char_p)
    )
    return buf.value.decode("utf-8", "replace")


def glUseProgram(program):
    _get("glUseProgram")(program)


def glDeleteShader(shader):
    _get("glDeleteShader")(shader)


def glDeleteProgram(program):
    _get("glDeleteProgram")(program)


def glGetUniformLocation(program, name_str):
    if isinstance(name_str, bytes):
        name = name_str
    else:
        name = str(name_str).encode("utf-8")
    return int(_get("glGetUniformLocation")(program, name))


def glUniform1f(loc, v0):
    _get("glUniform1f")(loc, v0)


def glUniform2f(loc, v0, v1):
    _get("glUniform2f")(loc, v0, v1)


def glUniform3f(loc, v0, v1, v2):
    _get("glUniform3f")(loc, v0, v1, v2)


def glUniform4f(loc, v0, v1, v2, v3):
    _get("glUniform4f")(loc, v0, v1, v2, v3)


def glUniform1i(loc, v0):
    _get("glUniform1i")(loc, v0)


def glUniform4fv(loc, count, values):
    n = 4 * int(count)
    if n <= 0:
        _get("glUniform4fv")(loc, count, None)
        return
    vals = [float(v) for v in values]
    if len(vals) < n:
        vals.extend([0.0] * (n - len(vals)))
    arr = (ctypes.c_float * n)(*vals[:n])
    _get("glUniform4fv")(loc, count, arr)


def glGenVertexArrays():
    out = ctypes.c_uint(0)
    _get("glGenVertexArrays")(1, ctypes.byref(out))
    return int(out.value)


def glBindVertexArray(array):
    _get("glBindVertexArray")(array)


def glDeleteVertexArrays(array):
    arr = (ctypes.c_uint * 1)(int(array))
    _get("glDeleteVertexArrays")(1, arr)


def glDrawArrays(mode, first, count):
    _get("glDrawArrays")(mode, first, count)


def glViewport(x, y, w, h):
    _get("glViewport")(x, y, w, h)


def glClearColor(r, g, b, a):
    _get("glClearColor")(r, g, b, a)


def glClear(mask):
    _get("glClear")(mask)


def glGenFramebuffers():
    out = ctypes.c_uint(0)
    _get("glGenFramebuffers")(1, ctypes.byref(out))
    return int(out.value)


def glBindFramebuffer(target, framebuffer):
    _get("glBindFramebuffer")(target, framebuffer)


def glDeleteFramebuffers(framebuffer):
    arr = (ctypes.c_uint * 1)(int(framebuffer))
    _get("glDeleteFramebuffers")(1, arr)


def glCheckFramebufferStatus(target):
    return int(_get("glCheckFramebufferStatus")(target))


def glFramebufferTexture2D(target, attachment, textarget, texture, level):
    _get("glFramebufferTexture2D")(
        target, attachment, textarget, texture, level
    )


def glGenTextures():
    out = ctypes.c_uint(0)
    _get("glGenTextures")(1, ctypes.byref(out))
    return int(out.value)


def glBindTexture(target, texture):
    _get("glBindTexture")(target, texture)


def glDeleteTextures(texture):
    arr = (ctypes.c_uint * 1)(int(texture))
    _get("glDeleteTextures")(1, arr)


def glTexImage2D(target, level, internalformat, w, h, border, format, type, pixels):
    if pixels is None:
        ptr = None
    elif isinstance(pixels, int):
        ptr = ctypes.c_void_p(pixels)
    elif isinstance(pixels, (bytes, bytearray)):
        buf = ctypes.create_string_buffer(bytes(pixels), len(pixels))
        ptr = ctypes.cast(buf, ctypes.c_void_p)
    else:
        ptr = ctypes.cast(pixels, ctypes.c_void_p)
    _get("glTexImage2D")(
        target, level, internalformat, w, h, border, format, type, ptr
    )


def glTexParameteri(target, pname, param):
    _get("glTexParameteri")(target, pname, param)


def glActiveTexture(texture):
    _get("glActiveTexture")(texture)


def glGetIntegerv(pname):
    out = ctypes.c_int(0)
    _get("glGetIntegerv")(pname, ctypes.byref(out))
    return int(out.value)


def glEnable(cap):
    _get("glEnable")(cap)


def glDisable(cap):
    _get("glDisable")(cap)


def glBlendFunc(sfactor, dfactor):
    _get("glBlendFunc")(sfactor, dfactor)


def glGetError():
    return int(_get("glGetError")())


def glGetString(name):
    raw = _get("glGetString")(name)
    if raw is None:
        return ""
    if isinstance(raw, bytes):
        return raw.decode("utf-8", "replace")
    return str(raw)


def glReadPixels(x, y, w, h, fmt, typ, pixels):
    if pixels is None:
        ptr = None
    elif isinstance(pixels, int):
        ptr = ctypes.c_void_p(pixels)
    elif isinstance(pixels, (bytes, bytearray)):
        buf = ctypes.create_string_buffer(bytes(pixels), len(pixels))
        ptr = ctypes.cast(buf, ctypes.c_void_p)
    else:
        ptr = ctypes.cast(pixels, ctypes.c_void_p)
    _get("glReadPixels")(x, y, w, h, fmt, typ, ptr)


def _numbered(src):
    lines = src.splitlines()
    width = len(str(len(lines))) if lines else 1
    out = []
    for i, line in enumerate(lines, 1):
        out.append("%*d: %s" % (width, i, line))
    return "\n".join(out)


def compile_program(vertex_src, fragment_src):
    vs = glCreateShader(GL_VERTEX_SHADER)
    if not vs:
        raise GLError("glCreateShader failed for vertex shader")
    glShaderSource(vs, vertex_src)
    glCompileShader(vs)
    if not glGetShaderiv(vs, GL_COMPILE_STATUS):
        log = glGetShaderInfoLog(vs)
        glDeleteShader(vs)
        raise GLError(
            "vertex shader compile failed\n"
            + log
            + "\n--- vertex source ---\n"
            + _numbered(vertex_src)
        )

    fs = glCreateShader(GL_FRAGMENT_SHADER)
    if not fs:
        glDeleteShader(vs)
        raise GLError("glCreateShader failed for fragment shader")
    glShaderSource(fs, fragment_src)
    glCompileShader(fs)
    if not glGetShaderiv(fs, GL_COMPILE_STATUS):
        log = glGetShaderInfoLog(fs)
        glDeleteShader(vs)
        glDeleteShader(fs)
        raise GLError(
            "fragment shader compile failed\n"
            + log
            + "\n--- fragment source ---\n"
            + _numbered(fragment_src)
        )

    prog = glCreateProgram()
    if not prog:
        glDeleteShader(vs)
        glDeleteShader(fs)
        raise GLError("glCreateProgram failed")
    glAttachShader(prog, vs)
    glAttachShader(prog, fs)
    glLinkProgram(prog)
    if not glGetProgramiv(prog, GL_LINK_STATUS):
        log = glGetProgramInfoLog(prog)
        glDeleteShader(vs)
        glDeleteShader(fs)
        glDeleteProgram(prog)
        raise GLError(
            "program link failed\n"
            + log
            + "\n--- vertex source ---\n"
            + _numbered(vertex_src)
            + "\n--- fragment source ---\n"
            + _numbered(fragment_src)
        )

    glDeleteShader(vs)
    glDeleteShader(fs)
    return prog

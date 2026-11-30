"""Drives an X display with XTest (no xdotool needed): python3 xdrive.py "move 500 400; click 1; key Escape; sleep 1; shot out.png"
Commands: focus (keyboard to the window under the pointer) | move X Y | click [BUTTON] | down B | up B | drag X1 Y1 X2 Y2 [B] | scroll N (wheel clicks, + = up) |
          key NAME (X keysym, e.g. Delete, Escape, Return, z) | hold NAME SECONDS | keydown NAME | keyup NAME | ctrl NAME | type TEXT | sleep S | shot PATH"""
import ctypes, sys, time

x11 = ctypes.CDLL("libX11.so.6")
xt = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
for f in ("XTestFakeMotionEvent", "XTestFakeButtonEvent", "XTestFakeKeyEvent"):
    getattr(xt, f).argtypes = [ctypes.c_void_p] + [ctypes.c_int] * (3 if f == "XTestFakeMotionEvent" else 2) + [ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]
d = x11.XOpenDisplay(None)
if not d:
    sys.exit("no display")

x11.XDefaultRootWindow.restype = ctypes.c_ulong
x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x11.XQueryPointer.argtypes = [ctypes.c_void_p, ctypes.c_ulong] + [ctypes.POINTER(ctypes.c_ulong)] * 2 + [ctypes.POINTER(ctypes.c_int)] * 4 + [ctypes.POINTER(ctypes.c_uint)]
x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]

def focus():
    """Gives the keyboard to the window under the pointer (there is no window manager under Xvfb)."""
    root = x11.XDefaultRootWindow(d)
    r, c = ctypes.c_ulong(), ctypes.c_ulong()
    i = [ctypes.c_int() for _ in range(4)]
    m = ctypes.c_uint()
    x11.XQueryPointer(d, root, ctypes.byref(r), ctypes.byref(c), *[ctypes.byref(v) for v in i], ctypes.byref(m))
    if c.value:
        x11.XSetInputFocus(d, c.value, 2, 0)
        flush(0.3)

def flush(s=0.08):
    x11.XFlush(d); time.sleep(s)

def move(x, y):
    xt.XTestFakeMotionEvent(d, -1, int(x), int(y), 0); flush()

def button(b, down):
    xt.XTestFakeButtonEvent(d, int(b), 1 if down else 0, 0); flush()

def key(name, down=None):
    code = x11.XKeysymToKeycode(d, x11.XStringToKeysym(name.encode()))
    if down is None:
        xt.XTestFakeKeyEvent(d, code, 1, 0); flush(0.03); xt.XTestFakeKeyEvent(d, code, 0, 0); flush()
    else:
        xt.XTestFakeKeyEvent(d, code, 1 if down else 0, 0); flush(0.03)

for cmd in sys.argv[1].split(";"):
    a = cmd.split()
    if not a:
        continue
    c = a[0]
    if c == "move": move(a[1], a[2])
    elif c == "click": b = a[1] if len(a) > 1 else 1; button(b, True); button(b, False); flush(0.25)
    elif c == "dclick":
        for _ in range(2): button(1, True); button(1, False); flush(0.05)
        flush(0.25)
    elif c == "down": button(a[1], True)
    elif c == "up": button(a[1], False)
    elif c == "drag":
        b = a[5] if len(a) > 5 else 1
        move(a[1], a[2]); button(b, True)
        for k in range(1, 11):
            move(int(a[1]) + (int(a[3]) - int(a[1])) * k / 10, int(a[2]) + (int(a[4]) - int(a[2])) * k / 10)
            time.sleep(0.05)  # egui needs frames between the moves to see a drag
        button(b, False); flush(0.3)
    elif c == "scroll":
        n = int(a[1]); b = 4 if n > 0 else 5
        for _ in range(abs(n)): button(b, True); button(b, False)
    elif c == "key": key(a[1])
    elif c == "keydown": key(a[1], True)
    elif c == "keyup": key(a[1], False)
    elif c == "hold": key(a[1], True); time.sleep(float(a[2])); key(a[1], False)
    elif c == "ctrl": key("Control_L", True); key(a[1]); key("Control_L", False)
    elif c == "type":
        names = {'.': 'period', ',': 'comma', '-': 'minus', ' ': 'space', '/': 'slash', ';': 'semicolon', '=': 'equal',
                 '[': 'bracketleft', ']': 'bracketright', "'": 'apostrophe', '\\': 'backslash'}
        # shifted on a US keyboard: Shift and the key under it
        shifted = {'_': 'minus', ':': 'semicolon', '"': 'apostrophe', '@': '2', '{': 'bracketleft', '}': 'bracketright', '+': 'equal', '?': 'slash'}
        for ch in " ".join(a[1:]):
            if ch.isupper() or ch in shifted:
                key("Shift_L", True); key(shifted.get(ch, ch.lower())); key("Shift_L", False)
            else:
                key(names.get(ch, ch))
    elif c == "focus": focus()
    elif c == "sleep": time.sleep(float(a[1]))
    elif c == "shot":
        from PIL import ImageGrab
        ImageGrab.grab().save(a[1])

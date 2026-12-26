"""Runs inside the client's sandbox (server/client.rs): a private X server, one real game client on it, the client's end of the relay
to the test server, and the player's hands. One command a line on stdin (JSON), one answer a line on stdout: `ok` or `error ...`.
Nothing here outlives the sandbox: it ends when stdin closes."""
import ctypes as c
import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time

FACTORIO, PORT = sys.argv[1], int(sys.argv[2])
HERE = "/tmp/client"
SIZE = (1280, 720)


def relay():
    """The client talks UDP to 127.0.0.1:PORT in here (there is no other network); the datagrams cross a unix socket."""
    udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    udp.bind(("127.0.0.1", PORT))
    out = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    out.bind(HERE + "/relay/c")
    peer = []
    # (The first datagrams each way, for a client that gave up connecting: server/client.rs prints this file.)
    record, began, seen = open(HERE + "/relay-box.log", "w", buffering=1), time.monotonic(), {"up": 0, "down": 0}

    def note(way, data):
        seen[way] += 1
        if seen[way] <= 12:
            record.write("%.3f %s %d\n" % (time.monotonic() - began, way, len(data)))

    def up():
        while True:
            data, addr = udp.recvfrom(65536)
            peer[:] = [addr]
            note("up", data)
            out.sendto(data, HERE + "/relay/s")

    def down():
        while True:
            data = out.recv(65536)
            note("down", data)
            if peer:
                udp.sendto(data, peer[0])

    for f in (up, down):
        threading.Thread(target=f, daemon=True).start()


class Hands:
    KEYS = {"CONTROL": 0xFFE3, "SHIFT": 0xFFE1, "ALT": 0xFFE9, "ENTER": 0xFF0D, "ESCAPE": 0xFF1B, "TAB": 0xFF09,
            "BACKSPACE": 0xFF08}

    def __init__(self):
        x = self.x = c.CDLL("libX11.so.6")
        t = self.t = c.CDLL("libXtst.so.6")
        x.XOpenDisplay.restype = c.c_void_p
        x.XKeysymToKeycode.argtypes = [c.c_void_p, c.c_ulong]
        x.XKeysymToKeycode.restype = c.c_ubyte
        x.XKeycodeToKeysym.argtypes = [c.c_void_p, c.c_ubyte, c.c_int]
        x.XKeycodeToKeysym.restype = c.c_ulong
        x.XFlush.argtypes = [c.c_void_p]
        t.XTestFakeKeyEvent.argtypes = [c.c_void_p, c.c_uint, c.c_int, c.c_ulong]
        t.XTestFakeButtonEvent.argtypes = [c.c_void_p, c.c_uint, c.c_int, c.c_ulong]
        t.XTestFakeMotionEvent.argtypes = [c.c_void_p, c.c_int, c.c_int, c.c_int, c.c_ulong]
        self.d = x.XOpenDisplay(None)
        if not self.d:
            raise RuntimeError("no display")
        self.to_corner()

    def to_corner(self):
        """The game's window at the screen's corner (with no window manager it opens partly off it), so a pixel of the screen is the
        same pixel of the game."""
        x, d, u, win = self.x, c.c_void_p(self.d), c.c_uint, c.c_ulong
        x.XDefaultRootWindow.restype = win
        x.XDefaultRootWindow.argtypes = [c.c_void_p]
        root, parent, kids, n = win(), win(), c.POINTER(win)(), u()
        x.XQueryTree.argtypes = [c.c_void_p, win, c.POINTER(win), c.POINTER(win), c.POINTER(c.POINTER(win)), c.POINTER(u)]
        x.XQueryTree(d, x.XDefaultRootWindow(d), c.byref(root), c.byref(parent), c.byref(kids), c.byref(n))
        x.XGetGeometry.argtypes = [c.c_void_p, win, c.POINTER(win), c.POINTER(c.c_int), c.POINTER(c.c_int), c.POINTER(u),
                                   c.POINTER(u), c.POINTER(u), c.POINTER(u)]
        x.XMoveWindow.argtypes = [c.c_void_p, win, c.c_int, c.c_int]
        for i in range(n.value):
            at_x, at_y, w, h, border, depth = c.c_int(), c.c_int(), u(), u(), u(), u()
            x.XGetGeometry(d, kids[i], c.byref(root), c.byref(at_x), c.byref(at_y), c.byref(w), c.byref(h), c.byref(border),
                           c.byref(depth))
            if (w.value, h.value) == SIZE:
                x.XMoveWindow(d, kids[i], 0, 0)
                x.XFlush(d)
                time.sleep(0.5)
                return
        raise RuntimeError("the game's window isn't there")

    def flush(self):
        self.x.XFlush(self.d)
        time.sleep(0.03)

    def key(self, sym, down):
        self.t.XTestFakeKeyEvent(self.d, self.x.XKeysymToKeycode(self.d, sym), down, 0)
        self.flush()

    def chord(self, text):
        """`CONTROL+SHIFT+E`, `ENTER`, `r`."""
        syms = [self.KEYS.get(k, ord(k.lower()) if len(k) == 1 else None) for k in text.split("+")]
        if None in syms:
            raise ValueError("unknown key in " + text)
        for s in syms:
            self.key(s, 1)
        time.sleep(0.05)
        for s in reversed(syms):
            self.key(s, 0)

    def text(self, text):
        for ch in text:
            sym = ord(ch)
            if not 32 <= sym < 127:
                raise ValueError("only plain ASCII can be typed, not " + repr(ch))
            code = self.x.XKeysymToKeycode(self.d, sym)
            shifted = self.x.XKeycodeToKeysym(self.d, code, 0) != sym
            if shifted:
                self.key(self.KEYS["SHIFT"], 1)
            self.key(sym, 1)
            self.key(sym, 0)
            if shifted:
                self.key(self.KEYS["SHIFT"], 0)

    def point(self, at):
        self.t.XTestFakeMotionEvent(self.d, -1, int(at[0]), int(at[1]), 0)
        self.flush()
        # (The game sees what the pointer is over a frame or more later.)
        time.sleep(0.4)

    def click(self, at, button, hold):
        self.point(at)
        self.t.XTestFakeButtonEvent(self.d, button, 1, 0)
        self.flush()
        time.sleep(hold)
        self.t.XTestFakeButtonEvent(self.d, button, 0, 0)
        self.flush()


def main():
    relay()
    for d in ("/tmp/xdg", HERE + "/home"):
        os.makedirs(d, mode=0o700, exist_ok=True)
    quiet = {"stdin": subprocess.DEVNULL, "stderr": subprocess.STDOUT}
    with open(HERE + "/xvfb.log", "wb") as log:
        subprocess.Popen(["Xvfb", ":1", "-screen", "0", "%dx%dx24" % SIZE, "-nolisten", "tcp"], stdout=log, **quiet)
    for _ in range(200):
        if os.path.exists("/tmp/.X11-unix/X1"):
            break
        time.sleep(0.05)
    os.environ["DISPLAY"] = ":1"
    with open(HERE + "/stdout.log", "wb") as log:
        game = subprocess.Popen(
            [FACTORIO, "--config", HERE + "/config.ini", "--mod-directory", HERE + "/mods", "--mp-connect",
             "127.0.0.1:%d" % PORT, "--disable-audio", "--window-size", "%dx%d" % SIZE, "--video-memory-usage", "low"],
            stdout=log, **quiet)
    hands = None
    for line in sys.stdin:
        try:
            cmd = json.loads(line)
            what = cmd["do"]
            if game.poll() is not None:
                raise RuntimeError("the game client has ended (exit %s)" % game.returncode)
            if what != "quit":
                hands = hands or Hands()
            if what == "key":
                hands.chord(cmd["key"])
            elif what == "type":
                hands.text(cmd["text"])
            elif what == "point":
                hands.point(cmd["at"])
            elif what == "click":
                hands.click(cmd["at"], cmd.get("button", 1), cmd.get("hold", 0.1))
            elif what == "shot":
                subprocess.run(["import", "-window", "root", HERE + "/" + cmd["name"]], check=True, timeout=30, **quiet)
            elif what == "quit":
                game.send_signal(signal.SIGTERM)
                game.wait(timeout=30)
            else:
                raise ValueError("unknown command " + what)
            print("ok", flush=True)
            if what == "quit":
                return
        except Exception as e:  # (said to the suite, which decides)
            print("error %s: %s" % (type(e).__name__, str(e).replace("\n", " ")), flush=True)


main()

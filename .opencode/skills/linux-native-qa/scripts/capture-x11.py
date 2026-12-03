#!/usr/bin/env python3
"""Capture one application window from a fresh Linux Xvfb display."""

import argparse
import ctypes as x
import os
from pathlib import Path
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time


class Attributes(x.Structure):
    _fields_ = (
        [(key, x.c_int) for key in ("x", "y", "width", "height", "border", "depth")]
        + [("visual", x.c_void_p), ("root", x.c_ulong)]
        + [(key, x.c_int) for key in ("window_class", "bit_gravity", "win_gravity", "backing_store")]
        + [("planes", x.c_ulong), ("pixel", x.c_ulong), ("save_under", x.c_int), ("colormap", x.c_ulong),
           ("map_installed", x.c_int), ("map_state", x.c_int), ("all_masks", x.c_long),
           ("your_mask", x.c_long), ("no_propagate", x.c_long), ("override_redirect", x.c_int),
           ("screen", x.c_void_p)]
    )


def find_window(title):
    lib = x.CDLL("libX11.so.6")
    ptr, ul, integer = x.c_void_p, x.c_ulong, x.c_int
    for name, result, args in [
        ("XOpenDisplay", ptr, [x.c_char_p]),
        ("XDefaultRootWindow", ul, [ptr]),
        ("XQueryTree", integer, [ptr, ul, x.POINTER(ul), x.POINTER(ul), x.POINTER(x.POINTER(ul)), x.POINTER(x.c_uint)]),
        ("XFetchName", integer, [ptr, ul, x.POINTER(x.c_char_p)]),
        ("XGetWindowAttributes", integer, [ptr, ul, x.POINTER(Attributes)]),
        ("XFree", integer, [ptr]),
        ("XCloseDisplay", integer, [ptr]),
    ]:
        function = getattr(lib, name)
        function.restype, function.argtypes = result, args
    display = lib.XOpenDisplay(None)
    if not display:
        raise RuntimeError("Cannot open the isolated display.")
    children = x.POINTER(ul)()
    try:
        root, parent, count = ul(), ul(), x.c_uint()
        root_id = lib.XDefaultRootWindow(display)
        if not lib.XQueryTree(display, root_id, x.byref(root), x.byref(parent), x.byref(children), x.byref(count)):
            raise RuntimeError("Cannot enumerate windows on the isolated display.")
        matches = []
        for window in children[:count.value] if count.value else ():
            if not window or window == root_id:
                continue
            attrs, name = Attributes(), x.c_char_p()
            if not lib.XGetWindowAttributes(display, window, x.byref(attrs)) or attrs.map_state != 2:
                continue
            if not lib.XFetchName(display, window, x.byref(name)) or not name:
                continue
            try:
                if name.value.decode("utf-8", errors="replace") == title:
                    matches.append((window, attrs.width, attrs.height))
            finally:
                lib.XFree(name)
        if len(matches) > 1:
            raise RuntimeError("Multiple visible windows have that exact title; no capture taken.")
        return matches[0] if matches else None
    finally:
        if children:
            lib.XFree(children)
        lib.XCloseDisplay(display)


def capture(args, output):
    with tempfile.TemporaryFile() as log:
        app = subprocess.Popen(args.command, stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                               start_new_session=True)
        try:
            deadline = time.monotonic() + args.timeout
            while time.monotonic() < deadline:
                if app.poll() is not None:
                    raise RuntimeError(f"The test app exited ({app.returncode}) before capture.")
                match = find_window(args.title)
                if match:
                    window, width, height = match
                    data = subprocess.run(
                        ["import", "-window", hex(window), "+repage", "png:-"],
                        check=True, stdout=subprocess.PIPE, timeout=args.timeout,
                    ).stdout
                    if (len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n"
                            or struct.unpack(">II", data[16:24]) != (width, height)):
                        raise RuntimeError("Capture did not match the selected window; nothing saved.")
                    with output.open("xb") as file:
                        file.write(data)
                    print(output)
                    return
                time.sleep(0.2)
            raise RuntimeError("No visible window with that exact title; no capture taken.")
        finally:
            try:
                os.killpg(app.pid, signal.SIGTERM)
                app.wait(timeout=3)
            except ProcessLookupError:
                app.wait()
            except subprocess.TimeoutExpired:
                os.killpg(app.pid, signal.SIGKILL)
                app.wait()


def parse_args(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--title", required=True, help="Exact X11 window title")
    parser.add_argument("--output", required=True, type=Path, help="New PNG path in a private directory")
    parser.add_argument("--timeout", type=int, default=20)
    parser.add_argument("command", nargs=argparse.REMAINDER, help="Approved test launch command after --")
    args = parser.parse_args(argv)
    if args.command[:1] == ["--"]:
        args.command.pop(0)
    if not args.command or not args.title.strip() or args.timeout < 1:
        parser.error("Supply a title, positive timeout, and a test app command after --.")
    output = args.output.absolute()
    if output.exists() or output.is_symlink() or output.suffix.lower() != ".png":
        parser.error("Output must be a new PNG file.")
    return args, output


def run_worker(argv):
    try:
        capture(*parse_args(argv))
    except (OSError, RuntimeError, subprocess.TimeoutExpired, subprocess.CalledProcessError) as error:
        sys.exit(f"Pilot capture failed: {error}")


def main():
    parse_args(sys.argv[1:])
    for dependency in ("Xvfb", "xvfb-run", "xauth", "dbus-run-session", "import"):
        if shutil.which(dependency) is None:
            raise RuntimeError(f"Missing {dependency}; do not fall back to the desktop.")
    with tempfile.TemporaryDirectory(prefix="pilot-native-") as temp:
        env = {key: value for key, value in os.environ.items()
               if key == "PATH" or key in ("LANG", "LC_ALL") or key.startswith("LC_")}
        env.update(HOME=temp, XDG_RUNTIME_DIR=temp, GDK_BACKEND="x11", QT_QPA_PLATFORM="xcb")
        for key, directory in (("CONFIG", "config"), ("DATA", "data"), ("STATE", "state"), ("CACHE", "cache")):
            env[f"XDG_{key}_HOME"] = str(Path(temp) / directory)
        # The user-facing entry point always creates a fresh display. The worker
        # is called only inside xvfb-run, never by a CLI or environment flag.
        worker = (
            "import runpy, sys; "
            "module = runpy.run_path(sys.argv[1]); "
            "module['run_worker'](sys.argv[2:])"
        )
        subprocess.run(
            ["xvfb-run", "-a", "-s", "-screen 0 1920x1080x24 -nolisten tcp",
             "dbus-run-session", "--", sys.executable, "-c", worker,
             str(Path(__file__).resolve()), *sys.argv[1:]],
            env=env, check=True,
        )


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode if error.returncode > 0 else 1)
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        sys.exit(f"Pilot capture failed: {error}")

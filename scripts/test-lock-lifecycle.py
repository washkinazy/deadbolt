#!/usr/bin/env python3
"""Exercise Waytumbler in a disposable Niri session with a private PAM policy."""

import contextlib
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
FIXTURE_TEST = ["--ignored", "--exact", "compositor_fixture", "--nocapture"]
SYNTHETIC_PASSWORD = "waytumbler-ci"


def cargo_test_binary():
    result = subprocess.run(
        ["cargo", "test", "--locked", "--offline", "--no-run", "--message-format=json"],
        check=True,
        cwd=ROOT,
        stdout=subprocess.PIPE,
        text=True,
        timeout=180,
    )
    for line in result.stdout.splitlines():
        record = json.loads(line)
        if (record.get("target", {}).get("name") == "waytumbler"
                and record.get("profile", {}).get("test")
                and record.get("executable")):
            return record["executable"]
    raise RuntimeError("Cargo did not report the Waytumbler test binary")


@contextlib.contextmanager
def process(args, **kwargs):
    with subprocess.Popen(args, start_new_session=True, **kwargs) as child:
        try:
            yield child
        finally:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            else:
                try:
                    child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
            child.wait(timeout=2)


def read_startup_line(child):
    if not select.select([child.stdout], [], [], 10)[0]:
        raise RuntimeError(f"{child.args[0]} did not report startup")
    line = child.stdout.readline().strip()
    if not line:
        raise RuntimeError(f"{child.args[0]} exited before startup")
    return line


def wait_for(condition, description):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if condition():
            return
        time.sleep(0.025)
    raise RuntimeError(f"Timed out waiting for {description}")


def run(args, env, **kwargs):
    return subprocess.run(args, env=env, check=True, timeout=10, text=True, **kwargs)


def assert_pending(child):
    try:
        child.wait(timeout=0.1)
    except subprocess.TimeoutExpired:
        return
    raise RuntimeError("a lock request returned before compositor confirmation")


def create_pam_fixture(directory):
    pam = directory / "pam"
    pam.mkdir(mode=0o700)
    verifier = pam / "verify-token"
    attempted = pam / "attempted"
    verifier.write_text(
        "#!/bin/sh\n"
        "IFS= read -r token || :\n"
        'printf "attempted\\n" > "$1"\n'
        f'[ "$token" = "{SYNTHETIC_PASSWORD}" ]\n'
    )
    (pam / "system-auth").write_text(
        "auth required pam_exec.so expose_authtok quiet quiet_log "
        f"/bin/sh {verifier} {attempted}\n"
        "account required pam_permit.so\n"
    )
    return pam, attempted


def exercise(directory, binary):
    env = os.environ.copy()
    for key in (
        "DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "WAYLAND_DEBUG",
        "NIRI_SOCKET", "DBUS_SESSION_BUS_ADDRESS", "NOTIFY_SOCKET",
        "WAYTUMBLER_SOCKET_IDENTITY", "WAYTUMBLER_TEST_REQUEST", "WAYTUMBLER_TEST_START_GATE",
    ):
        env.pop(key, None)
    for key in ("HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"):
        path = directory / key.lower()
        path.mkdir(mode=0o700)
        env[key] = str(path)
    env.update(
        GDK_BACKEND="wayland", GSK_RENDERER="cairo", GSETTINGS_BACKEND="memory",
        GTK_A11Y="none", LIBGL_ALWAYS_SOFTWARE="1", GIO_USE_VFS="local",
        DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={directory / 'no-system-bus'}",
    )
    pam, attempted = create_pam_fixture(directory)
    env["WAYTUMBLER_TEST_PAM_DIR"] = str(pam)

    bus_config = directory / "bus.conf"
    bus_config.write_text(
        "<busconfig><type>session</type>"
        f"<listen>unix:tmpdir={directory}</listen><auth>EXTERNAL</auth>"
        '<policy context="default"><allow send_destination="*"/>'
        '<allow receive_sender="*"/><allow own="*"/></policy></busconfig>'
    )
    niri_config = directory / "niri.kdl"
    niri_config.write_text('input { keyboard { xkb { layout "us"; }; }; }\nhotkey-overlay { skip-at-startup; }\n')
    socket_file = directory / "niri-session"
    worker_log = directory / "locker.log"
    with contextlib.ExitStack() as stack:
        def log(name):
            return stack.enter_context((directory / f"{name}.log").open("w"))

        bus = stack.enter_context(process(
            ["dbus-daemon", f"--config-file={bus_config}", "--nofork", "--print-address=1"],
            env=env, stdout=subprocess.PIPE, stderr=log("bus"), text=True,
        ))
        env["DBUS_SESSION_BUS_ADDRESS"] = read_startup_line(bus)
        xvfb = stack.enter_context(process(
            ["Xvfb", "-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp"],
            env=env, stdout=subprocess.PIPE, stderr=log("xvfb"), text=True,
        ))
        display = read_startup_line(xvfb)
        if not display.isascii() or not display.isdigit():
            raise RuntimeError("Xvfb did not return a private X display number")
        env["DISPLAY"] = f":{display}"
        run([binary, "--ignored", "--exact", "panel::tests::places_the_password_caret_after_the_visible_mask"],
            dict(env, GDK_BACKEND="x11"))

        niri_log = log("niri")
        compositor = stack.enter_context(process(
            ["niri", "--config", niri_config, "--", "sh", "-c",
             'printf "%s\\n%s\\n" "$WAYLAND_DISPLAY" "$NIRI_SOCKET" > "$1"', "sh", socket_file],
            env=env, stdout=niri_log, stderr=niri_log,
        ))
        wait_for(lambda: socket_file.is_file() and len(socket_file.read_text().splitlines()) == 2,
                 "the nested Wayland display and IPC socket")
        env["WAYLAND_DISPLAY"], env["NIRI_SOCKET"] = socket_file.read_text().splitlines()
        window = run(["xdotool", "search", "--sync", "--onlyvisible", "--pid", str(compositor.pid)],
                     env, capture_output=True).stdout.splitlines()[0]
        run(["xdotool", "windowfocus", "--sync", window], env)

        runtime = Path(env["XDG_RUNTIME_DIR"])
        worker_output = log("locker")
        locker = stack.enter_context(process(
            [binary, *FIXTURE_TEST],
            env=dict(env, WAYTUMBLER_TEST_START_GATE="1"),
            stdin=subprocess.PIPE, stdout=worker_output, stderr=worker_output,
        ))
        wait_for(lambda: "Waytumbler fixture claimed the display" in worker_log.read_text(),
                 "the fixture worker's display claim")
        request_env = dict(env, WAYTUMBLER_TEST_REQUEST="1")
        requester_log = log("requests")
        requests = [
            stack.enter_context(process([binary, *FIXTURE_TEST], env=request_env,
                                        stdout=requester_log, stderr=requester_log))
            for _ in range(2)
        ]
        for request in requests:
            assert_pending(request)
        if list(runtime.glob("waytumbler-*.sock")):
            raise RuntimeError("Waytumbler advertised readiness before the private worker started")
        locker.stdin.write(b"R")
        locker.stdin.close()
        for request in requests:
            if request.wait(timeout=10) != 0:
                raise RuntimeError("an overlapping lock request failed")
        run([binary, *FIXTURE_TEST], request_env)

        def outputs():
            return json.loads(run(["niri", "msg", "--json", "outputs"], env,
                                  capture_output=True).stdout)

        available = outputs()
        if len(available) != 1:
            raise RuntimeError(f"Expected one nested output, found {len(available)}")
        output = next(iter(available))
        run(["niri", "msg", "output", output, "scale", "2"], env, capture_output=True)
        wait_for(lambda: outputs()[output]["logical"]["scale"] == 2, "the locked output's scale change")

        def enter_password(value):
            run(["xdotool", "type", "--clearmodifiers", "--file", "-"], env, input=value)
            run(["xdotool", "key", "Return"], env)

        enter_password("synthetic-denial")
        wait_for(attempted.is_file, "the rejected private authentication attempt")
        run([binary, *FIXTURE_TEST], request_env)
        assert_pending(locker)

        # The normal locker imposes a retry delay after a rejected attempt.
        def unlock_after_retry():
            if locker.poll() is not None:
                return True
            run(["xdotool", "key", "Escape"], env)
            enter_password(SYNTHETIC_PASSWORD)
            try:
                locker.wait(timeout=0.25)
                return True
            except subprocess.TimeoutExpired:
                return False

        wait_for(unlock_after_retry, "the authenticated unlock")
        if locker.returncode != 0:
            raise RuntimeError("the private lock worker did not complete an authenticated unlock")
        if list(runtime.glob("waytumbler-*.sock")):
            raise RuntimeError("the readiness socket remained after unlock")


def main():
    binary = cargo_test_binary()
    with tempfile.TemporaryDirectory(prefix="wt-lock-", dir="/tmp") as temporary:
        directory = Path(temporary)
        try:
            exercise(directory, binary)
        except (OSError, RuntimeError, subprocess.SubprocessError):
            for name in ("xvfb", "bus", "niri", "locker", "requests"):
                path = directory / f"{name}.log"
                if path.exists():
                    print(f"{name} log:", path.read_text(errors="replace"), sep="\n", flush=True)
            raise
    print("Waytumbler lock lifecycle passed in private Niri and PAM fixtures.")


if __name__ == "__main__":
    main()

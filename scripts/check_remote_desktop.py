"""Linux GUI acceptance of authenticated connection, file and text consent, and disconnect.

Run from a staged preview under a private Xvfb. No real profiles, passwords,
files, keychain entries, or network endpoints are used.
"""
import csv
from io import StringIO
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess as sp
import sys
import time

import pexpect

from smoke_remote_desktop import smoke


def command(*args, **kwargs):
    return sp.run(args, check=True, timeout=15, **kwargs)


def endpoint():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return f"127.0.0.1:{sock.getsockname()[1]}"


def test_certificates(root):
    def openssl(*args):
        command("openssl", *args, cwd=root, stdout=sp.DEVNULL, stderr=sp.DEVNULL)

    (root / "leaf.ext").write_text("subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n")
    openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
            "-nodes", "-days", "2", "-subj", "/CN=ShareCraft-CI-CA", "-keyout", "ca.key", "-out", "ca.pem")
    openssl("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
            "-nodes", "-subj", "/CN=localhost", "-keyout", "leaf.key", "-out", "leaf.csr")
    openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-CAcreateserial", "-days", "1", "-extfile", "leaf.ext", "-out", "leaf.pem")
    for name in ("ca", "leaf"):
        openssl("x509", "-in", f"{name}.pem", "-outform", "DER", "-out", f"{name}.der")
    openssl("pkcs8", "-topk8", "-nocrypt", "-in", "leaf.key", "-outform", "DER", "-out", "leaf.pk8")


def label_matches(tsv, want, *, control=False):
    lines = {}
    for row in csv.DictReader(StringIO(tsv), delimiter="\t"):
        word = re.sub(r"[^a-z]", "", (row.get("text") or "").lower())
        if word:
            group = tuple(row[k] for k in ("block_num", "par_num", "line_num"))
            lines.setdefault(group, []).append((word, int(row["left"]), int(row["top"]),
                                                int(row["width"]), int(row["height"])))
    matches = []
    for line in lines.values():
        for i in range(len(line) - len(want) + 1):
            span = line[i:i + len(want)]
            if [word[0] for word in span] == want:
                if control:
                    # Extra words with normal inter-word spacing are part of
                    # prose, not a separate button. Gap is in 2x OCR pixels.
                    def separated(left, right):
                        return right[1] - (left[1] + left[3]) >= 30
                    end = i + len(want)
                    if (i and not separated(line[i - 1], span[0])) or (
                        end < len(line) and not separated(span[-1], line[end])
                    ):
                        continue
                _, x, y, _, height = span[0]
                last = span[-1]
                matches.append(((x + last[1] + last[3]) // 4, (2 * y + height) // 4))
    return lines, matches


def verification_code(window):
    find_text(window, "codes match", seconds=90, control=True)
    png = command("import", "-window", window, "png:-", capture_output=True).stdout
    for contrast in (("-threshold", "70%"), ("-threshold", "50%"), ()):
        scaled = command("convert", "png:-", "-colorspace", "Gray", *contrast,
                         "-negate", "-resize", "200%", "png:-", input=png, capture_output=True).stdout
        result = command("tesseract", "stdin", "stdout", "--psm", "11",
                         input=scaled, capture_output=True).stdout.decode()
        # Only consider an entire line of six digits, not a fragment of a key or path.
        codes = re.findall(r"^\s*([0-9]{6})\s*$", result, flags=re.MULTILINE)
        if len(codes) == 1:
            return codes[0]
    if location := os.environ.get("SHARECRAFT_GUI_CAPTURE_DIR"):
        directory = Path(location)
        directory.mkdir(parents=True, exist_ok=True)
        # The code belongs to an ephemeral test and is invalid when this job ends.
        (directory / "verification-code-window.png").write_bytes(png)
    raise RuntimeError("Could not read one six-digit verification code")


def find_text(window, phrase, seconds=25, *, control=False, expected=1):
    want = phrase.lower().split()
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        png = command("import", "-window", window, "png:-", capture_output=True).stdout
        # The bright blue primary button can hide its white label from OCR
        # unless we separate the text from the fill. A second threshold
        # preserves dimmed status labels on the main screen.
        for contrast in (("-threshold", "70%"), ("-threshold", "50%"), ()):
            scaled = command("convert", "png:-", "-colorspace", "Gray", *contrast,
                             "-negate", "-resize", "200%", "png:-",
                             input=png, capture_output=True).stdout
            result = command("tesseract", "stdin", "stdout", "--psm", "11", "tsv",
                             input=scaled, capture_output=True)
            lines, matches = label_matches(result.stdout.decode(), want, control=control)
            if len(matches) == expected:
                return matches[0]
        time.sleep(0.25)
    if capture_dir := os.environ.get("SHARECRAFT_GUI_CAPTURE_DIR"):
        directory = Path(capture_dir)
        directory.mkdir(parents=True, exist_ok=True)
        # This display contains only disposable test profiles; capture one window, not the desktop.
        (directory / "failed-window.png").write_bytes(png)
        (directory / "recognized-labels.txt").write_text("\n".join(
            " ".join(word[0] for word in line) for line in lines.values()
        ))
    raise RuntimeError(f"Did not find {expected} visible UI label(s): {phrase}")


def click(window, phrase):
    x, y = find_text(window, phrase, control=True)
    click_at(window, x, y)


def click_at(window, x, y):
    command("xdotool", "mousemove", "--window", window, str(x), str(y),
            "sleep", "0.10", "mousedown", "1", "sleep", "0.10", "mouseup", "1")


def field_pixels(window, x, y):
    png = command("import", "-window", window, "png:-", capture_output=True).stdout
    crop = f"96x18+{max(0, x - 48)}+{max(0, y - 9)}"
    return command("convert", "png:-", "-crop", crop, "rgb:-",
                   input=png, capture_output=True).stdout


def type_passphrase(window, password):
    hint = "click here and type passphrase"
    for _ in range(3):
        command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
        # X11 can report the resized surface before GPUI relays out the
        # centered form. A stale position can land outside the password box.
        point = find_text(window, hint)
        time.sleep(0.25)
        x, y = find_text(window, hint)
        if abs(x - point[0]) > 8 or abs(y - point[1]) > 8:
            continue
        before = field_pixels(window, x, y)
        click_at(window, x, y)
        # Let GPUI process focus before sending XTEST keystrokes.
        time.sleep(0.25)
        command("xdotool", "type", "--delay", "30", "--clearmodifiers", "--", password)
        for _ in range(5):
            if field_pixels(window, x, y) != before:
                return
            time.sleep(0.1)
    if location := os.environ.get("SHARECRAFT_GUI_CAPTURE_DIR"):
        directory = Path(location)
        directory.mkdir(parents=True, exist_ok=True)
        command("import", "-window", window, str(directory / "passphrase-input.png"))
        focus = command("xdotool", "getwindowfocus", capture_output=True, text=True).stdout.strip()
        pointer = command("xdotool", "getmouselocation", capture_output=True, text=True).stdout.strip()
        (directory / "input-state.txt").write_text(f"Target window: {window}; keyboard focus: {focus}\nPointer: {pointer}\n")
    raise RuntimeError("Passphrase field did not redraw after entering disposable input")



class LoopbackJourney:
    def __init__(self, binary):
        self.binary = binary
        self.passwords = {}
        self.keys = []
        self.settings = {}
        self.incoming = {}
        self.payload = None
        self.relay = None
        self.address = endpoint()

    def prepare_profile(self, name, profile, env):
        env["SHARECRAFT_IDENTITY"] = str(profile / "identity.sc")
        password = secrets.token_hex(16)
        self.passwords[name] = password
        with pexpect.spawn(str(self.binary.with_name("sharecraft")), ["identity-init"],
                           timeout=15, encoding="utf-8", env=env) as cli:
            for prompt in ("New device identity passphrase", "Confirm passphrase:"):
                cli.expect_exact(prompt)
                cli.sendline(password)
            cli.expect(r"Public key: ([A-Za-z0-9+/=]+)")
            self.keys.append(cli.match.group(1))
            cli.expect(pexpect.EOF)
            cli.close()
            if cli.exitstatus != 0:
                raise RuntimeError("Could not create disposable encrypted identity")
        fixture = profile.parent
        incoming = profile / "incoming"
        incoming.mkdir()
        self.incoming[name] = incoming
        settings = dict(
            version=1, device_name=f"CI {name}", listen=endpoint(),
            discoverable=False, download_dir=str(incoming), retain_history=False,
            trusted_devices={},
            remote=dict(enabled=True, connect_on_startup=True, endpoint=self.address,
                        server_name="localhost", ca_certificate=str(fixture / "ca.der")),
        )
        self.settings[name] = (Path(env["SHARECRAFT_CONFIG_DIR"]) / "settings.json", settings)
        if len(self.keys) == 2:
            if len(set(self.keys)) != 2:
                raise RuntimeError("Desktop profiles must have distinct identities")
            for (profile_settings, config), peer, label in zip(
                self.settings.values(), reversed(self.keys), ("Test recipient", "Test sender"), strict=True,
            ):
                config["trusted_devices"] = {peer: label}
                profile_settings.write_text(json.dumps(config))
            self.payload = fixture / "sharecraft-ci-dummy.txt"
            self.payload.write_bytes(b"ShareCraft private CI fixture\n")
            test_certificates(fixture)
            (fixture / "allowlist.json").write_text(json.dumps(self.keys))
            self.relay = sp.Popen(
                [str(self.binary.with_name("sharecraft-signaling")), "--tls-test", self.address,
                 "allowlist.json", "leaf.der", "leaf.pk8", "ca.der"],
                cwd=fixture,
            )

    def launch_args(self, name):
        if name != "sender":
            return []
        if self.payload is None:
            raise RuntimeError("Missing disposable file fixture")
        return ["--", str(self.payload)]

    def decline_file_invitation(self, windows):
        sender, receiver = windows["sender"], windows["receiver"]
        receive_dir = self.incoming["receiver"]
        before = set(receive_dir.rglob("*"))
        command("xdotool", "windowraise", sender, "windowfocus", "--sync", sender)
        click(sender, "test recipient")
        click(sender, "send staged files remotely")
        command("xdotool", "windowraise", receiver, "windowfocus", "--sync", receiver)
        find_text(receiver, "accept invitation")
        click(receiver, "decline")
        find_text(receiver, "no pending invitations")
        command("xdotool", "windowraise", sender, "windowfocus", "--sync", sender)
        find_text(sender, "approval declined")
        if set(receive_dir.rglob("*")) != before:
            raise RuntimeError("Declining the invitation changed the receive directory")
        click(sender, "devices")
        find_text(sender, "listening for invitations")
        print("Receiver declined the file invitation; no files were published and sender reconnected.")

    def review_file_content(self, windows, *, accept):
        sender, receiver = windows["sender"], windows["receiver"]
        receive_dir = self.incoming["receiver"]
        before = set(receive_dir.rglob("*"))
        command("xdotool", "windowraise", sender, "windowfocus", "--sync", sender)
        click(sender, "test recipient")
        click(sender, "send staged files remotely")
        command("xdotool", "windowraise", receiver, "windowfocus", "--sync", receiver)
        click(receiver, "accept invitation")
        print("Waiting for both verification prompts after requesting invitation acceptance.", flush=True)
        # Do not confirm either dialog unless the codes independently read from
        # both windows match exactly.
        if verification_code(sender) != verification_code(receiver):
            raise RuntimeError("Verification codes did not match")
        for window in (sender, receiver):
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            click(window, "codes match")
        find_text(receiver, "offered files")
        if set(receive_dir.rglob("*")) != before:
            raise RuntimeError("Receive directory changed before content approval")
        if accept:
            click(receiver, "accept")
            find_text(sender, "remote publication acknowledged", seconds=45)
            find_text(receiver, "show received folder in file manager")
            incoming = list(receive_dir.rglob(self.payload.name))
            if (len(incoming) != 1 or not incoming[0].is_file()
                    or incoming[0].read_bytes() != self.payload.read_bytes()):
                raise RuntimeError("Approved file was not published with identical contents")
            print("Approved file matched byte for byte and sender confirmed publication.", flush=True)
        else:
            click(receiver, "reject")
            find_text(receiver, "approval declined")
            # The sender must distinguish a content rejection from transport
            # failure, in addition to the earlier rejected invitation.
            find_text(sender, "approval declined", expected=2)
            if set(receive_dir.rglob("*")) != before:
                raise RuntimeError("Rejecting the content changed the receive directory")
            print("Verified codes matched, but receiver rejected content and wrote no files.", flush=True)
        for window in (sender, receiver):
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            click(window, "devices")
            find_text(window, "listening for invitations")

    def send_remote_text(self, windows):
        sender, receiver = windows["sender"], windows["receiver"]
        body = "ShareCraft remote message fixture"
        command("xdotool", "windowraise", sender, "windowfocus", "--sync", sender)
        click(sender, "test recipient")
        x, y = find_text(sender, "type a remote message")
        click_at(sender, x, y)
        time.sleep(0.25)
        command("xdotool", "type", "--delay", "30", "--clearmodifiers", "--", body)
        find_text(sender, body)
        click(sender, "send text remotely")
        command("xdotool", "windowraise", receiver, "windowfocus", "--sync", receiver)
        click(receiver, "accept invitation")
        if verification_code(sender) != verification_code(receiver):
            raise RuntimeError("Text transfer verification codes did not match")
        for window in (sender, receiver):
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            click(window, "codes match")
        find_text(receiver, "bytes of text")
        click(receiver, "accept")
        find_text(sender, "text acknowledged", seconds=45)
        click(receiver, "copy received text")
        # The X11 selection owner responds asynchronously after the UI click.
        # Retry reading, not approving or copying again; exact bytes remain required.
        deadline = time.monotonic() + 10
        while True:
            read = sp.run(("xclip", "-selection", "clipboard", "-out"), capture_output=True, timeout=5)
            if read.returncode == 0 and read.stdout == body.encode("utf-8"):
                break
            if time.monotonic() >= deadline:
                raise RuntimeError("Received remote message did not match the sent text")
            time.sleep(0.2)
        for window in (sender, receiver):
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            click(window, "devices")
            find_text(window, "listening for invitations")
        print("Approved text matched exactly on the receiver, sender acknowledged, and both reconnected.", flush=True)

    def run(self, windows):
        if self.relay is None or self.relay.poll() is not None:
            raise RuntimeError("Disposable TLS relay did not start")
        # Keep the two X11 windows physically separate: no click or hover can
        # land on the overlapping peer, even if it repaints during focus.
        for index, window in enumerate(windows.values()):
            command("xdotool", "windowsize", "--sync", window, "1360", "1080")
            command("xdotool", "windowmove", "--sync", window, str(20 + 1400 * index), "20")
        for name, window in windows.items():
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            print(f"Unlocking disposable {name} profile.", flush=True)
            if name == "sender":
                # Exercise the full review wizard with an already configured
                # folder. Receiver separately covers the direct unlock path.
                click(window, "review setup preferences")
                find_text(window, "listening address")
                click(window, "continue")
                find_text(window, "choose folder", control=True)
                click(window, "continue")
                find_text(window, "retain redacted history")
                click(window, "continue")
            type_passphrase(window, self.passwords[name])
            click(window, "start sharecraft")
            find_text(window, "listening for invitations")
        self.decline_file_invitation(windows)
        try:
            self.review_file_content(windows, accept=False)
            self.review_file_content(windows, accept=True)
            self.send_remote_text(windows)
        except Exception:
            if location := os.environ.get("SHARECRAFT_GUI_CAPTURE_DIR"):
                directory = Path(location)
                directory.mkdir(parents=True, exist_ok=True)
                for name, window in windows.items():
                    sp.run(["import", "-window", window, str(directory / f"{name}-consent-window.png")],
                           timeout=10, check=False)
            raise
        for window in windows.values():
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            click(window, "disconnect stop reconnecting")
            find_text(window, "connect to signaling")
        # Exceed the initial reconnect back-off. Each window must remain disconnected.
        time.sleep(4)
        for window in windows.values():
            command("xdotool", "windowraise", window, "windowfocus", "--sync", window)
            find_text(window, "connect to signaling", seconds=5)
        print("Both Linux desktop profiles unlocked, authenticated to loopback TLS, and stayed disconnected on request.")

    def close(self):
        if self.relay is not None and self.relay.poll() is None:
            self.relay.terminate()
            try:
                self.relay.wait(timeout=5)
            except sp.TimeoutExpired:
                self.relay.kill()
                self.relay.wait()


if __name__ == "__main__":
    os.umask(0o077)
    binary = Path(sys.argv[1]).resolve(strict=True)
    journey = LoopbackJourney(binary)
    smoke(binary, journey)

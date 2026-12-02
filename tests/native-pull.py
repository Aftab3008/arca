"""Smoke-test a built Arca binary with only a loopback registry available."""

import argparse
import fcntl
import gzip
import hashlib
import json
import os
import platform
import pty
import struct
import subprocess
import tempfile
import termios
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

REPOSITORY = "test/native-pull"
MANIFEST = "application/vnd.oci.image.manifest.v1+json"
CONFIG = "application/vnd.oci.image.config.v1+json"
LAYER = "application/vnd.oci.image.layer.v1.tar+gzip"
REFERENCE_ANNOTATION = "org.opencontainers.image.ref.name"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def descriptor(media_type, data):
    return {"mediaType": media_type, "digest": digest(data), "size": len(data)}


def terminal_pull(command, root, env):
    master, terminal = pty.openpty()
    try:
        fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
        subprocess.run(
            command,
            cwd=root,
            env=dict(env, TERM="xterm"),
            stderr=terminal,
            stdout=subprocess.PIPE,
            timeout=30,
            check=True,
        )
        os.set_blocking(master, False)
        output = bytearray()
        try:
            while chunk := os.read(master, 4096):
                output.extend(chunk)
        except BlockingIOError:
            pass
        return output.decode()
    finally:
        os.close(terminal)
        os.close(master)


def smoke_test(binary):
    machine = platform.machine()
    arch = {"x86_64": "amd64", "aarch64": "arm64"}.get(machine, machine)
    tar = bytes(1024)  # Empty tar archive: two end-of-archive blocks.
    layer = gzip.compress(tar, mtime=0)
    config = json.dumps(
        {
            "architecture": arch,
            "os": "linux",
            "rootfs": {"type": "layers", "diff_ids": [digest(tar)]},
        }
    ).encode()
    manifest = json.dumps(
        {
            "schemaVersion": 2,
            "mediaType": MANIFEST,
            "config": descriptor(CONFIG, config),
            "layers": [descriptor(LAYER, layer)],
        }
    ).encode()
    responses = {
        "/v2/": ("application/json", b"{}"),
        f"/v2/{REPOSITORY}/manifests/test": (MANIFEST, manifest),
        f"/v2/{REPOSITORY}/blobs/{digest(config)}": (CONFIG, config),
        f"/v2/{REPOSITORY}/blobs/{digest(layer)}": (LAYER, layer),
    }

    class RegistryHandler(BaseHTTPRequestHandler):
        def do_GET(self):
            response = responses.get(self.path)
            if response is None:
                self.send_error(404)
                return
            media_type, data = response
            self.send_response(200)
            self.send_header("Content-Type", media_type)
            self.send_header("Docker-Content-Digest", digest(data))
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    with tempfile.TemporaryDirectory(prefix="arca-native-pull-") as directory:
        with ThreadingHTTPServer(("127.0.0.1", 0), RegistryHandler) as registry:
            thread = Thread(target=registry.serve_forever)
            thread.start()
            try:
                root = Path(directory)
                docker = root / ".docker"
                docker.mkdir()
                (docker / "config.json").write_text(
                    '{"credsStore":"desktop"}', encoding="utf-8"
                )
                env = {
                    "PATH": "",
                    "HOME": str(root),
                    "XDG_RUNTIME_DIR": str(root / "runtime"),
                    "XDG_DATA_HOME": str(root / "data"),
                    "XDG_STATE_HOME": str(root / "state"),
                }
                repository = f"127.0.0.1:{registry.server_port}/{REPOSITORY}"
                reference = f"{repository}:test"
                command = [binary, "pull", "--plain-http"]
                pulled = subprocess.run(
                    [*command, reference],
                    cwd=root,
                    env=env,
                    timeout=30,
                    check=True,
                    capture_output=True,
                    text=True,
                )
                expected_stdout = f"pulled {reference}\ndigest: {digest(manifest)}\n"
                assert pulled.stdout == expected_stdout, pulled.stdout
                for line in (
                    "Resolving image manifest",
                    f"Resolved manifest {digest(manifest)}",
                    f"Downloading config {digest(config)[:19]}",
                    f"Downloading layer {digest(layer)[:19]}",
                    f"Verified config {digest(config)[:19]}",
                    f"Verified layer {digest(layer)[:19]}",
                    "Importing image into the local store",
                ):
                    assert line in pulled.stderr, pulled.stderr
                assert "\x1b" not in pulled.stderr, pulled.stderr

                terminal = terminal_pull([*command, reference], root, env)
                assert "\x1b[" in terminal, terminal  # Terminal redraws were active.
                for kind, data in (("config", config), ("layer", layer)):
                    assert (
                        terminal.count(f"Verified {kind} {digest(data)[:19]}") == 1
                    ), terminal

                quiet = subprocess.run(
                    [*command, "--quiet", reference],
                    cwd=root,
                    env=env,
                    timeout=30,
                    check=True,
                    capture_output=True,
                    text=True,
                )
                assert quiet.stdout == expected_stdout, quiet.stdout
                assert not quiet.stderr, quiet.stderr

                store = root / "data" / "arca" / "images"
                index_path = store / "index.json"
                index = index_path.read_bytes()
                manifest_descriptor = descriptor(MANIFEST, manifest)
                manifest_descriptor["annotations"] = {REFERENCE_ANNOTATION: reference}
                assert json.loads(index)["manifests"] == [manifest_descriptor]
                for data in (manifest, config, layer):
                    algorithm, encoded = digest(data).split(":")
                    assert (store / "blobs" / algorithm / encoded).read_bytes() == data
                assert not list((store / "ingest").iterdir())

                failed = subprocess.run(
                    [*command, f"{repository}:missing"], cwd=root, env=env, timeout=30
                )
                assert failed.returncode > 0, "pull should reject a missing manifest"
                assert index_path.read_bytes() == index
                assert not list((store / "ingest").iterdir())
            finally:
                registry.shutdown()
                thread.join()

    print("Native registry pull and failure cleanup verified with an empty PATH.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to a built arca executable")
    smoke_test(parser.parse_args().binary.resolve(strict=True))

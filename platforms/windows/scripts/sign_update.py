#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Create the Windows manifest with the project's Ed25519 signing seed."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import zipfile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


def flavor(archive):
    return "-portable" if archive.name.endswith("-portable-win-x64.zip") else ""


def manifest(archive, version, key):
    variant = flavor(archive)
    name = f"MouseBridge-v{version}{variant}-win-x64"
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version) or archive.name != name + ".zip":
        raise ValueError("Invalid update filename or version")
    if archive.stat().st_size > (128 if variant else 32) * 1024 * 1024:
        raise ValueError("Oversized Windows package")
    with zipfile.ZipFile(archive) as package:
        files = [f.replace("\\", "/") for f in package.namelist()]
        if files.count(name + "/MouseBridge.exe") != 1 or any(f.endswith(".dll") for f in files):
            raise ValueError("Expected the single-file Windows application")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    message = f"MouseBridge/win-x64{variant}/v1\n{version}\n{digest}\n".encode("ascii")
    signature = base64.b64encode(key.sign(message)).decode("ascii")
    return json.dumps(dict(Version=version, Sha256=digest, Signature=signature)) + "\n"


if __name__ == "__main__":
    archive = Path(sys.argv[1])
    version = sys.argv[2]
    seed = base64.b64decode(os.environ["SPARKLE_PRIVATE_KEY"].strip(), validate=True)
    key = Ed25519PrivateKey.from_private_bytes(seed)
    public = base64.b64encode(key.public_key().public_bytes_raw()).decode()
    source = Path(__file__).resolve().parents[1] / "MouseBridge" / "WindowsUpdate.cs"
    if f'const string PublicKey = "{public}";' not in source.read_text(encoding="utf-8"):
        raise ValueError("Wrong Windows signing key")
    archive.with_name(f"windows{flavor(archive)}.json").write_text(manifest(archive, version, key), encoding="ascii")

"""Keys and packages for updates.

release.py keys                      -> NREMOTE_PUBLIC, NREMOTE_ACCESS (for the build)
release.py pack <version> <build> <setup.exe> <out>
Reads SIGN_KEY and SITE_PIN from the environment. The signing key never leaves GitHub.
"""
import hashlib, json, os, shutil, sys
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

secret = os.environ.get("SIGN_KEY", "").strip()
if len(secret) < 30:
    sys.exit("SIGN_KEY is missing or shorter than 30 characters")


def derive(what):
    return hashlib.sha256(f"nremote/{what}/1:{secret}".encode()).digest()


key = Ed25519PrivateKey.from_private_bytes(derive("sign"))
access = derive("access").hex()


def manifest(version, build, data):
    h = hashlib.sha256(data).hexdigest()
    text = f"nremote-update/1\n{version}\n{build}\n{len(data)}\n{h}"
    return {"version": version, "build": int(build), "size": len(data), "sha256": h, "sig": key.sign(text.encode()).hex()}


if sys.argv[1] == "keys":
    print("NREMOTE_PUBLIC=" + key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex())
    print("NREMOTE_ACCESS=" + access)
elif sys.argv[1] == "pack":
    import bcrypt
    version, build, setup, out = sys.argv[2:6]
    pin = "".join(c for c in os.environ.get("SITE_PIN", "") if c.isdigit())
    if not 10 <= len(pin) <= 15:
        sys.exit("SITE_PIN must have 10 to 15 digits")
    data = open(setup, "rb").read()
    shutil.copytree(os.path.join(os.path.dirname(__file__), "..", "site"), out, dirs_exist_ok=True)
    name = f"Nremote-{version}-{derive('file' + version).hex()[:16]}.bin"
    os.makedirs(f"{out}/private", exist_ok=True)
    open(f"{out}/private/{name}", "wb").write(data)
    m = manifest(version, build, data)
    open(f"{out}/private/version.json", "w").write(json.dumps(m))
    h = bcrypt.hashpw(pin.encode(), bcrypt.gensalt(12, prefix=b"2b")).decode().replace("$2b$", "$2y$", 1)
    open(f"{out}/private/config.php", "w").write(
        "<?php return " + "['pin' => '%s', 'access' => '%s', 'file' => '%s', 'version' => '%s'];\n" % (h, hashlib.sha256(access.encode()).hexdigest(), name, version))
    print(json.dumps(m, indent=1))
elif sys.argv[1] == "sign":  # for the check: version, build, file -> manifest
    print(json.dumps(manifest(sys.argv[2], sys.argv[3], open(sys.argv[4], "rb").read())))

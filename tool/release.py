"""Keys and packages for updates.

release.py keys                      -> NREMOTE_PUBLIC, NREMOTE_ACCESS (for the build)
release.py pack <version> <build> <setup.exe> <phone.apk> <out>
release.py apk <folder>              -> key.pk8 and cert.pem for signing the phone app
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


def manifest(version, build, data, kind="update"):
    h = hashlib.sha256(data).hexdigest()
    text = f"nremote-{kind}/1\n{version}\n{build}\n{len(data)}\n{h}"
    return {"version": version, "build": int(build), "size": len(data), "sha256": h, "sig": key.sign(text.encode()).hex()}


def apk_key(out):
    """The phone only takes updates signed by the same key and certificate, so both
    come out the same every time from SIGN_KEY."""
    import datetime
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    seed, n = derive("apk"), 0

    def stream(size):
        nonlocal n
        b = b""
        while len(b) < size:
            b += hashlib.sha256(seed + n.to_bytes(8, "big")).digest()
            n += 1
        return int.from_bytes(b[:size], "big")

    def prime():
        while True:
            p = stream(192) | (3 << 1534) | 1
            if any(p % s == 0 for s in (3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37)) or p % 65537 == 1:
                continue
            d, r = p - 1, 0
            while d % 2 == 0:
                d, r = d // 2, r + 1
            for _ in range(40):
                x = pow(stream(191) + 2, d, p)
                if x in (1, p - 1):
                    continue
                for _ in range(r - 1):
                    x = x * x % p
                    if x == p - 1:
                        break
                else:
                    break
            else:
                return p

    p, q = sorted((prime(), prime()), reverse=True)
    e, d = 65537, pow(65537, -1, (p - 1) * (q - 1))
    k = rsa.RSAPrivateNumbers(p, q, d, d % (p - 1), d % (q - 1), pow(q, -1, p), rsa.RSAPublicNumbers(e, p * q)).private_key()
    who = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "Nremote"), x509.NameAttribute(x509.NameOID.ORGANIZATION_NAME, "norAz")])
    c = (x509.CertificateBuilder().subject_name(who).issuer_name(who).public_key(k.public_key()).serial_number(2026)
         .not_valid_before(datetime.datetime(2026, 1, 1)).not_valid_after(datetime.datetime(2126, 1, 1)).sign(k, hashes.SHA256()))
    os.makedirs(out, exist_ok=True)
    open(f"{out}/key.pk8", "wb").write(k.private_bytes(Encoding.DER, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    open(f"{out}/cert.pem", "wb").write(c.public_bytes(Encoding.PEM))
    print(c.fingerprint(hashes.SHA256()).hex())


if sys.argv[1] == "keys":
    print("NREMOTE_PUBLIC=" + key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex())
    print("NREMOTE_ACCESS=" + access)
elif sys.argv[1] == "pack":
    import bcrypt
    version, build, setup, apk, out = sys.argv[2:7]
    pin = "".join(c for c in os.environ.get("SITE_PIN", "") if c.isdigit())
    if not 10 <= len(pin) <= 15:
        sys.exit("SITE_PIN must have 10 to 15 digits")
    data = open(setup, "rb").read()
    shutil.copytree(os.path.join(os.path.dirname(__file__), "..", "site"), out, dirs_exist_ok=True)
    name = f"Nremote-{version}-{derive('file' + version).hex()[:16]}.bin"
    os.makedirs(f"{out}/private", exist_ok=True)
    open(f"{out}/private/{name}", "wb").write(data)
    phone = open(apk, "rb").read()
    aname = f"Nremote-{version}-{derive('apk' + version).hex()[:16]}.bin"
    open(f"{out}/private/{aname}", "wb").write(phone)
    open(f"{out}/private/phone.json", "w").write(json.dumps(manifest(version, build, phone, "phone")))
    m = manifest(version, build, data)
    open(f"{out}/private/version.json", "w").write(json.dumps(m))
    h = bcrypt.hashpw(pin.encode(), bcrypt.gensalt(12, prefix=b"2b")).decode().replace("$2b$", "$2y$", 1)
    open(f"{out}/private/config.php", "w").write(
        "<?php return " + "['pin' => '%s', 'access' => '%s', 'file' => '%s', 'apk' => '%s', 'version' => '%s'];\n" % (h, hashlib.sha256(access.encode()).hexdigest(), name, aname, version))
    print(json.dumps(m, indent=1))
elif sys.argv[1] == "apk":
    apk_key(sys.argv[2])
elif sys.argv[1] == "sign":  # for the check: version, build, file -> manifest
    print(json.dumps(manifest(sys.argv[2], sys.argv[3], open(sys.argv[4], "rb").read(), *sys.argv[5:6])))

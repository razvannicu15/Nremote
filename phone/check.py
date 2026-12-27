"""The whole way on a virtual phone, with two real "PCs" (the same program, on this computer)."""
import hashlib, json, os, re, subprocess, sys, time

apk, exe = sys.argv[1], os.path.abspath(sys.argv[2])
SHOTS = os.path.join(os.path.dirname(__file__), "shots")
os.makedirs(SHOTS, exist_ok=True)
PKG = "ro.noraz.nremote"
n = 0


def sh(*a, **k):
    return subprocess.run(a, capture_output=True, text=True, timeout=k.pop("timeout", 120), **k)


def adb(*a, **k):
    r = sh("adb", *a, **k)
    return (r.stdout + r.stderr).strip()


def shell(c, **k):
    return adb("shell", c, **k)


def shot(name):
    global n
    n += 1
    with open(f"{SHOTS}/{n:02}-{name}.png", "wb") as f:
        f.write(subprocess.run(["adb", "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout)


def screen():
    """[(text, x, y, enabled, selected)]"""
    for _ in range(6):
        shell("rm -f /sdcard/ui.xml; uiautomator dump /sdcard/ui.xml")
        x = adb("exec-out", "cat", "/sdcard/ui.xml")
        if "<hierarchy" in x:
            break
        time.sleep(1)
    out = []
    for m in re.finditer(r"<node [^>]*>", x):
        a = dict(re.findall(r'([\w-]+)="([^"]*)"', m[0]))
        b = [int(v) for v in re.findall(r"-?\d+", a.get("bounds", ""))]
        if len(b) != 4:
            continue
        for t in {a.get("text", ""), a.get("content-desc", "")} - {""}:
            t = t.replace("&#10;", "\n").replace("&amp;", "&")
            out.append((t, (b[0] + b[2]) // 2, (b[1] + b[3]) // 2, a.get("enabled"), a.get("selected")))
    return out


def find(t, nodes=None, part=False):
    return [v for v in (nodes if nodes is not None else screen()) if (t in v[0] if part else v[0] == t)]


def until(what, f, sec=60):
    t0 = time.time()
    last = None
    while time.time() - t0 < sec:
        try:
            r = f()
            if r:
                print(f"OK  {what} ({time.time() - t0:.0f} s)", flush=True)
                return r
        except Exception as e:
            last = e
        time.sleep(0.7)
    raise SystemExit(f"FAILED: {what} {last or ''}\non screen: {[v[0] for v in screen()]}")


def tap(t, i=0, sec=30, part=False):
    v = until(f"tap {t}", lambda: (lambda f: f if len(f) > abs(i) - (i < 0) else None)(find(t, part=part)), sec)[i]
    shell(f"input tap {v[1]} {v[2]}")
    time.sleep(0.8)


def ctl(pc, **op):
    r = sh(exe, "ctl", *pc, json.dumps(op))
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    return json.loads(r.stdout)


def pc(name, port):
    d = f"/tmp/{name}"
    p = subprocess.Popen([exe, "node", d, str(port)], env={**os.environ, "NREMOTE_NAME": name}, stdout=open(f"{SHOTS}/{name}.txt", "w"), stderr=subprocess.STDOUT)
    return (d, str(port)), p


def asks():
    # Android hides the rest of its sheet from programs like this one.
    return find("Tap to cancel authentication") or find("Enter your PIN", part=True)


def pin():
    """Android's own sheet: the fingerprint, or the PIN of the phone."""
    time.sleep(2)
    if find("Touch to unlock") or find("Atinge ca să deblochezi"):
        print("asked by hand:", adb("logcat", "-d", "-s", "Nremote")[-300:])
        v = (find("Unlock") or find("Deblochează"))[0]
        shell(f"input tap {v[1]} {v[2]}")
    until("the phone asks for its PIN", asks, 30)
    shot("android-cere")
    time.sleep(1.5)
    shell("input text 1234")
    shell("input keyevent 66")
    until("the PIN is accepted", lambda: not asks(), 15)


def sha(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def far_sha(path):
    return shell(f"sha256sum '{path}'", timeout=200).split(" ")[0]


try:
    a, pa = pc("AIO-GARAJ", 47900)
    b, pb = pc("LIVING", 47901)
    # Folders of "the PC", first in its list.
    sh("sudo", "sh", "-c", "mkdir -p /0nremote/Proiecte /0nremote/Gol && chmod -R 777 /0nremote")
    os.makedirs("/0nremote/Proiecte/Desene/2026")
    open("/0nremote/Proiecte/Desene/2026/schiță.txt", "w").write("ăâîșț")
    open("/0nremote/Proiecte/Lista piese.xlsx", "wb").write(os.urandom(38_000))
    open("/0nremote/Proiecte/Backup.zip", "wb").write(os.urandom(150_000_000))
    open("/tmp/IMG_2041.jpg", "wb").write(os.urandom(3_400_000))
    shell("settings put global hide_error_dialogs 1")
    until("the virtual phone has settled", lambda: not find("isn't responding", part=True) or (tap("Wait", sec=5) and False), 120)
    print(adb("install", "-r", apk, timeout=300))
    shell("settings put system screen_off_timeout 1800000; settings put global device_name 'Telefonul meu'")
    adb("push", "/tmp/IMG_2041.jpg", "/sdcard/Download/IMG_2041.jpg")

    # Without a lock on the phone it doesn't go on.
    shell(f"am start -W -n {PKG}/.MainActivity")
    until("asks for a screen lock first", lambda: find("Set a screen lock", part=True))
    shot("fara-blocaj")
    print(shell("locksettings set-pin 1234"))
    shell("input keyevent 3"); time.sleep(3)
    shell(f"am start -W -n {PKG}/.MainActivity")
    pin()
    until("first screen, in English", lambda: find("This phone's code"))
    tap("Settings"); tap("Română"); shot("setari")
    shell("input keyevent 4")
    v = until("shows its code", lambda: re.search(r"\b[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}\b", "\n".join(x[0] for x in screen())))
    shot("prima-pornire")
    print("state file on the phone readable by others:", shell(f"cat /data/data/{PKG}/no_backup/own/state.json")[:80])

    # Typed on a PC, as the user does.
    who = until("a PC finds the phone by its code", lambda: ctl(a, op="peek", code=v[0]), 90)
    if who != "Telefonul meu":
        raise SystemExit(f"FAILED: name {who}")
    ctl(a, op="add", code=v[0])
    until("the PC is in the list, on", lambda: find("AIO-GARAJ") and find("Pornit"))
    p = until("the PC knows it is a phone", lambda: [x for x in ctl(a, op="view")["peers"] if x["phone"] and x["status"] == "on"])[0]
    # The other PC, added from the phone.
    code = until("second PC shows a code", lambda: ctl(b, op="view")["code"])
    tap("Adaugă PC"); tap("Cod"); shell(f"input text {code}")
    shell("input keyevent 4"); time.sleep(1)
    shot("adauga"); tap("Caută")
    until("finds it", lambda: find("LIVING"), 60); shot("adauga-gasit"); tap("Adaugă")
    until("both PCs on", lambda: len(find("Pornit")) == 2)
    until("the PCs know each other too", lambda: len([x for x in ctl(b, op="view")["peers"] if x["status"] == "on"]) == 2)
    shot("lista")

    # Nobody goes into the phone.
    try:
        ctl(a, op="open", id=p["id"])
        raise SystemExit("FAILED: a PC could open the phone")
    except RuntimeError as e:
        print("OK  a PC can't open the phone:", e)

    # Two panels.
    tap("Fișiere")
    until("asks for access to files", lambda: find("Permite")); shot("permite")
    tap("Permite"); time.sleep(1.5); shot("permisiune-android")
    shell(f"appops set {PKG} MANAGE_EXTERNAL_STORAGE allow"); shell("input keyevent 4")
    until("phone's folders", lambda: find("Download"))
    tap("/"); tap("0nremote"); tap("Proiecte"); tap("Download")
    until("both panels", lambda: find("Backup.zip") and find("IMG_2041.jpg")); shot("fisiere")

    # Phone -> PC.
    tap("Selectează IMG_2041.jpg"); shot("ales"); tap("Copiază"); time.sleep(2)
    if find("Allow"):
        shot("notificari"); tap("Allow")
    until("picture on the PC, identical", lambda: os.path.exists("/0nremote/Proiecte/IMG_2041.jpg") and sha("/0nremote/Proiecte/IMG_2041.jpg") == sha("/tmp/IMG_2041.jpg"))
    until("shown there too", lambda: len(find("IMG_2041.jpg")) == 2)
    if any(f.endswith("part") for f in os.listdir("/0nremote/Proiecte")):
        raise SystemExit("FAILED: leftovers")
    # PC -> phone, with the app left in the background and the screen off.
    tap("Selectează Desene"); tap("Selectează Backup.zip"); tap("Copiază"); time.sleep(1.2); shot("se-copiaza")
    shell("input keyevent 3"); shell("input keyevent 26")
    want = sha("/0nremote/Proiecte/Backup.zip")
    until("150 MB on the phone with the screen off, identical", lambda: far_sha("/sdcard/Download/Backup.zip") == want, 240)
    if shell("cat /sdcard/Download/Desene/2026/*") != "ăâîșț":
        raise SystemExit("FAILED: folder")
    print("OK  folder with diacritics")
    shell("input keyevent 224"); shell("wm dismiss-keyguard"); time.sleep(1); shell("input text 1234"); shell("input keyevent 66"); time.sleep(1.5)
    shell(f"am start -W -n {PKG}/.MainActivity"); time.sleep(2)
    if asks():
        pin()
    until("back in the files", lambda: find("Fișiere") or find("AIO-GARAJ"))
    if not find("Copiază"):
        tap("Fișiere"); 
    until("last folders remembered", lambda: len(find("Backup.zip")) == 2)

    # New, rename, delete.
    tap("Nou"); shell("input text Test"); tap("Salvează")
    until("new folder on the PC or phone", lambda: find("Test"))
    tap("Selectează Test"); tap("Redenumește"); shot("redenumeste"); shell("input text Altul"); tap("Salvează")
    until("renamed", lambda: find("Altul") and not find("Test"))
    tap("Selectează Altul"); tap("Șterge"); shot("sterge"); tap("Șterge", -1)
    until("deleted", lambda: not find("Altul"))
    # The same name with other content.
    open("/0nremote/Proiecte/IMG_2041.jpg", "wb").write(b"alta")
    tap("Telefon"); tap("Selectează IMG_2041.jpg", -1); tap("Copiază")
    until("asks before replacing", lambda: find("Un fișier există deja")); shot("exista"); tap("Înlocuiește")
    until("replaced", lambda: sha("/0nremote/Proiecte/IMG_2041.jpg") == sha("/tmp/IMG_2041.jpg"))
    # On its side.
    shell("settings put system accelerometer_rotation 0; settings put system user_rotation 1"); time.sleep(2.5); shot("culcat")
    shell("settings put system user_rotation 0"); time.sleep(2)

    # A PC that goes silent.
    pb.kill()
    tap("Înapoi")
    until("LIVING is gone from the network", lambda: find("Fără legătură") and find("Pornește"), 60); shot("fara-legatura")
    tap("Pornește"); until("wakes", lambda: find("Se trezește..."), 10); shot("se-trezeste")
    b, pb = pc("LIVING", 47901)
    until("back by itself", lambda: len(find("Pornit")) == 2, 60)
    tap("Setări"); tap("Întunecată"); shell("input keyevent 4"); time.sleep(1); shot("lista-intunecata")
    tap("Fișiere"); time.sleep(2.5); shot("fisiere-intunecate"); shell("input keyevent 3")

    # Locks itself after a minute.
    time.sleep(64)
    until("the PCs see the phone leave", lambda: [x for x in ctl(a, op="view")["peers"] if x["phone"] and x["status"] != "on"], 40)
    shell(f"am start -W -n {PKG}/.MainActivity"); time.sleep(1.5); shot("blocat")
    pin(); until("open again", lambda: find("AIO-GARAJ")); 
    # Fingerprint off: no more questions. Both ways ask for it.
    tap("Înapoi", sec=5) if find("Înapoi") else None
    # A lost laptop, removed from the phone.
    tap("Opțiuni LIVING"); shot("optiuni"); tap("Elimină"); shot("elimina"); tap("Elimină", -1)
    until("removed everywhere", lambda: not find("LIVING") and ctl(b, op="view")["code"] and not [x for x in ctl(a, op="view")["peers"] if x["name"] == "LIVING"])
    # A lost phone, removed from a PC.
    ctl(a, op="remove", id=p["id"])
    until("the removed phone starts over with a code", lambda: find("Codul acestui telefon")); shot("telefon-eliminat")
    crash = adb("logcat", "-d", "-b", "crash")
    if PKG in crash:
        raise SystemExit("FAILED: crash\n" + crash[-3000:])
    print("OK  everything")
finally:
    try:
        shot("sfarsit")
        open(f"{SHOTS}/log.txt", "w").write("\n".join(x for x in adb("logcat", "-d", "-v", "time").splitlines() if re.search("noraz|Nremote|Biometric|AndroidRuntime|Keystore|Auth", x)))
        print(adb("logcat", "-d", "-v", "time", "-s", "AndroidRuntime:E")[-2500:])
    except Exception as e:
        print(e)

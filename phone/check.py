"""The whole way on a virtual phone, with two real "PCs" (the same program, on this computer)."""
import hashlib, json, os, re, subprocess, sys, time

BUILDS, exe = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
apk = f"{BUILDS}/test0.apk"
SHOTS = os.path.join(os.path.dirname(__file__), "shots", "android10" if os.environ.get("OLD") else "")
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
            out.append((t, (b[0] + b[2]) // 2, (b[1] + b[3]) // 2, a.get("enabled"), a.get("selected"), b[3] - b[1]))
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


def bar():
    """The desktop's bar, opened; it closes by itself at first."""
    def f():
        for v in find("Bara") + find("Bar"):
            shell(f"input tap {v[1]} {v[2]}"); time.sleep(.8)
        return find("Închide") or find("Close")
    until("the bar is open", f, 20)


def whole(*names):
    """Names and labels on one line, at this phone's text size."""
    v = screen()
    for t in names:
        # The lowest one: a switch or a button may carry the same name.
        for x in sorted(find(t, v), key=lambda x: x[5])[:1]:
            if x[5] > 100:
                shot("rupt")
                raise SystemExit(f"FAILED: {t} is broken over several lines ({x[5]} px)")
    print("OK  one line each:", ", ".join(names), flush=True)


def fonts(name):
    for f in ("2.0", "1.0"):
        shell(f"settings put system font_scale {f}"); time.sleep(2.5); shot(f"{name}-text-{f}")
    shell("settings put system font_scale 1.3"); time.sleep(2)


def site():
    """What noraz.ro does for the app: get.php?f=phone and f=apk."""
    import http.server, threading

    class H(http.server.BaseHTTPRequestHandler):
        version = 1

        def do_GET(self):
            what = {"phone": f"test{H.version}.json", "apk": f"test{H.version}.apk"}.get(self.path.split("f=")[-1])
            ok = what and self.headers.get("X-Nremote")
            b = open(f"{BUILDS}/{what}", "rb").read() if ok else b""
            self.send_response(200 if ok else 404); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)

        def log_message(self, *_):
            pass

    threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", 8099), H).serve_forever, daemon=True).start()
    adb("reverse", "tcp:8099", "tcp:8099")
    return H


def installed():
    d = shell(f"dumpsys package {PKG}")
    return int(re.search(r"versionCode=(\d+)", d)[1]), (re.search(r"installerPackageName=(\S+)", d) or [0, "-"])[1]


def ctl(pc, **op):
    r = sh(exe, "ctl", *pc, json.dumps(op))
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    return json.loads(r.stdout)


def pc(name, port):
    d = f"/tmp/{name}"
    p = subprocess.Popen([exe, "node", d, str(port)], env={**os.environ, "NREMOTE_NAME": name}, stdout=open(f"{SHOTS}/{name}.txt", "w"), stderr=subprocess.STDOUT)
    return (d, str(port)), p


def engine():
    """The same desktop engine as on the PCs, behind the first of them."""
    word = json.load(open("/tmp/ASUS-RAZVAN/state.json"))["password"]
    subprocess.Popen([os.path.join(os.path.dirname(os.path.abspath(__file__)), "../tool/engine-here.sh"), word, "3200x1080", "doua"], stdout=open(f"{SHOTS}/engine.txt", "w"), stderr=subprocess.STDOUT, start_new_session=True)

    def up():
        import socket
        with socket.create_connection(("127.0.0.1", 21118), 2) as s:
            return s.recv(20)
    until("the engine answers", up, 60)


def android10():
    """On the oldest Android it runs on: another way to ask for the PIN and for the files."""
    def pin10():
        until("Android 10 asks for the PIN", lambda: find("PIN", part=True) and not find("ASUS-RAZVAN"), 30); time.sleep(1); shot("cere-pin")
        shell("input text 1234"); shell("input keyevent 66"); time.sleep(2)
    # What the first check left running.
    for p in ("Nremote", "rustdesk", "xterm", "openbox", "Xvfb"):
        sh("pkill", "-9", "-x", p)
    sh("rm", "-rf", "/tmp/ASUS-RAZVAN", "/tmp/.X7-lock"); time.sleep(2)
    a, _ = pc("ASUS-RAZVAN", 47900)
    sh("sudo", "sh", "-c", "mkdir -p /0nremote/zece && chmod -R 777 /0nremote"); open("/0nremote/zece/doc.txt", "w").write("zece")
    until("settled", lambda: shell("getprop sys.boot_completed") == "1")
    print(adb("install", "-r", apk, timeout=300))
    shell("settings put secure immersive_mode_confirmations confirmed")
    shell("settings put global device_name 'Tableta mea'; settings put system screen_off_timeout 1800000; wm size 1920x1200; wm density 240"); time.sleep(3)
    shell(f"am start -W -n {PKG}/.MainActivity")
    until("asks for a screen lock first", lambda: find("Set a screen lock", part=True)); shot("fara-blocaj")
    print(shell("locksettings set-pin 1234")); shell("input keyevent 3"); time.sleep(2)
    shell(f"am start -W -n {PKG}/.MainActivity"); pin10()
    v = until("shows its code", lambda: re.search(r"\b[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}\b", "\n".join(x[0] for x in screen()))); shot("cod")
    until("a PC finds the tablet by its code", lambda: ctl(a, op="peek", code=v[0]), 90); ctl(a, op="add", code=v[0])
    until("the PC is in the list, on", lambda: find("ASUS-RAZVAN") and find("On")); shot("lista")
    engine()
    tap("Connect ASUS-RAZVAN"); until("the desktop opens", lambda: find("How to use it"), 60); tap("OK"); time.sleep(3); shot("desktop")
    k = 1; top = (1200 - 1080) / 2
    until("the picture is there", lambda: bright(600, int(500 + top)), 30)
    shell(f"input tap 600 {int(500 + top)}"); time.sleep(.8)
    shell("input text 'echo%szece>/tmp/desk10'"); shell("input keyevent 66")
    until("typed on the PC", lambda: open("/tmp/desk10").read() == "zece\n", 15)
    time.sleep(1); tap("Keyboard"); time.sleep(2.5); shot("desktop-tastatura"); tap("Ctrl"); tap("Ctrl"); tap("Ctrl"); tap("Keyboard"); time.sleep(1)
    bar()
    shot("bara"); tap("Files"); until("asks for access to files", lambda: find("Allow")); tap("Allow"); time.sleep(1.5); shot("permisiune")
    tap("Allow", sec=10); until("the tablet's folders", lambda: find("Download"))
    tap("/"); tap("0nremote"); tap("zece"); tap("Download"); tap("Select doc.txt"); tap("Copy")
    until("copied to the tablet", lambda: shell("cat /sdcard/Download/doc.txt") == "zece"); time.sleep(1); shot("fisiere")
    # Closed and opened again: the PIN each time, and not twice.
    shell(f"am force-stop {PKG}"); shell(f"am start -W -n {PKG}/.MainActivity"); pin10()
    until("the same tablet after the PIN", lambda: find("ASUS-RAZVAN") and find("On"))
    crash = adb("logcat", "-d", "-b", "crash")
    if PKG in crash:
        raise SystemExit("FAILED: crash\n" + crash[-3000:])
    print("OK  Android 10")


def bright(x, y):
    """Something white at this point of the screen: the terminal."""
    raw = subprocess.run(["adb", "exec-out", "screencap"], capture_output=True, timeout=60).stdout
    w = int.from_bytes(raw[:4], "little")
    i = 16 + (y * w + x) * 4
    return min(raw[i:i + 3]) > 200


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
    if os.environ.get("OLD"):
        android10()
        raise SystemExit
    a, pa = pc("ASUS-RAZVAN", 47900)
    b, pb = pc("PC DORMITOR", 47901)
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
    # Android's own word about full screens, once per phone.
    shell("settings put secure immersive_mode_confirmations confirmed")
    shell("settings put system screen_off_timeout 1800000; settings put global device_name 'Telefonul meu'")
    # A short list, so nothing has to be scrolled.
    shell("cd /sdcard && rmdir Alarms Audiobooks Documents Movies Music Notifications Podcasts Recordings Ringtones")
    adb("push", "/tmp/IMG_2041.jpg", "/sdcard/Download/IMG_2041.jpg")

    # As on the user's phone: narrower, and with larger text.
    shell("wm size 1080x2340; wm density 480; settings put system font_scale 1.3"); time.sleep(3)

    # Without a lock on the phone it doesn't go on.
    shell(f"am start -W -n {PKG}/.MainActivity")
    until("asks for a screen lock first", lambda: find("Set a screen lock", part=True))
    shot("fara-blocaj")
    print(shell("locksettings set-pin 1234"))
    shell("input keyevent 3"); time.sleep(3)
    shell(f"am start -W -n {PKG}/.MainActivity")
    pin()
    until("first screen, in English", lambda: find("This device's code"))
    tap("Settings"); tap("Română"); time.sleep(1); shot("setari"); whole("Limbă", "Temă", "Cere amprenta"); fonts("setari")
    shell("input keyevent 4")
    v = until("shows its code", lambda: re.search(r"\b[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}\b", "\n".join(x[0] for x in screen())))
    shot("prima-pornire")
    print("state file on the phone readable by others:", shell(f"cat /data/data/{PKG}/no_backup/own/state.json")[:80])

    # Typed on a PC, as the user does.
    who = until("a PC finds the phone by its code", lambda: ctl(a, op="peek", code=v[0]), 90)
    if who != "Telefonul meu":
        raise SystemExit(f"FAILED: name {who}")
    ctl(a, op="add", code=v[0])
    until("the PC is in the list, on", lambda: find("ASUS-RAZVAN") and find("Pornit"))
    p = until("the PC knows it is a phone", lambda: [x for x in ctl(a, op="view")["peers"] if x["phone"] and x["status"] == "on"])[0]
    # The other PC, added from the phone.
    code = until("second PC shows a code", lambda: ctl(b, op="view")["code"])
    tap("Adaugă PC"); tap("Cod"); shell(f"input text {code}")
    shell("input keyevent 4"); time.sleep(1)
    shot("adauga"); tap("Caută")
    until("finds it", lambda: find("PC DORMITOR"), 60); shot("adauga-gasit"); tap("Adaugă")
    until("both PCs on", lambda: len(find("Pornit")) == 2)
    until("the PCs know each other too", lambda: len([x for x in ctl(b, op="view")["peers"] if x["status"] == "on"]) == 2)
    shot("lista"); whole("ASUS-RAZVAN", "PC DORMITOR", "Pornit"); fonts("lista")

    # Nobody goes into the phone.
    try:
        ctl(a, op="open", id=p["id"])
        raise SystemExit("FAILED: a PC could open the phone")
    except RuntimeError as e:
        print("OK  a PC can't open the phone:", e)

    # The PC's desktop, with the real engine: two screens and a terminal.
    engine()
    tap("Conectare ASUS-RAZVAN")
    until("the desktop opens, with a word about its use", lambda: find("Cum se folosește"), 60); time.sleep(1.5); shot("desktop-ajutor")
    tap("OK"); time.sleep(1); shot("desktop")
    bar()
    until("the bar has both screens", lambda: find("Ecranul 1") and find("Toate ecranele"))
    w, h = 1080, 2340
    k = w / 1920; top = (h - 1080 * k) / 2
    at = lambda x, y: f"{int(x * k)} {int(top + y * k)}"
    until("the picture is there", lambda: bright(int(600 * k), int(top + 500 * k)), 30)
    shell(f"input tap {at(600, 500)}"); time.sleep(.8)
    shell("input text 'echo%ssalut>/tmp/desk1'"); shell("input keyevent 66")
    until("typed on the PC", lambda: open("/tmp/desk1").read() == "salut\n", 15); time.sleep(1); shot("desktop-scris")
    until("the bar is out of the way", lambda: find("Bara") and not find("Închide"))
    tap("Tastatură"); time.sleep(2.5); shot("desktop-tastatura")
    # Ctrl for one key: Ctrl+U clears the line; then the last command again.
    shell("input text gresit"); tap("Ctrl"); shell("input text u"); time.sleep(.5); os.remove("/tmp/desk1")
    tap("Sus"); shell("input keyevent 66"); until("special keys work", lambda: open("/tmp/desk1").read() == "salut\n", 15)
    tap("Shift"); tap("Shift"); time.sleep(.5); shot("desktop-shift"); tap("Shift")
    tap("Tastatură"); time.sleep(1.5)
    bar(); tap("Toate ecranele"); time.sleep(3); shot("desktop-toate"); bar()
    tap("Meniu"); time.sleep(1); shot("desktop-meniu"); tap("Imagine clară")
    bar()
    tap("Ecranul 1"); time.sleep(2); bar()
    tap("Mouse"); time.sleep(1); shell("input swipe 500 1700 700 1500 300"); time.sleep(1); shot("desktop-mouse")
    bar()
    tap("Mouse")
    # A tablet on its side, then a phone that is unfolded, then folded again.
    shell("wm size 2560x1600; wm density 320; settings put system font_scale 1.0"); time.sleep(5); shot("tableta")
    tap("Tastatură"); time.sleep(2.5); shot("tableta-tastatura"); tap("Tastatură"); time.sleep(1)
    shell("wm size 1968x2184; wm density 400"); time.sleep(5); shot("fold-deschis")
    k = 1968 / 1920; top = (2184 - 1080 * k) / 2
    os.remove("/tmp/desk1"); shell(f"input tap {at(600, 500)}"); time.sleep(.6); shell("input text 'echo%siar>/tmp/desk1'"); shell("input keyevent 66")
    until("still the same desktop when unfolded", lambda: open("/tmp/desk1").read() == "iar\n", 15)
    shell("input swipe 500 1100 1500 1100 600"); time.sleep(1); shot("fold-selectat")
    bar()
    tap("Închide"); until("back in the list", lambda: find("ASUS-RAZVAN")); time.sleep(1); shot("fold-lista")
    tap("Adaugă PC"); time.sleep(1.5); shot("fold-adauga"); shell("input keyevent 111"); time.sleep(.5)
    tap("Înapoi") if find("Înapoi") else None
    tap("Setări"); time.sleep(1.5); shot("fold-setari"); tap("Înapoi")
    shell("wm size 1080x2340; wm density 480; settings put system font_scale 1.3"); time.sleep(4)

    # That PC asks first: the PIN instead of its yes.
    ctl(a, op="asks", on=True); ctl(a, op="setpin", new="271828")
    tap("Conectare ASUS-RAZVAN"); tap("Scrie PIN-ul", sec=20); time.sleep(1); shell("input text 111111"); tap("OK")
    until("a wrong PIN is refused", lambda: find("PIN greșit.")); shot("pin"); shell("input text 271828"); time.sleep(.5); tap("OK")
    until("the right PIN opens the desktop", lambda: find("Desktop") and (find("Bara") or find("Închide")) and not find("Renunță"), 30); time.sleep(1); shot("dupa-pin")
    bar(); tap("Închide"); until("back in the list again", lambda: find("ASUS-RAZVAN"))
    # Always: no question at all.
    ctl(a, op="setpin", pin="271828", new=""); ctl(a, op="always", id=p["id"], on=True); ctl(a, op="asks", on=False); ctl(a, op="asks", on=True)
    tap("Conectare ASUS-RAZVAN"); until("the phone marked with always gets in at once", lambda: find("Bara") or find("Închide"), 15)
    bar(); tap("Închide"); ctl(a, op="asks", on=False)

    # Two panels.
    tap("Fișiere ASUS-RAZVAN")
    until("asks for access to files", lambda: find("Permite")); shot("permite")
    tap("Permite"); time.sleep(1.5); shot("permisiune-android")
    shell(f"appops set {PKG} MANAGE_EXTERNAL_STORAGE allow"); shell("input keyevent 4")
    until("phone's folders", lambda: find("Download"))
    tap("/"); tap("0nremote"); tap("Proiecte"); tap("Download")
    until("both panels", lambda: find("Backup.zip") and find("IMG_2041.jpg")); shot("fisiere"); whole("ASUS-RAZVAN", "Copiază", "Mută", "Redenumește", "Nou", "Șterge"); fonts("fisiere")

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
    until("back in the files", lambda: find("ASUS-RAZVAN"))
    if not find("Copiază"):
        tap("Fișiere ASUS-RAZVAN")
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
    until("PC DORMITOR is gone from the network", lambda: find("Fără legătură") and find("Pornește PC DORMITOR"), 60); shot("fara-legatura"); whole("Fără legătură", "PC DORMITOR")
    tap("Pornește PC DORMITOR"); until("wakes", lambda: find("Se trezește..."), 10); shot("se-trezeste")
    b, pb = pc("PC DORMITOR", 47901)
    until("back by itself", lambda: len(find("Pornit")) == 2, 60)
    tap("Setări"); tap("Întunecată"); shell("input keyevent 4"); time.sleep(1); shot("lista-intunecata")
    # Tapping the row does the same as its button.
    tap("ASUS-RAZVAN"); until("the row opens the desktop", lambda: find("Desktop") and (find("Bara") or find("Închide")), 40); time.sleep(1.5); shot("desktop-intunecat"); shell("input keyevent 3")

    # Locks itself after a minute.
    time.sleep(64)
    until("the PCs see the phone leave", lambda: [x for x in ctl(a, op="view")["peers"] if x["phone"] and x["status"] != "on"], 40)
    shell(f"am start -W -n {PKG}/.MainActivity"); time.sleep(1.5); shot("blocat")
    pin(); until("open again", lambda: find("ASUS-RAZVAN")); 
    # Fingerprint off: no more questions. Both ways ask for it.
    tap("Înapoi", sec=5) if find("Înapoi") else None
    # New versions: a question, and that is all.
    H = site(); v0 = installed()[0]
    tap("Setări"); tap("Caută o versiune nouă")
    until("asks about the new version", lambda: find("Versiune nouă") and find("Mai târziu"), 60); time.sleep(1); shot("versiune-noua")
    tap("Mai târziu"); time.sleep(1); shot("setari-versiune-noua"); tap("Instalează")
    shell(f"appops set {PKG} REQUEST_INSTALL_PACKAGES allow"); tap("Actualizează")
    # Some versions of Android ask once themselves.
    def done():
        for v in find("Update"):
            shell(f"input tap {v[1]} {v[2]}")
        return installed() == (v0 + 1, PKG)
    until("installed, by Nremote", done, 90)
    H.version = 2; time.sleep(6)
    # "Later" holds for a day, whatever the version.
    shell(f"am start -W -n {PKG}/.MainActivity"); pin()
    until("still in the list after the update", lambda: find("ASUS-RAZVAN") and find("Pornit")); time.sleep(4)
    if find("Versiune nouă"):
        raise SystemExit("FAILED: later must wait")
    tap("Setări"); tap("Instalează"); shot("versiune-noua-2"); tap("Actualizează")
    until("the next one needs only our question", lambda: installed() == (v0 + 2, PKG), 90)
    time.sleep(6)
    shell(f"am start -W -n {PKG}/.MainActivity"); pin(); until("open after that too", lambda: find("ASUS-RAZVAN") and len(find("Pornit")) == 2)

    # A lost laptop, removed from the phone.
    tap("Opțiuni PC DORMITOR"); shot("optiuni"); tap("Elimină"); shot("elimina"); tap("Elimină", -1)
    until("removed everywhere", lambda: not find("PC DORMITOR") and ctl(b, op="view")["code"] and not [x for x in ctl(a, op="view")["peers"] if x["name"] == "PC DORMITOR"])
    # A lost phone, removed from a PC.
    ctl(a, op="remove", id=p["id"])
    until("the removed phone starts over with a code", lambda: find("Codul acestui dispozitiv")); shot("telefon-eliminat")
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

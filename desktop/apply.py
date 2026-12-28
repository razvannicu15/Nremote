"""Puts Nremote's bar and look into the engine's window code (RustDesk 1.5.0, the Dart
part only). Every change must find exactly the text it was written for."""
import re, shutil, sys, os

root = sys.argv[1]
here = os.path.dirname(os.path.abspath(__file__))
lib = os.path.join(root, "flutter", "lib")


def edit(name, *subs):
    p = os.path.join(lib, *name.split("/"))
    s = open(p, encoding="utf-8").read()
    for a, b in subs:
        if s.count(a) != 1:
            sys.exit(f"{name}: found {s.count(a)} times: {a[:80]!r}")
        s = s.replace(a, b)
    open(p, "w", encoding="utf-8", newline="\n").write(s)


def cut(name, start, end, new):
    p = os.path.join(lib, *name.split("/"))
    s = open(p, encoding="utf-8").read()
    i = s.index(start)
    j = s.index(end, i)
    open(p, "w", encoding="utf-8", newline="\n").write(s[:i] + new + s[j:])


shutil.copy(os.path.join(here, "nremote_bar.dart"), os.path.join(lib, "desktop", "widgets", "nremote_bar.dart"))

edit("desktop/pages/remote_page.dart",
     ("import '../widgets/remote_toolbar.dart';\n", "import '../widgets/remote_toolbar.dart';\nimport '../widgets/nremote_bar.dart';\n"),
     ("remoteToolbar(BuildContext context) => RemoteToolbar(\n", "remoteToolbar(BuildContext context) => NremoteBar(\n"),
     ("          state: widget.toolbarState,\n          onEnter", "          onEnter"),
     ("          setRemoteState: setState,\n", ""))

# The title bar: the PC's name instead of an address, no menus and no "new connection".
cut("desktop/pages/remote_tab_page.dart", "        tabBuilder: (key, icon, label, themeConf) => Obx(() {", "      ),\n    );\n    final tabWidget",
    "        tabBuilder: (key, icon, label, themeConf) => NremoteTitle(key),\n")
edit("desktop/pages/remote_tab_page.dart",
     ("import 'package:flutter_hbb/desktop/widgets/remote_toolbar.dart';\n", "import 'package:flutter_hbb/desktop/widgets/remote_toolbar.dart';\nimport 'package:flutter_hbb/desktop/widgets/nremote_bar.dart';\n"),
     ("            const AddButton(),\n", ""),
     ("        selectedBorderColor: MyTheme.accent,\n        pageViewBuilder", "        showLogo: false,\n        selectedBorderColor: MyTheme.accent,\n        pageViewBuilder"))
p = os.path.join(lib, "desktop", "pages", "remote_tab_page.dart")
s = open(p, encoding="utf-8").read()
s, n = re.subn(r"(        unselectedIcon: unselectedIcon,\n)", r"\1        closable: false,\n", s)
assert n == 2, n
open(p, "w", encoding="utf-8", newline="\n").write(s)

# Its little window on a PC someone is connected to: ours is the icon near the clock. The
# free engine doesn't listen to its own "allow-hide-cm", so the window is never shown at all.
edit("main.dart",
     ("  final hide = await bind.cmGetConfig(name: \"hide_cm\") == 'true';\n", "  final hide = true;\n"),
     ("showCmWindow({bool isStartup = false}) async {\n", "showCmWindow({bool isStartup = false}) => hideCmWindow(isStartup: isStartup);\n\n// ignore: unused_element\n_theirCmWindow({bool isStartup = false}) async {\n"),
     # Nor its main window.
     ("      windowManager.show();\n      windowManager.focus();\n      // Move registration", "      windowManager.hide();\n      // Move registration"),
     ("    windowManager.setOpacity(1);\n    windowManager.setTitle(getWindowName());\n", "    windowManager.setOpacity(0);\n    windowManager.setTitle(getWindowName());\n"))

edit("common.dart",
     ("    // main window\n    if (stateGlobal.isMinimized) {\n", "    // main window\n    if (isWindows) return;\n    if (stateGlobal.isMinimized) {\n"),
     ("accent = Color(0xFF0071FF)", "accent = Color(0xFF0F56C4)"),
     ("accent50 = Color(0x770071FF)", "accent50 = Color(0x770F56C4)"),
     ("accent80 = Color(0xAA0071FF)", "accent80 = Color(0xAA0F56C4)"),
     ("button = Color(0xFF2C8CFF)", "button = Color(0xFF0F56C4)"))
print("OK")

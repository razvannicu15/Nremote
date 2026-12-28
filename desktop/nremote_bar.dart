// Nremote's own bar over another PC's desktop. It takes the place of the engine's
// toolbar: only what is used, in Nremote's look.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/shared_state.dart';
import 'package:flutter_hbb/common/widgets/dialog.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:get/get.dart';

/// What Nremote left for this window: whose desktop it is, language and colours.
class Nremote {
  final String id, name, exe;
  final bool en, dark, all;

  /// Only in the check on GitHub: what the bar was told goes into this file.
  final String log;
  const Nremote(this.id, this.name, this.exe, this.en, this.dark, this.all,
      this.log);

  static final Map<String, Nremote> _known = {};

  static Nremote of(String peer) => _known.putIfAbsent(peer, () {
        try {
          final f = File(
              '${Platform.environment['LOCALAPPDATA']}\\Nremote\\desktop\\${peer.split(':').last}.json');
          final m = jsonDecode(f.readAsStringSync());
          return Nremote(m['id'], m['name'], m['exe'], m['en'] == true,
              m['dark'] == true, m['all'] == true, m['log'] ?? '');
        } catch (e) {
          debugPrint('nremote: $e');
          return Nremote('', peer, '', false, false, false, '');
        }
      });

  String t(String ro, String enText) => en ? enText : ro;

  void note(String s) {
    if (log.isEmpty) return;
    File(log).writeAsStringSync('${DateTime.now()} $s\n',
        mode: FileMode.append);
  }
}

const _logo =
    '<svg viewBox="0 0 26 26" fill="none" stroke="#000" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="2" y="4" width="22" height="15" rx="2"/><path d="M9 23h8M9 15V8l8 7V8"/></svg>';

/// The name of the PC in the title bar.
class NremoteTitle extends StatelessWidget {
  final String peer;
  const NremoteTitle(this.peer, {Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).textTheme.titleLarge?.color ?? Colors.black;
    return Row(mainAxisSize: MainAxisSize.min, children: [
      _svg(_logo, MyTheme.accent, 16),
      const SizedBox(width: 8),
      Text(Nremote.of(peer).name,
          style: TextStyle(
              fontSize: 13, color: color, fontWeight: FontWeight.w500)),
    ]);
  }
}

String _lines(String d, [double w = 1.8]) =>
    '<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="$w" stroke-linecap="round" stroke-linejoin="round">$d</svg>';

final _screen = _lines(
    '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8"/>');
final _screens = _lines(
    '<path d="M7 6V5a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-1"/><rect x="2" y="7" width="16" height="11" rx="2"/><path d="M7 21.5h6"/>');
final _fitIcon = _lines(
    '<rect x="2.5" y="4" width="19" height="16" rx="2"/><path d="M6.5 12h11M9 9.5L6.5 12 9 14.5M15 9.5l2.5 2.5-2.5 2.5"/>');
final _fullIcon =
    _lines('<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>');
final _unfullIcon =
    _lines('<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/>');
final _filesIcon = _lines(
    '<path d="M3 7a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>');
final _moreIcon =
    _lines('<path d="M5 12v.01M12 12v.01M19 12v.01"/>', 3.4);
final _closeIcon = _lines('<path d="M6 6l12 12M18 6L6 18"/>');
final _checkIcon = _lines('<path d="M5 12.5l4.5 4.5L19 7.5"/>', 2.2);

Widget _svg(String s, Color c, double size) => SvgPicture.string(s,
    width: size, height: size, colorFilter: ColorFilter.mode(c, BlendMode.srcIn));

class _Tones {
  final Color sf, ln, tx, mu, ac, sel, hover, dg;
  const _Tones(this.sf, this.ln, this.tx, this.mu, this.ac, this.sel,
      this.hover, this.dg);
  static const light = _Tones(
      Color(0xFFFFFFFF),
      Color(0xFFD3DAE4),
      Color(0xFF17202C),
      Color(0xFF566273),
      Color(0xFF0F56C4),
      Color(0xFFD6E4FA),
      Color(0xFFEBEFF5),
      Color(0xFFB3202A));
  static const dark = _Tones(
      Color(0xFF1C2026),
      Color(0xFF343B45),
      Color(0xFFE7EBF0),
      Color(0xFFA3AEBC),
      Color(0xFF8DB5FF),
      Color(0xFF29416C),
      Color(0xFF2A3038),
      Color(0xFFFF9A94));
}

class NremoteBar extends StatefulWidget {
  final String id;
  final FFI ffi;
  final Function(int, Function(bool)) onEnterOrLeaveImageSetter;
  final Function(int) onEnterOrLeaveImageCleaner;

  const NremoteBar({
    Key? key,
    required this.id,
    required this.ffi,
    required this.onEnterOrLeaveImageSetter,
    required this.onEnterOrLeaveImageCleaner,
  }) : super(key: key);

  @override
  State<NremoteBar> createState() => _NremoteBarState();
}

/// Survives the bar being built again, for example after a reconnection.
final Set<String> _begun = {};

class _NremoteBarState extends State<NremoteBar> {
  static const _pinKey = 'nremote-bar-pin';
  static const _placeKey = 'nremote-bar-place';

  final _menu = MenuController();
  final _barKey = GlobalKey();
  bool _open = true, _over = false, _menuOpen = false, _fit = true;
  bool _pin = bind.getLocalFlutterOption(k: _pinKey) == 'Y';
  double _x = (double.tryParse(bind.getLocalFlutterOption(k: _placeKey)) ?? 0.5)
      .clamp(0.0, 1.0);
  String _quality = kRemoteImageQualityBalanced;
  bool _mute = false;
  Timer? _hide, _start;

  FFI get ffi => widget.ffi;
  PeerInfo get pi => ffi.ffiModel.pi;
  Nremote get n => Nremote.of(widget.id);
  _Tones get c => n.dark ? _Tones.dark : _Tones.light;

  @override
  void initState() {
    super.initState();
    if (n.log.isNotEmpty) {
      final old = FlutterError.onError;
      FlutterError.onError = (e) {
        n.note('error ${e.exceptionAsString()} ${e.stack}');
        old?.call(e);
      };
    }
    n.note('bar starts');
    if (n.log.isNotEmpty) {
      GestureBinding.instance.pointerRouter.addGlobalRoute(_look);
    }
    widget.onEnterOrLeaveImageSetter(identityHashCode(this), (enter) {
      n.note(enter ? 'desktop in' : 'desktop out');
      if (enter) _soon(1200);
    });
    _soon(5000);
    _start = Timer.periodic(const Duration(milliseconds: 250), (t) {
      if (pi.isSet.isFalse || ffi.ffiModel.waitForFirstImage.isTrue) return;
      t.cancel();
      _begin();
    });
  }

  void _look(PointerEvent e) {
    final r = HitTestResult();
    WidgetsBinding.instance.hitTestInView(r, e.position, e.viewId);
    n.note(
        '${e.runtimeType} ${e.position} ${r.path.take(7).map((x) => x.target.runtimeType).join(' ')}');
  }

  @override
  void dispose() {
    n.note('bar ends');
    if (n.log.isNotEmpty) {
      GestureBinding.instance.pointerRouter.removeGlobalRoute(_look);
    }
    _hide?.cancel();
    _start?.cancel();
    widget.onEnterOrLeaveImageCleaner(identityHashCode(this));
    super.dispose();
  }

  Future<void> _begin() async {
    final s = ffi.sessionId;
    // The first time on a PC the whole desktop fits the window; later as it was left.
    final mark = 'nremote-seen-${n.id}';
    if (bind.getLocalFlutterOption(k: mark) != 'Y') {
      bind.setLocalFlutterOption(k: mark, v: 'Y');
      await _setFit(true);
    }
    final fit =
        await bind.sessionGetViewStyle(sessionId: s) != kRemoteViewStyleOriginal;
    final quality = await bind.sessionGetImageQuality(sessionId: s);
    final mute =
        bind.sessionGetToggleOptionSync(sessionId: s, arg: 'disable-audio');
    // There the PC looks at itself and would pull its own pointer about.
    if (n.log.isNotEmpty) {
      await bind.sessionToggleOption(sessionId: s, value: 'view-only');
    }
    // A locked PC may ask for its password on any of its screens.
    if (_begun.add('$s') &&
        n.all &&
        pi.displays.length > 1 &&
        pi.isSupportMultiDisplay) {
      openMonitorInTheSameTab(kAllDisplayValue, ffi, pi,
          recordSelection: false);
    }
    if (!mounted) return;
    setState(() {
      _fit = fit;
      _quality = quality ?? kRemoteImageQualityBalanced;
      _mute = mute;
    });
  }

  void _soon(int ms) {
    _hide?.cancel();
    _hide = Timer(Duration(milliseconds: ms), () {
      if (mounted && !_pin && !_over && !_menuOpen) {
        n.note('closes');
        setState(() => _open = false);
      }
    });
  }

  Future<void> _setFit(bool on) async {
    await bind.sessionSetViewStyle(
        sessionId: ffi.sessionId,
        value: on ? kRemoteViewStyleAdaptive : kRemoteViewStyleOriginal);
    await ffi.canvasModel.updateViewStyle();
    if (mounted) setState(() => _fit = on);
  }

  Future<void> _files() async {
    n.note('files');
    if (n.exe.isEmpty) return;
    try {
      await Process.start(n.exe, ['files', n.id, n.name],
          mode: ProcessStartMode.detached);
    } catch (e) {
      debugPrint('nremote files: $e');
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
      listenable: ffi.ffiModel,
      builder: (context, _) {
        if (pi.isSet.isFalse) return const SizedBox.shrink();
        return LayoutBuilder(
            builder: (context, box) => Align(
                  alignment: Alignment(_x * 2 - 1, -1),
                  child: MouseRegion(
                    onEnter: (e) {
                      n.note('in ${e.position}');
                      setState(() {
                        _over = true;
                        _open = true;
                      });
                    },
                    onExit: (e) {
                      n.note('out ${e.position}');
                      _over = false;
                      _soon(700);
                    },
                    child: GestureDetector(
                      onHorizontalDragUpdate: (d) {
                        final w =
                            _barKey.currentContext?.size?.width ?? 300.0;
                        final room = box.maxWidth - w;
                        if (room <= 0) return;
                        setState(() =>
                            _x = (_x + d.delta.dx / room).clamp(0.0, 1.0));
                      },
                      onHorizontalDragEnd: (_) => bind.setLocalFlutterOption(
                          k: _placeKey, v: _x.toStringAsFixed(3)),
                      child: KeyedSubtree(
                          key: _barKey, child: _open ? _bar() : _grip()),
                    ),
                  ),
                ));
      });

  /// All that is left of the bar while working.
  Widget _grip() => Container(
        width: 72,
        height: 14,
        alignment: Alignment.center,
        decoration: BoxDecoration(
            color: c.sf.withOpacity(0.85),
            borderRadius:
                const BorderRadius.vertical(bottom: Radius.circular(8))),
        child: Container(
            width: 32,
            height: 3,
            decoration: BoxDecoration(
                color: c.mu, borderRadius: BorderRadius.circular(2))),
      );

  Widget _bar() => Obx(() {
        final now = CurrentDisplayState.find(widget.id).value;
        final full = stateGlobal.fullscreen.isTrue;
        final many = pi.displays.length > 1;
        return Container(
          margin: const EdgeInsets.fromLTRB(8, 6, 8, 10),
          padding: const EdgeInsets.all(4),
          decoration: BoxDecoration(
              color: c.sf,
              border: Border.all(color: c.ln),
              borderRadius: BorderRadius.circular(12),
              boxShadow: const [
                BoxShadow(
                    color: Color(0x33000000),
                    blurRadius: 12,
                    offset: Offset(0, 3))
              ]),
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            if (many) ...[
              for (var i = 0; i < pi.displays.length; i++)
                _Button(
                    tones: c,
                    on: now == i,
                    tip: n.t('Ecranul ${i + 1}', 'Screen ${i + 1}'),
                    onTap: () => openMonitorInTheSameTab(i, ffi, pi),
                    child: (color) => Stack(
                            alignment: const Alignment(0, -0.32),
                            children: [
                              _svg(_screen, color, 24),
                              Text('${i + 1}',
                                  style: TextStyle(
                                      color: color,
                                      fontSize: 10,
                                      height: 1,
                                      fontWeight: FontWeight.w700)),
                            ])),
              if (pi.isSupportMultiDisplay)
                _Button(
                    tones: c,
                    on: now == kAllDisplayValue,
                    tip: n.t('Toate ecranele', 'All screens'),
                    onTap: () => openMonitorInTheSameTab(
                        kAllDisplayValue, ffi, pi),
                    child: (color) => _svg(_screens, color, 24)),
              _line(),
            ],
            _Button(
                tones: c,
                on: _fit,
                tip: n.t('Încadrat în fereastră', 'Fit to window'),
                onTap: () => _setFit(!_fit),
                child: (color) => _svg(_fitIcon, color, 22)),
            _Button(
                tones: c,
                tip: full
                    ? n.t('Ieși din ecran complet', 'Exit full screen')
                    : n.t('Ecran complet', 'Full screen'),
                onTap: () => stateGlobal.setFullscreen(!full),
                child: (color) =>
                    _svg(full ? _unfullIcon : _fullIcon, color, 22)),
            _Button(
                tones: c,
                tip: n.t('Fișiere', 'Files'),
                onTap: _files,
                child: (color) => _svg(_filesIcon, color, 22)),
            _more(),
            _line(),
            _Button(
                tones: c,
                danger: true,
                tip: n.t('Închide', 'Close'),
                onTap: () => closeConnection(id: widget.id),
                child: (color) => _svg(_closeIcon, color, 22)),
          ]),
        );
      });

  Widget _line() => Container(
      width: 1,
      height: 20,
      margin: const EdgeInsets.symmetric(horizontal: 5),
      color: c.ln);

  Widget _more() => MenuAnchor(
        controller: _menu,
        alignmentOffset: const Offset(-90, 8),
        style: MenuStyle(
          backgroundColor: MaterialStatePropertyAll(c.sf),
          surfaceTintColor: MaterialStatePropertyAll(c.sf),
          elevation: const MaterialStatePropertyAll(8),
          padding: const MaterialStatePropertyAll(
              EdgeInsets.symmetric(vertical: 6)),
          side: MaterialStatePropertyAll(BorderSide(color: c.ln)),
          shape: MaterialStatePropertyAll(
              RoundedRectangleBorder(borderRadius: BorderRadius.circular(12))),
        ),
        onOpen: () {
          n.note('menu');
          _menuOpen = true;
        },
        onClose: () {
          _menuOpen = false;
          ffi.inputModel.refreshMousePos();
          _soon(1200);
        },
        menuChildren: _items(),
        builder: (context, menu, _) => _Button(
            tones: c,
            tip: n.t('Meniu', 'Menu'),
            onTap: () => menu.isOpen ? menu.close() : menu.open(),
            child: (color) => _svg(_moreIcon, color, 22)),
      );

  List<Widget> _items() {
    final s = ffi.sessionId;
    quality(String value, String label) => _item(label, () {
          bind.sessionSetImageQuality(sessionId: s, value: value);
          setState(() => _quality = value);
        }, on: _quality == value);
    return [
      if (pi.sasEnabled)
        _item('Ctrl + Alt + Del', () => bind.sessionCtrlAltDel(sessionId: s)),
      _item(n.t('Blochează PC-ul', 'Lock the PC'),
          () => bind.sessionLockScreen(sessionId: s)),
      _item(
          n.t('Repornește PC-ul', 'Restart the PC'),
          () =>
              showRestartRemoteDevice(pi, widget.id, s, ffi.dialogManager)),
      _rule(),
      quality(kRemoteImageQualityLow, n.t('Imagine rapidă', 'Fast image')),
      quality(kRemoteImageQualityBalanced,
          n.t('Imagine echilibrată', 'Balanced image')),
      quality(kRemoteImageQualityBest, n.t('Imagine clară', 'Sharp image')),
      _rule(),
      _item(n.t('Fără sunet', 'No sound'), () async {
        await bind.sessionToggleOption(sessionId: s, value: 'disable-audio');
        final mute =
            bind.sessionGetToggleOptionSync(sessionId: s, arg: 'disable-audio');
        if (mounted) setState(() => _mute = mute);
      }, on: _mute),
      _item(n.t('Bara mereu vizibilă', 'Bar always visible'), () {
        setState(() => _pin = !_pin);
        bind.setLocalFlutterOption(k: _pinKey, v: _pin ? 'Y' : 'N');
      }, on: _pin),
    ];
  }

  Widget _rule() => Container(
      height: 1, color: c.ln, margin: const EdgeInsets.symmetric(vertical: 6));

  Widget _item(String label, VoidCallback f, {bool on = false}) =>
      MenuItemButton(
        onPressed: f,
        style: ButtonStyle(
          minimumSize: const MaterialStatePropertyAll(Size(220, 38)),
          padding: const MaterialStatePropertyAll(
              EdgeInsets.only(left: 12, right: 20)),
          backgroundColor: MaterialStateProperty.resolveWith((st) =>
              st.contains(MaterialState.hovered) ? c.hover : Colors.transparent),
          overlayColor: const MaterialStatePropertyAll(Colors.transparent),
          shape: const MaterialStatePropertyAll(RoundedRectangleBorder()),
        ),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          SizedBox(width: 26, child: on ? _svg(_checkIcon, c.ac, 18) : null),
          Text(label,
              style: TextStyle(
                  color: c.tx, fontSize: 14, fontWeight: FontWeight.w400)),
        ]),
      );
}

/// Never takes the keyboard from the desktop, unlike the usual buttons.
class _Button extends StatefulWidget {
  final _Tones tones;
  final bool on, danger;
  final String tip;
  final VoidCallback onTap;
  final Widget Function(Color) child;
  const _Button(
      {Key? key,
      required this.tones,
      required this.tip,
      required this.onTap,
      required this.child,
      this.on = false,
      this.danger = false})
      : super(key: key);

  @override
  State<_Button> createState() => _ButtonState();
}

class _ButtonState extends State<_Button> {
  bool _hover = false;

  @override
  Widget build(BuildContext context) {
    final c = widget.tones;
    final color = widget.on
        ? c.ac
        : _hover && widget.danger
            ? c.dg
            : c.tx;
    return Tooltip(
      message: widget.tip,
      waitDuration: const Duration(milliseconds: 350),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hover = true),
        onExit: (_) => setState(() => _hover = false),
        child: Semantics(
          button: true,
          label: widget.tip,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onTap,
            child: Container(
              width: 40,
              height: 36,
              margin: const EdgeInsets.symmetric(horizontal: 1),
              alignment: Alignment.center,
              decoration: BoxDecoration(
                  color: widget.on
                      ? c.sel
                      : _hover
                          ? c.hover
                          : Colors.transparent,
                  borderRadius: BorderRadius.circular(8)),
              child: widget.child(color),
            ),
          ),
        ),
      ),
    );
  }
}

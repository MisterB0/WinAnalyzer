import 'dart:ui' as ui;

import 'package:flutter/scheduler.dart';
import 'package:material_ui/material_ui.dart';

import 'engine.dart';
import 'library.dart' hide View;
import 'text.dart' as text;

/// The points. One finger turns, two fingers move and zoom, a tap opens.
class Picture extends StatefulWidget {
  const Picture({super.key, required this.library, required this.onOpen});

  final Library library;
  final void Function(Entry) onOpen;

  @override
  State<Picture> createState() => _PictureState();
}

class _PictureState extends State<Picture> with SingleTickerProviderStateMixin {
  final _frame = Frame();
  final _drawn = ValueNotifier(0);
  final _labelAreas = <(Rect, int)>[];
  late final Ticker _ticker = createTicker(_tick);
  var _gesture = Gesture();
  var _size = Size.zero;
  var _last = Duration.zero;
  Session? _session;
  int? _version;
  var _still = false;
  var _zoom = 1.0;

  Library get _library => widget.library;

  @override
  void initState() {
    super.initState();
    _library.wake.addListener(_wake);
    _wake();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _still = MediaQuery.disableAnimationsOf(context);
  }

  @override
  void dispose() {
    _library.wake.removeListener(_wake);
    _ticker.dispose();
    _frame.dispose();
    _drawn.dispose();
    super.dispose();
  }

  void _wake() {
    _last = Duration.zero;
    if (!_ticker.isActive) _ticker.start();
  }

  /// Frames without any change before the picture rests, to save power.
  static const _patience = 30;
  var _idle = 0;

  void _tick(Duration now) {
    final session = _library.session;
    if (session == null || _size.isEmpty) return;
    final seconds = _last == Duration.zero
        ? 0.0
        : (now - _last).inMicroseconds / 1e6;
    _last = now;
    _frame.advance(
      session,
      width: _size.width,
      height: _size.height,
      seconds: seconds,
      gesture: _gesture,
      highlight: _library.type,
      still: _still,
    );
    _gesture = Gesture();
    if (_session != session || _version != _frame.version) {
      final isFirst = _version == null || _session != session;
      _session = session;
      _version = _frame.version;
      _idle = 0;
      if (!isFirst || _frame.version > 0) _library.sceneChanged();
    }
    _drawn.value++;
    _idle = _frame.isMoving ? 0 : _idle + 1;
    // A new arrangement comes from another thread and may need a moment.
    final isWaiting =
        _library.status == Status.reading ||
        _library.isArranging && _idle < 600;
    if (_idle > _patience && !isWaiting) {
      _ticker.stop();
      _idle = 0;
    }
  }

  void _tap(TapUpDetails details) {
    final at = details.localPosition;
    for (final (area, folder) in _labelAreas) {
      if (area.inflate(8).contains(at)) {
        _library.show(folder: folder);
        return;
      }
    }
    final entry = _library.pick(at.dx, at.dy);
    if (entry != null) widget.onOpen(entry);
  }

  @override
  Widget build(BuildContext context) {
    return Semantics(
      label: text.picture,
      image: true,
      child: LayoutBuilder(
        builder: (context, box) {
          if (_size != box.biggest) {
            _size = box.biggest;
            _wake();
          }
          return GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTapUp: _tap,
            onScaleStart: (_) => _zoom = 1,
            onScaleUpdate: (details) {
              final move = details.focalPointDelta;
              if (details.pointerCount == 1) {
                _gesture
                  ..turnX += move.dx
                  ..turnY += move.dy;
              } else {
                _gesture
                  ..panX += move.dx
                  ..panY += move.dy
                  ..zoom *= details.scale / _zoom
                  ..focalX = details.localFocalPoint.dx
                  ..focalY = details.localFocalPoint.dy;
              }
              _zoom = details.scale;
              _wake();
            },
            child: RepaintBoundary(
              child: ClipRect(
                child: CustomPaint(
                  size: Size.infinite,
                  painter: _Painter(
                    _frame,
                    _library,
                    _labelAreas,
                    MediaQuery.textScalerOf(context),
                    _drawn,
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}

class _Painter extends CustomPainter {
  _Painter(this.frame, this.library, this.areas, this.scaler, Listenable drawn)
    : super(repaint: drawn);

  final Frame frame;
  final Library library;
  final List<(Rect, int)> areas;
  final TextScaler scaler;

  static final _ball = _paintBall();

  /// Light from the upper left makes discs look like balls.
  static ui.Image _paintBall() {
    final recorder = ui.PictureRecorder();
    const middle = Offset(ballMiddle, ballMiddle);
    final shader = const RadialGradient(
      center: Alignment(-0.35, -0.45),
      radius: 0.9,
      colors: [Colors.white, Color(0xFFB8B8B8)],
    ).createShader(Rect.fromCircle(center: middle, radius: ballRadius));
    Canvas(recorder).drawCircle(middle, ballRadius, Paint()..shader = shader);
    const size = 2 * ballMiddle;
    return recorder.endRecording().toImageSync(size.toInt(), size.toInt());
  }

  @override
  void paint(Canvas canvas, Size size) {
    if (frame.points == 0) return;
    final pen = Paint()..strokeWidth = 1;
    canvas
      ..drawRawPoints(
        ui.PointMode.lines,
        frame.otherLines,
        pen..color = const Color(0x55808080),
      )
      ..drawRawPoints(
        ui.PointMode.lines,
        frame.brightLines,
        pen..color = const Color(0xFF8A8A8A),
      )
      ..drawRawAtlas(
        _ball,
        frame.transforms,
        frame.rects,
        frame.colors,
        BlendMode.modulate,
        null,
        Paint()..filterQuality = FilterQuality.medium,
      );
    _paintLabels(canvas, size);
  }

  void _paintLabels(Canvas canvas, Size size) {
    areas.clear();
    final labels = library.scene?.labels ?? const <Label>[];
    final places = frame.labels;
    // Right after a change, the words may still belong to the picture before.
    if (2 * labels.length != places.length) return;
    final taken = <Rect>[];
    for (final (i, label) in labels.indexed) {
      final (x, y) = (places[2 * i], places[2 * i + 1]);
      if (x.isNaN) continue;
      final painter = TextPainter(
        text: TextSpan(
          text: label.title,
          style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600),
          children: [
            if (label.bytes > 0)
              TextSpan(
                text: '  ${text.size(label.bytes)}',
                style: const TextStyle(fontWeight: FontWeight.w400),
              ),
          ],
        ),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
        maxLines: 1,
        ellipsis: '…',
      )..layout(maxWidth: size.width * 0.6);
      final area = Rect.fromCenter(
        center: Offset(x, y),
        width: painter.width + 10,
        height: painter.height + 4,
      );
      final isInside =
          area.left >= 0 &&
          area.right <= size.width &&
          area.top >= 0 &&
          area.bottom <= size.height;
      if (isInside && !taken.any(area.overlaps)) {
        taken.add(area);
        canvas.drawRRect(
          RRect.fromRectAndRadius(area, const Radius.circular(4)),
          Paint()..color = const Color(0xCC000000),
        );
        painter.paint(canvas, area.topLeft + const Offset(5, 2));
        if (label.folder case final folder?) areas.add((area, folder));
      }
      painter.dispose();
    }
  }

  @override
  bool shouldRepaint(_Painter old) =>
      old.frame != frame || old.scaler != scaler;
}

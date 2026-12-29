/// The Rust part: scans, arranges the picture, finds what is under a finger, deletes files.
library;

import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

// Must match crates/mobile/src/lib.rs and stage.rs.
const _maxPoints = 14000;
const _maxLines = 8000;
const _maxLabels = 64;
const ballMiddle = 16.0;
const ballRadius = 15.0;

final class _Input extends Struct {
  @Float()
  external double width;
  @Float()
  external double height;
  @Float()
  external double seconds;
  @Float()
  external double turnX;
  @Float()
  external double turnY;
  @Float()
  external double panX;
  @Float()
  external double panY;
  @Float()
  external double zoom;
  @Float()
  external double focalX;
  @Float()
  external double focalY;
  @Int32()
  external int highlight;
  @Int32()
  external int still;
}

final class _Output extends Struct {
  @Int32()
  external int points;
  @Int32()
  external int brightLines;
  @Int32()
  external int lines;
  @Int32()
  external int labels;
  @Int32()
  external int moving;
  @Int32()
  external int version;
}

@Native<Uint64 Function()>(symbol: 'wa_open')
external int _open();
@Native<Void Function(Uint64)>(symbol: 'wa_close')
external void _close(int id);
@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>)>(symbol: 'wa_call')
external Pointer<Utf8> _call(int id, Pointer<Utf8> request);
@Native<Void Function(Pointer<Utf8>)>(symbol: 'wa_free')
external void _free(Pointer<Utf8> text);
@Native<
  Void Function(
    Uint64,
    Pointer<_Input>,
    Pointer<Float>,
    Pointer<Int32>,
    Pointer<Float>,
    Pointer<Float>,
    Pointer<_Output>,
  )
>(symbol: 'wa_frame', isLeaf: true)
external void _frame(
  int id,
  Pointer<_Input> input,
  Pointer<Float> transforms,
  Pointer<Int32> colors,
  Pointer<Float> lines,
  Pointer<Float> labels,
  Pointer<_Output> output,
);

Object? _request(int id, Map<String, Object?> request) {
  final text = jsonEncode(request).toNativeUtf8();
  final answer = _call(id, text);
  malloc.free(text);
  final result = jsonDecode(answer.toDartString());
  _free(answer);
  if (result case {'error': final String error}) throw StateError(error);
  return result;
}

/// A file, photo or folder.
class Entry {
  Entry(Map<String, Object?> json)
    : id = json['id']! as int,
      name = json['name']! as String,
      isFolder = json['folder']! as bool,
      bytes = json['bytes']! as int,
      files = json['files']! as int,
      modified = json['modified']! as int,
      type = json['type']! as int,
      parent = json['parent']! as String,
      path = json['path']! as String,
      asset = json['asset'] as String?;

  final int id;
  final String name;
  final bool isFolder;
  final int bytes;
  final int files;
  final int modified;
  final int type;
  final String parent;
  final String path;

  /// Set for photos, which have no path.
  final String? asset;
}

/// What to do with the camera in the next frame.
class Gesture {
  double turnX = 0, turnY = 0, panX = 0, panY = 0, zoom = 1;
  double focalX = 0, focalY = 0;
}

/// One scanned folder or photo library.
class Session {
  Session() : _id = _open();

  final int _id;

  void close() => _close(_id);

  Object? call(Map<String, Object?> request) => _request(_id, request);

  /// For everything that can take longer than a frame.
  Future<Object?> callLater(Map<String, Object?> request) {
    final id = _id;
    return Isolate.run(() => _request(id, request));
  }

  Future<List<Entry>> list({
    required int folder,
    required bool contents,
    int? type,
    int limit = 300,
  }) async {
    final rows = await callLater({
      'op': 'list',
      'folder': folder,
      'contents': contents,
      'file_type': type,
      'limit': limit,
    });
    return [for (final row in rows! as List) Entry((row as Map).cast())];
  }
}

/// The current frame, in memory that Rust writes to.
class Frame {
  final _input = calloc<_Input>();
  final _output = calloc<_Output>();
  final _transforms = calloc<Float>(4 * _maxPoints);
  final _colors = calloc<Int32>(_maxPoints);
  final _lines = calloc<Float>(4 * _maxLines);
  final _labels = calloc<Float>(2 * _maxLabels);

  /// The same part of the image for every point.
  static final _rects = Float32List.fromList([
    for (var i = 0; i < _maxPoints; i++) ...[
      0,
      0,
      2 * ballMiddle,
      2 * ballMiddle,
    ],
  ]);

  Float32List get transforms => _transforms.asTypedList(4 * _output.ref.points);
  Float32List get rects =>
      Float32List.sublistView(_rects, 0, 4 * _output.ref.points);
  Int32List get colors => _colors.asTypedList(_output.ref.points);
  Float32List get brightLines =>
      _lines.asTypedList(4 * _output.ref.brightLines);
  Float32List get otherLines => (_lines + 4 * _output.ref.brightLines)
      .asTypedList(4 * (_output.ref.lines - _output.ref.brightLines));

  /// x and y of each label, not a number if it is not visible.
  Float32List get labels => _labels.asTypedList(2 * _output.ref.labels);
  int get points => _output.ref.points;
  bool get isMoving => _output.ref.moving != 0;
  int get version => _output.ref.version;

  void advance(
    Session session, {
    required double width,
    required double height,
    required double seconds,
    required Gesture gesture,
    required int? highlight,
    required bool still,
  }) {
    _input.ref
      ..width = width
      ..height = height
      ..seconds = seconds
      ..turnX = gesture.turnX
      ..turnY = gesture.turnY
      ..panX = gesture.panX
      ..panY = gesture.panY
      ..zoom = gesture.zoom
      ..focalX = gesture.focalX
      ..focalY = gesture.focalY
      ..highlight = highlight ?? 8
      ..still = still ? 1 : 0;
    _frame(session._id, _input, _transforms, _colors, _lines, _labels, _output);
  }

  void dispose() {
    for (final pointer in [
      _input,
      _output,
      _transforms,
      _colors,
      _lines,
      _labels,
    ]) {
      calloc.free(pointer);
    }
  }
}

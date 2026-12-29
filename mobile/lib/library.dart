/// The state of the app: what was read, what is shown, what is marked.
library;

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'device.dart';
import 'engine.dart';
import 'text.dart' as text;

enum View { cloud, boxes, tree }

enum Status { asking, reading, ready, failed }

class Label {
  Label(Map<String, Object?> json)
    : folder = json['folder'] as int?,
      type = json['type'] as int?,
      name = json['text'] as String?,
      bytes = json['bytes'] as int? ?? 0;

  final int? folder;
  final int? type;
  final String? name;
  final int bytes;

  String get title => switch (type) {
    final type? => text.type(type),
    null when folder != null => name!,
    null => name == 'new' ? text.newer : text.older,
  };
}

/// The words that belong to the picture.
class Scene {
  Scene(Map<String, Object?> json)
    : path = [
        for (final p in json['path']! as List)
          (id: (p as Map)['id']! as int, name: p['name']! as String),
      ],
      labels = [
        for (final l in json['labels']! as List) Label((l as Map).cast()),
      ],
      types = (json['types']! as List).cast(),
      files = json['files']! as int,
      bytes = json['bytes']! as int;

  final List<({int id, String name})> path;
  final List<Label> labels;
  final List<int> types;
  final int files;
  final int bytes;

  int get folder => path.last.id;
}

class Library extends ChangeNotifier {
  Library(this.device);

  final Device device;
  Session? session;
  Status status = Status.asking;
  Access access = Access.unknown;
  bool isPhotos = false;
  View view = View.cloud;

  /// Position in the picture. Changes at once, while [scene] follows with the picture.
  int folder = 0;
  int? type;
  Scene? scene;
  List<Entry> rows = [];
  final Map<int, Entry> marked = {};
  bool isDeleting = false;

  /// Another arrangement was asked for and is not on the screen yet.
  bool isArranging = false;

  int files = 0;
  int unreadable = 0;
  int unknownSizes = 0;
  String? _pickedFolder;

  /// Tells the picture that there is something new to draw.
  final wake = ChangeNotifier();

  int get markedBytes => marked.values.fold(0, (sum, e) => sum + e.bytes);
  static const maxRows = 300;

  Future<void> start() async {
    access = await device.access();
    if (access == Access.granted || access == Access.limited) {
      await read();
    } else {
      status = Status.asking;
      notifyListeners();
    }
  }

  Future<void> requestAccess() async {
    if (access == Access.denied && device.hasPhotoLibrary) {
      return device.openSettings();
    }
    access = await device.requestAccess();
    // Android opens a page of the settings and only knows once the user is back.
    if (access == Access.granted || access == Access.limited) await read();
    notifyListeners();
  }

  /// Reads photos or files from the beginning.
  Future<void> read({bool pickFolder = false, bool photos = false}) async {
    if (pickFolder) {
      final picked = await device.pickFolder();
      if (picked == null) return;
      _pickedFolder = picked;
    } else if (photos) {
      _pickedFolder = null;
    }
    this.session?.close();
    final session = this.session = Session();
    status = Status.reading;
    isPhotos = device.hasPhotoLibrary && _pickedFolder == null;
    folder = 0;
    type = null;
    scene = null;
    rows = [];
    marked.clear();
    files = unreadable = unknownSizes = 0;
    notifyListeners();
    try {
      if (isPhotos) {
        await _readPhotos(session);
      } else {
        final path = _pickedFolder ?? await device.storage();
        session.call({'op': 'scan', 'path': path, 'view': view.name});
        await _follow(session);
      }
    } on Object catch (error, stack) {
      if (this.session != session) return;
      debugPrint('$error\n$stack');
      status = Status.failed;
      notifyListeners();
    }
  }

  /// Waits for a scan and shows how far it is.
  Future<void> _follow(Session session) async {
    while (true) {
      final progress = (await session.callLater({'op': 'poll'}))! as Map;
      if (this.session != session) return;
      files = progress['files']! as int;
      unreadable = progress['unreadable']! as int;
      if (progress['done']! as bool) {
        status = progress['failed']! as bool ? Status.failed : Status.ready;
        await _refresh(session);
        return;
      }
      notifyListeners();
      wake.notifyListeners();
      await Future<void>.delayed(const Duration(milliseconds: 150));
    }
  }

  Future<void> _readPhotos(Session session) async {
    var shown = 0;
    // One after the other, although the photos keep coming.
    var work = Future<void>.value();
    final finished = Completer<void>();
    Future<void> add(PhotoBatch batch) async {
      if (this.session != session) return;
      files += batch.items.length;
      unknownSizes = batch.unknown;
      // Arranging everything again takes a moment, so only when there is twice as much.
      final show = batch.isLast || files >= 2 * shown && files >= 200;
      if (show) shown = files;
      await session.callLater({
        'op': 'library',
        'title': text.photoLibrary,
        'items': [
          for (final item in batch.items.cast<Map<Object?, Object?>>())
            {
              ...item,
              'group': text.group(item['group']! as String),
              'year': item['year'] == '' ? text.noDate : item['year'],
            },
        ],
        'show': show,
        'done': batch.isLast,
      });
      if (this.session != session) return;
      if (batch.isLast) status = Status.ready;
      if (show) await _refresh(session);
      notifyListeners();
    }

    await device.readPhotos((batch) {
      work = work.then((_) => add(batch));
      if (batch.isLast && !finished.isCompleted) finished.complete(work);
    });
    await finished.future;
  }

  /// Fetches the words for the picture and the list for the opened folder.
  Future<void> _refresh(Session session) async {
    final scene = await session.callLater({'op': 'scene'});
    if (this.session != session || scene == null) return;
    this.scene = Scene((scene as Map).cast());
    if (status == Status.ready) await _list(session);
    notifyListeners();
    wake.notifyListeners();
  }

  Future<void> _list(Session session) async {
    final (folder, type, view) = (this.folder, this.type, this.view);
    final rows = await session.list(
      folder: folder,
      // Boxes and branches are folders, so the list shows folders too.
      contents: view != View.cloud && type == null,
      type: type,
      limit: maxRows,
    );
    // Something else may have been opened meanwhile.
    if (this.session == session &&
        (folder, type, view) == (this.folder, this.type, this.view)) {
      this.rows = rows;
      notifyListeners();
    }
  }

  /// Called by the picture as soon as it shows another scene.
  void sceneChanged() {
    isArranging = false;
    final session = this.session;
    if (session != null) unawaited(_refresh(session));
  }

  void show({View? view, int? folder}) {
    this.view = view ?? this.view;
    this.folder = folder ?? this.folder;
    if (folder != null) type = null;
    isArranging = status == Status.ready;
    session?.call({
      'op': 'show',
      'view': this.view.name,
      'folder': this.folder,
    });
    notifyListeners();
    wake.notifyListeners();
  }

  /// Returns false at the top.
  bool goUp() {
    final path = scene?.path ?? const [];
    if (folder == 0 || path.length < 2) return false;
    show(folder: path[path.length - 2].id);
    return true;
  }

  void chooseType(int? type) {
    this.type = type == this.type ? null : type;
    final session = this.session;
    if (session != null && status == Status.ready) unawaited(_list(session));
    notifyListeners();
    wake.notifyListeners();
  }

  void toggle(Entry entry) {
    if (entry.isFolder || isDeleting) return;
    if (marked.remove(entry.id) == null) marked[entry.id] = entry;
    _marksChanged();
  }

  void clearMarks() {
    marked.clear();
    _marksChanged();
  }

  void _marksChanged() {
    session?.call({'op': 'select', 'ids': marked.keys.toList()});
    notifyListeners();
    wake.notifyListeners();
  }

  /// The file under a finger. Opens the folder if a point stands for many small files.
  Entry? pick(double x, double y) {
    if (status != Status.ready) return null;
    final hit = session?.call({'op': 'pick', 'x': x, 'y': y}) as Map?;
    if (hit == null) return null;
    final id = hit['id']! as int;
    if (hit['folder']! as bool) {
      if (id != folder) show(folder: id);
      return null;
    }
    final json = session?.call({'op': 'detail', 'id': id}) as Map?;
    return json == null ? null : Entry(json.cast());
  }

  /// Deletes what is marked. Returns how many files and bytes are gone.
  Future<({int files, int bytes})> deleteMarked() async {
    final session = this.session!;
    final entries = Map.of(marked);
    isDeleting = true;
    notifyListeners();
    var gone = <int>[];
    try {
      if (isPhotos) {
        final assets = [for (final e in entries.values) e.asset!];
        if (await device.deletePhotos(assets)) {
          gone = entries.keys.toList();
          await session.callLater({'op': 'remove', 'ids': gone});
        }
      } else {
        final answer = await session.callLater({
          'op': 'delete',
          'ids': entries.keys.toList(),
        });
        gone = ((answer! as Map)['deleted']! as List).cast();
        await device.forget([for (final id in gone) entries[id]!.path]);
      }
    } finally {
      isDeleting = false;
      if (this.session == session) {
        gone.forEach(marked.remove);
        _marksChanged();
        if (gone.isNotEmpty) show();
      }
    }
    final bytes = gone.fold(0, (sum, id) => sum + entries[id]!.bytes);
    return (files: gone.length, bytes: bytes);
  }

  @override
  void dispose() {
    session?.close();
    session = null;
    wake.dispose();
    super.dispose();
  }
}

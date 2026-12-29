import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:winanalyzer/engine.dart';

void main() {
  test('scans a folder and draws it', () async {
    final folder = Directory.systemTemp.createTempSync('winanalyzer');
    addTearDown(() => folder.deleteSync(recursive: true));
    File('${folder.path}/film.mp4').writeAsBytesSync(List.filled(200000, 1));
    File('${folder.path}/note.txt').writeAsBytesSync(List.filled(20000, 1));

    final session = Session();
    addTearDown(session.close);
    session.call({'op': 'scan', 'path': folder.path, 'view': 'cloud'});
    while ((session.call({'op': 'poll'})! as Map)['done'] != true) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    final files = await session.list(folder: 0, contents: false);
    expect(files.map((f) => f.name), ['film.mp4', 'note.txt']);

    final frame = Frame();
    addTearDown(frame.dispose);
    for (var i = 0; i < 30; i++) {
      frame.advance(
        session,
        width: 400,
        height: 300,
        seconds: 0.05,
        gesture: Gesture(),
        highlight: null,
        still: false,
      );
    }
    expect(frame.points, 2);
    expect(frame.transforms.length, frame.rects.length);
    expect(() => session.call({'op': 'nonsense'}), throwsStateError);
  });
}

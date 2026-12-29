import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:winanalyzer/device.dart';
import 'package:winanalyzer/engine.dart';
import 'package:winanalyzer/main.dart';

class FakeDevice implements Device {
  FakeDevice({this.folder, this.current = Access.granted});

  final Directory? folder;
  Access current;
  bool agreesToDelete = true;
  List<String>? deletedPhotos;
  List<String>? forgotten;

  @override
  bool get hasPhotoLibrary => folder == null;
  @override
  Future<Access> access() async => current;
  @override
  Future<Access> requestAccess() async => current = Access.granted;
  @override
  Future<String> storage() async => folder!.path;
  @override
  Future<Uint8List?> preview(Entry entry, int pixels) async => null;
  @override
  Future<void> forget(List<String> paths) async => forgotten = paths;

  @override
  Future<void> readPhotos(void Function(PhotoBatch) onBatch) async {
    Map<Object?, Object?> photo(int i) => {
      'asset': 'asset-$i',
      'name': 'IMG_$i.${i.isEven ? 'MOV' : 'HEIC'}',
      'group': i.isEven ? 'videos' : 'photos',
      'year': i == 0 ? '' : '2025',
      'bytes': 1000000 * (i + 1),
      'modified': 1750000000,
    };
    for (var start = 0; start < 500; start += 250) {
      onBatch(
        PhotoBatch({
          'items': [for (var i = start; i < start + 250; i++) photo(i)],
          'unknown': 0,
          'done': start == 250,
        }),
      );
    }
  }

  @override
  Future<bool> deletePhotos(List<String> assets) async {
    if (agreesToDelete) deletedPhotos = assets;
    return agreesToDelete;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  late Directory folder;

  setUp(() {
    folder = Directory.systemTemp.createTempSync('winanalyzer');
    File('${folder.path}/film.mp4').writeAsBytesSync(Uint8List(3000000));
    File('${folder.path}/scan.pdf').writeAsBytesSync(Uint8List(1000000));
  });
  tearDown(() => folder.deleteSync(recursive: true));

  /// Lets both the app and the Rust part get on with their work until something shows up.
  Future<void> waitFor(WidgetTester tester, Finder finder) async {
    for (var i = 0; i < 300 && finder.evaluate().isEmpty; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(finder, findsWidgets);
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 20; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  Future<void> start(WidgetTester tester, Device device) async {
    tester.view.physicalSize = const Size(1179, 2556);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(WinAnalyzer(device: device));
    await tester.pump();
  }

  testWidgets('asks for access before it reads anything', (tester) async {
    await start(tester, FakeDevice(folder: folder, current: Access.unknown));
    expect(find.text('film.mp4'), findsNothing);
    await tester.tap(find.text('Turn on access'));
    await waitFor(tester, find.text('film.mp4'));
    expect(find.text('4.0 MB, 2 files'), findsOne);
  });

  testWidgets('deletes only what is marked, and only after a yes', (
    tester,
  ) async {
    final device = FakeDevice(folder: folder);
    final film = File('${folder.path}/film.mp4');
    await start(tester, device);
    await waitFor(tester, find.text('film.mp4'));
    await tester.tap(find.byType(Checkbox).first);
    await tester.pump();
    await tester.tap(find.text('Review'));
    await settle(tester);
    expect(find.text('Delete 1 file?'), findsOne);
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(film.existsSync(), isTrue);

    await tester.tap(find.text('Review'));
    await settle(tester);
    await tester.tap(find.text('Delete 3.0 MB'));
    await waitFor(tester, find.text('3.0 MB deleted'));
    await settle(tester);
    expect(film.existsSync(), isFalse);
    expect(File('${folder.path}/scan.pdf').existsSync(), isTrue);
    expect(device.forgotten!.single, endsWith('film.mp4'));
    expect(find.text('film.mp4'), findsNothing);
    expect(find.text('Review'), findsNothing);
  });

  testWidgets('a file that has changed stays', (tester) async {
    await start(tester, FakeDevice(folder: folder));
    await waitFor(tester, find.text('film.mp4'));
    await tester.tap(find.byType(Checkbox).first);
    await tester.pump();
    final film = File('${folder.path}/film.mp4')..writeAsStringSync('new');
    await tester.tap(find.text('Review'));
    await settle(tester);
    await tester.tap(find.text('Delete 3.0 MB'));
    await waitFor(tester, find.text('Nothing was deleted.'));
    expect(film.existsSync(), isTrue);
  });

  testWidgets('photos are deleted by the system, which asks again', (
    tester,
  ) async {
    final device = FakeDevice()..agreesToDelete = false;
    await start(tester, device);
    await waitFor(tester, find.text('IMG_499.HEIC'));
    expect(find.textContaining('500 items'), findsOne);
    await tester.tap(find.byType(Checkbox).first);
    await tester.pump();
    for (final (agrees, answer) in [
      (false, 'Nothing was deleted.'),
      (true, '500 MB deleted'),
    ]) {
      device.agreesToDelete = agrees;
      await tester.tap(find.text('Review'));
      await settle(tester);
      expect(find.textContaining('Recently Deleted'), findsOne);
      await tester.tap(find.text('Delete 500 MB'));
      await waitFor(tester, find.text(answer));
      await settle(tester);
    }
    expect(device.deletedPhotos, ['asset-499']);
    expect(find.text('IMG_499.HEIC'), findsNothing);
  });

  testWidgets('groups open as folders, with large text too', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await start(tester, FakeDevice());
    await waitFor(tester, find.text('IMG_499.HEIC'));
    await tester.tap(find.text('Boxes'));
    await waitFor(tester, find.byIcon(Icons.chevron_right));
    await tester.tap(find.byIcon(Icons.chevron_right).first);
    await waitFor(tester, find.byTooltip('One level up'));
    await waitFor(tester, find.text('2025'));
    expect(tester.takeException(), isNull);
  });
}

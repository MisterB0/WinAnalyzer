/// What only the system can do: permissions, photos, previews, apps.
///
/// Implemented in ios/Runner/Device.swift and android/.../Device.kt.
library;

import 'dart:io';

import 'package:flutter/services.dart';

import 'engine.dart';

enum Access { unknown, denied, limited, granted }

class InstalledApp {
  InstalledApp(Map<Object?, Object?> map)
    : id = map['id']! as String,
      name = map['name']! as String,
      bytes = map['bytes']! as int,
      icon = map['icon'] as Uint8List?;

  final String id;
  final String name;
  final int bytes;
  final Uint8List? icon;
}

/// A part of the photo library.
class PhotoBatch {
  PhotoBatch(Map<Object?, Object?> map)
    : items = map['items']! as List,
      unknown = map['unknown']! as int,
      isLast = map['done']! as bool;

  final List<Object?> items;

  /// Photos so far whose size the system does not know.
  final int unknown;
  final bool isLast;
}

class Device {
  static const _channel = MethodChannel('winanalyzer/device');

  bool get hasPhotoLibrary => Platform.isIOS;

  Future<Access> access() async =>
      _access(await _channel.invokeMethod('access'));
  Future<Access> requestAccess() async =>
      _access(await _channel.invokeMethod('requestAccess'));
  Access _access(Object? name) => Access.values.byName(name! as String);

  Future<void> openSettings() => _channel.invokeMethod('openSettings');

  /// Lets the user choose which photos the app may see.
  Future<void> changePhotos() => _channel.invokeMethod('changePhotos');

  /// Reads the photo library bit by bit.
  Future<void> readPhotos(void Function(PhotoBatch) onBatch) {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'photos') onBatch(PhotoBatch(call.arguments as Map));
    });
    return _channel.invokeMethod('readPhotos');
  }

  /// Asks the user, then moves photos to "Recently Deleted". False if nothing was deleted.
  Future<bool> deletePhotos(List<String> assets) async =>
      await _channel.invokeMethod<bool>('deletePhotos', assets) ?? false;

  /// The folder with the files of the user.
  Future<String> storage() async =>
      (await _channel.invokeMethod<String>('storage'))!;

  /// Null if the user has cancelled.
  Future<String?> pickFolder() => _channel.invokeMethod('pickFolder');

  Future<Uint8List?> preview(Entry entry, int pixels) =>
      _channel.invokeMethod('preview', {
        'asset': entry.asset,
        'path': entry.path,
        'video': entry.type == 0,
        'pixels': pixels,
      });

  /// Tells other apps, such as the gallery, that files are gone.
  Future<void> forget(List<String> paths) =>
      _channel.invokeMethod('forget', paths);

  Future<bool> canReadApps() async =>
      await _channel.invokeMethod<bool>('canReadApps') ?? false;
  Future<void> requestApps() => _channel.invokeMethod('requestApps');
  Future<List<InstalledApp>> apps() async {
    final apps = await _channel.invokeListMethod<Map<Object?, Object?>>('apps');
    return [for (final app in apps ?? const []) InstalledApp(app)];
  }

  Future<void> openApp(String id) => _channel.invokeMethod('openApp', id);
}

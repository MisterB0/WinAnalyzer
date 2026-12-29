import 'package:material_ui/material_ui.dart' hide View;

import 'apps.dart';
import 'device.dart';
import 'engine.dart';
import 'entries.dart';
import 'library.dart';
import 'picture.dart';
import 'style.dart';
import 'text.dart' as text;

class Home extends StatefulWidget {
  const Home({super.key, required this.device});

  final Device device;

  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  late final Library _library = Library(widget.device);
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _library.start();
    _lifecycle = AppLifecycleListener(
      onResume: () {
        // Back from the settings, where access may have been turned on.
        if (_library.status == Status.asking) _library.start();
      },
    );
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _library.dispose();
    super.dispose();
  }

  void _open(Entry entry) {
    if (entry.isFolder) {
      _library.show(folder: entry.id);
    } else {
      showEntry(context, _library, entry);
    }
  }

  Future<void> _delete() async {
    if (!await confirmDeletion(context, _library)) return;
    final wanted = _library.marked.length;
    var result = (files: 0, bytes: 0);
    try {
      result = await _library.deleteMarked();
    } on Object catch (error) {
      debugPrint('$error');
    }
    if (!mounted) return;
    final message = switch (result.files) {
      0 => text.notDeleted,
      final n when n < wanted => text.partlyDeleted(n, wanted),
      _ => text.deleted(result.bytes),
    };
    ScaffoldMessenger.of(context)
      ..clearSnackBars()
      ..showSnackBar(SnackBar(content: Text(message)));
  }

  @override
  Widget build(BuildContext context) {
    // The texts follow the language of the system, which can change at any time.
    Localizations.localeOf(context);
    return ListenableBuilder(
      listenable: _library,
      builder: (context, _) => PopScope(
        canPop: _library.folder == 0,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop) _library.goUp();
        },
        child: Scaffold(
          body: SafeArea(bottom: false, child: _body()),
          bottomNavigationBar: _library.marked.isEmpty ? null : _marks(),
        ),
      ),
    );
  }

  Widget _body() {
    final device = widget.device;
    switch (_library.status) {
      case Status.asking:
        final isDenied = _library.access == Access.denied;
        final hasPhotos = device.hasPhotoLibrary;
        return Center(
          child: Explanation(
            title: hasPhotos ? text.startPhotos : text.startFiles,
            body: hasPhotos && isDenied
                ? text.deniedPhotos
                : hasPhotos
                ? text.startPhotosWhy
                : text.startFilesWhy,
            action: !hasPhotos
                ? text.allowFiles
                : isDenied
                ? text.openSettings
                : text.allowPhotos,
            onPressed: _library.requestAccess,
            secondAction: hasPhotos ? text.chooseFolder : null,
            onSecond: () => _library.read(pickFolder: true),
          ),
        );
      case Status.failed:
        return Center(
          child: Explanation(
            body: text.cannotRead,
            action: text.tryAgain,
            onPressed: _library.read,
          ),
        );
      case Status.reading || Status.ready:
        return LayoutBuilder(
          builder: (context, box) {
            final isWide = box.maxWidth > box.maxHeight;
            final picture = Column(
              children: [
                _header(),
                Expanded(
                  child: Picture(library: _library, onOpen: _open),
                ),
                _views(),
                if (isWide)
                  SizedBox(height: MediaQuery.paddingOf(context).bottom),
              ],
            );
            return Flex(
              direction: isWide ? Axis.horizontal : Axis.vertical,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(flex: 11, child: picture),
                Expanded(flex: 9, child: _list()),
              ],
            );
          },
        );
    }
  }

  Widget _header() {
    final texts = Theme.of(context).textTheme;
    final scene = _library.scene;
    final isReading = _library.status == Status.reading;
    String count(int n) => _library.isPhotos ? text.photos(n) : text.files(n);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 4, 0),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (_library.folder != 0)
            IconButton(
              onPressed: _library.goUp,
              tooltip: text.up,
              icon: const Icon(Icons.arrow_upward),
            ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  _title(scene),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: texts.titleMedium,
                ),
                Text(
                  isReading
                      ? text.reading(count(_library.files))
                      : '${text.size(scene?.bytes ?? 0)}, ${count(scene?.files ?? 0)}',
                  style: texts.bodyMedium?.copyWith(color: quiet),
                ),
              ],
            ),
          ),
          _menu(),
        ],
      ),
    );
  }

  String _title(Scene? scene) => _library.folder != 0 && scene != null
      ? scene.path.last.name
      : _library.isPhotos
      ? text.photoLibrary
      : text.phoneFiles;

  Widget _menu() {
    final hasPhotos = widget.device.hasPhotoLibrary;
    PopupMenuItem<VoidCallback> item(String label, VoidCallback action) =>
        PopupMenuItem(value: action, child: Text(label));
    return PopupMenuButton<VoidCallback>(
      tooltip: text.source,
      enabled: !_library.isDeleting,
      onSelected: (action) => action(),
      itemBuilder: (_) => [
        if (hasPhotos) ...[
          item(text.photoLibrary, () => _library.read(photos: true)),
          item(text.chooseFolder, () => _library.read(pickFolder: true)),
        ] else
          item(text.apps, () {
            Navigator.push(
              context,
              MaterialPageRoute<void>(
                builder: (_) => AppsPage(device: widget.device),
              ),
            );
          }),
        item(text.readAgain, _library.read),
      ],
    );
  }

  Widget _views() {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
      child: SizedBox(
        width: double.infinity,
        child: SegmentedButton<View>(
          showSelectedIcon: false,
          segments: [
            ButtonSegment(value: View.cloud, label: Text(text.cloud)),
            ButtonSegment(value: View.boxes, label: Text(text.boxes)),
            ButtonSegment(value: View.tree, label: Text(text.tree)),
          ],
          selected: {_library.view},
          onSelectionChanged: (views) => _library.show(view: views.first),
        ),
      ),
    );
  }

  Widget _list() {
    final rows = _library.rows;
    final isReading = _library.status == Status.reading;
    final notes = [
      if (_library.unreadable > 0) text.unreadable(_library.unreadable),
      if (_library.unknownSizes > 0) text.unknownSizes(_library.unknownSizes),
      if (rows.length >= Library.maxRows) text.onlyLargest(rows.length),
    ];
    return Column(
      children: [
        if (!isReading) _types(),
        const Divider(height: 1),
        Expanded(
          child: isReading
              ? const Center(child: CircularProgressIndicator.adaptive())
              : ListView(
                  padding: EdgeInsets.only(
                    bottom: MediaQuery.paddingOf(context).bottom + 8,
                  ),
                  children: [
                    if (_library.isPhotos && _library.access == Access.limited)
                      ListTile(
                        title: Text(text.limited),
                        trailing: TextButton(
                          onPressed: () async {
                            await widget.device.changePhotos();
                            await _library.read();
                          },
                          child: Text(text.change),
                        ),
                      ),
                    if (rows.isEmpty)
                      Padding(
                        padding: const EdgeInsets.all(24),
                        child: Text(text.nothingHere),
                      ),
                    for (final row in rows)
                      EntryRow(
                        row,
                        key: ValueKey(row.id),
                        library: _library,
                        onOpen: () => _open(row),
                      ),
                    for (final note in notes)
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
                        child: Text(note, style: const TextStyle(color: quiet)),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  /// What the colours mean. A tap shows only one of them.
  Widget _types() {
    final types = _library.scene?.types ?? const [];
    final present = [
      for (final (i, bytes) in types.indexed)
        if (bytes > 0) i,
    ]..sort((a, b) => types[b].compareTo(types[a]));
    if (present.length < 2) return const SizedBox.shrink();
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
      child: Row(
        spacing: 8,
        children: [
          for (final type in present)
            FilterChip(
              showCheckmark: false,
              avatar: CircleAvatar(
                radius: 6,
                backgroundColor: typeColors[type],
              ),
              label: Text('${text.type(type)}  ${text.size(types[type])}'),
              selected: _library.type == type,
              onSelected: (_) => _library.chooseType(type),
            ),
        ],
      ),
    );
  }

  Widget _marks() {
    return Material(
      color: raised,
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(4, 8, 16, 8),
          child: Row(
            children: [
              IconButton(
                onPressed: _library.isDeleting ? null : _library.clearMarks,
                tooltip: text.clear,
                icon: const Icon(Icons.close),
              ),
              Expanded(
                child: Text(
                  '${text.marked(_library.marked.length)}, ${text.size(_library.markedBytes)}',
                ),
              ),
              FilledButton(
                onPressed: _library.isDeleting ? null : _delete,
                child: Text(_library.isDeleting ? text.deleting : text.review),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

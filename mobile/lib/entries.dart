import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'device.dart';
import 'engine.dart';
import 'library.dart' hide View;
import 'style.dart';
import 'text.dart' as text;

/// A small picture of a file, or the colour of its type.
class Preview extends StatefulWidget {
  const Preview(
    this.entry, {
    super.key,
    required this.device,
    this.pixels = 160,
  });

  final Entry entry;
  final Device device;
  final int pixels;

  @override
  State<Preview> createState() => _PreviewState();
}

class _PreviewState extends State<Preview> {
  late Future<Uint8List?> _image = _load();

  Future<Uint8List?> _load() async {
    // Only videos and images have something to show.
    if (widget.entry.type > 1) return null;
    try {
      return await widget.device.preview(widget.entry, widget.pixels);
    } on Object catch (error) {
      debugPrint('No preview: $error');
      return null;
    }
  }

  @override
  void didUpdateWidget(Preview old) {
    super.didUpdateWidget(old);
    if (old.entry.id != widget.entry.id) _image = _load();
  }

  @override
  Widget build(BuildContext context) {
    final color = typeColors[widget.entry.type];
    final icon = widget.entry.isFolder
        ? const Icon(Icons.folder_outlined, color: quiet)
        : Center(child: CircleAvatar(radius: 7, backgroundColor: color));
    return ColoredBox(
      color: const Color(0xFF262626),
      child: FutureBuilder(
        future: _image,
        builder: (context, image) => switch (image.data) {
          final data? => Image.memory(
            data,
            fit: widget.pixels > 400 ? BoxFit.contain : BoxFit.cover,
            gaplessPlayback: true,
            errorBuilder: (_, _, _) => icon,
          ),
          null => icon,
        },
      ),
    );
  }
}

class EntryRow extends StatelessWidget {
  const EntryRow(
    this.entry, {
    super.key,
    required this.library,
    required this.onOpen,
  });

  final Entry entry;
  final Library library;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final details = [
      if (entry.isFolder) text.files(entry.files),
      if (!entry.isFolder) text.date(context, entry.modified),
      if (!entry.isFolder) entry.parent,
    ].where((t) => t.isNotEmpty).join(', ');
    final isMarked = library.marked.containsKey(entry.id);
    return ListTile(
      onTap: onOpen,
      contentPadding: const EdgeInsets.only(left: 16, right: 4),
      leading: ClipRRect(
        borderRadius: BorderRadius.circular(6),
        child: SizedBox.square(
          dimension: 48,
          child: Preview(entry, device: library.device),
        ),
      ),
      title: Text(entry.name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text(details, maxLines: 1, overflow: TextOverflow.ellipsis),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            text.size(entry.bytes),
            style: Theme.of(context).textTheme.bodyMedium
                ?.copyWith(fontFeatures: const [FontFeature.tabularFigures()]),
          ),
          if (entry.isFolder)
            const SizedBox(width: 48, child: Icon(Icons.chevron_right))
          else
            Checkbox(
              value: isMarked,
              semanticLabel: isMarked ? text.unmark : text.mark,
              onChanged: (_) => library.toggle(entry),
            ),
        ],
      ),
    );
  }
}

/// Room for the bar at the lower edge of the screen.
double _bottom(BuildContext context) =>
    MediaQuery.viewPaddingOf(context).bottom;

/// A file from close up.
Future<void> showEntry(BuildContext context, Library library, Entry entry) {
  return showModalBottomSheet(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) {
      final isMarked = library.marked.containsKey(entry.id);
      void toggle() {
        library.toggle(entry);
        Navigator.pop(context);
      }

      final details = [
        text.size(entry.bytes),
        text.date(context, entry.modified),
      ].where((t) => t.isNotEmpty).join(', ');
      return SingleChildScrollView(
        padding: EdgeInsets.fromLTRB(20, 0, 20, 16 + _bottom(context)),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (entry.type <= 1)
              Padding(
                padding: const EdgeInsets.only(bottom: 16),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(10),
                  child: SizedBox(
                    height: MediaQuery.sizeOf(context).height * 0.42,
                    child: Preview(entry, device: library.device, pixels: 1200),
                  ),
                ),
              ),
            Text(entry.name, style: Theme.of(context).textTheme.titleLarge),
            const SizedBox(height: 4),
            Text(details),
            const SizedBox(height: 4),
            Text(
              entry.asset == null ? entry.path : entry.parent,
              style: const TextStyle(color: quiet),
            ),
            const SizedBox(height: 20),
            if (isMarked)
              OutlinedButton(onPressed: toggle, child: Text(text.unmark))
            else
              FilledButton(onPressed: toggle, child: Text(text.mark)),
          ],
        ),
      );
    },
  );
}

/// Shows everything that is marked once more. True if the user wants to delete it.
Future<bool> confirmDeletion(BuildContext context, Library library) async {
  final entries = library.marked.values.toList()
    ..sort((a, b) => b.bytes.compareTo(a.bytes));
  final answer = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) => ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(context).height * 0.86,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 20),
            child: Text(
              text.question(entries.length, library.isPhotos),
              style: Theme.of(context).textTheme.titleLarge,
            ),
          ),
          Flexible(
            child: ListView.builder(
              shrinkWrap: true,
              padding: const EdgeInsets.symmetric(vertical: 12),
              itemCount: entries.length,
              itemBuilder: (context, i) => ListTile(
                contentPadding: const EdgeInsets.symmetric(horizontal: 20),
                leading: ClipRRect(
                  borderRadius: BorderRadius.circular(6),
                  child: SizedBox.square(
                    dimension: 48,
                    child: Preview(entries[i], device: library.device),
                  ),
                ),
                title: Text(
                  entries[i].name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
                subtitle: Text(
                  entries[i].asset == null
                      ? entries[i].path
                      : entries[i].parent,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                trailing: Text(text.size(entries[i].bytes)),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 4, 20, 16),
            child: Text(
              library.isPhotos ? text.photosNote : text.filesNote,
              style: const TextStyle(color: quiet),
            ),
          ),
          Padding(
            padding: EdgeInsets.fromLTRB(20, 0, 20, 16 + _bottom(context)),
            child: OverflowBar(
              spacing: 12,
              overflowSpacing: 8,
              alignment: MainAxisAlignment.end,
              children: [
                OutlinedButton(
                  onPressed: () => Navigator.pop(context, false),
                  child: Text(text.cancel),
                ),
                FilledButton(
                  onPressed: () => Navigator.pop(context, true),
                  child: Text(text.delete(library.markedBytes)),
                ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
  return answer ?? false;
}

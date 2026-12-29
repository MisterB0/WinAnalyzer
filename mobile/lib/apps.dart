import 'package:material_ui/material_ui.dart';

import 'device.dart';
import 'style.dart';
import 'text.dart' as text;

/// The size of all apps. Only the system itself can delete them or their data.
class AppsPage extends StatefulWidget {
  const AppsPage({super.key, required this.device});

  final Device device;

  @override
  State<AppsPage> createState() => _AppsPageState();
}

class _AppsPageState extends State<AppsPage> {
  late final AppLifecycleListener _lifecycle;
  bool? _isAllowed;
  List<InstalledApp>? _apps;
  var _failed = false;

  @override
  void initState() {
    super.initState();
    _load();
    // The user comes back from the settings, or from an app they have removed.
    _lifecycle = AppLifecycleListener(onResume: _load);
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final isAllowed = await widget.device.canReadApps();
      final apps = isAllowed ? await widget.device.apps() : null;
      apps?.sort((a, b) => b.bytes.compareTo(a.bytes));
      if (!mounted) return;
      setState(() {
        _isAllowed = isAllowed;
        _apps = apps;
        _failed = false;
      });
    } on Object catch (error) {
      debugPrint('$error');
      if (mounted) setState(() => _failed = true);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(text.apps)),
      body: SafeArea(child: _body()),
    );
  }

  Widget _body() {
    if (_failed) {
      return Explanation(
        body: text.cannotRead,
        action: text.tryAgain,
        onPressed: _load,
      );
    }
    if (_isAllowed == false) {
      return Explanation(
        body: text.appsWhy,
        action: text.allowFiles,
        onPressed: widget.device.requestApps,
      );
    }
    final apps = _apps;
    if (apps == null) {
      return const Center(child: CircularProgressIndicator.adaptive());
    }
    return ListView.builder(
      itemCount: apps.length + 1,
      itemBuilder: (context, i) {
        if (i == 0) {
          return Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
            child: Text(text.appsHint, style: const TextStyle(color: quiet)),
          );
        }
        final app = apps[i - 1];
        return ListTile(
          onTap: () => widget.device.openApp(app.id),
          leading: SizedBox.square(
            dimension: 40,
            child: app.icon == null
                ? const Icon(Icons.android, color: quiet)
                : Image.memory(app.icon!, gaplessPlayback: true),
          ),
          title: Text(app.name, maxLines: 1, overflow: TextOverflow.ellipsis),
          trailing: Text(
            text.size(app.bytes),
            style: Theme.of(context).textTheme.bodyMedium,
          ),
        );
      },
    );
  }
}

/// Says what is needed, with one button to get there.
class Explanation extends StatelessWidget {
  const Explanation({
    super.key,
    this.title,
    required this.body,
    required this.action,
    required this.onPressed,
    this.secondAction,
    this.onSecond,
  });

  final String? title;
  final String body;
  final String action;
  final VoidCallback onPressed;
  final String? secondAction;
  final VoidCallback? onSecond;

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    return SingleChildScrollView(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (title case final title?) ...[
            Text(title, style: texts.headlineMedium),
            const SizedBox(height: 16),
          ],
          Text(body, style: texts.bodyLarge?.copyWith(color: quiet)),
          const SizedBox(height: 28),
          FilledButton(onPressed: onPressed, child: Text(action)),
          if (secondAction case final second?) ...[
            const SizedBox(height: 12),
            OutlinedButton(onPressed: onSecond, child: Text(second)),
          ],
        ],
      ),
    );
  }
}

import 'package:material_ui/material_ui.dart';

import 'device.dart';
import 'home.dart';
import 'style.dart';

void main() => runApp(WinAnalyzer(device: Device()));

class WinAnalyzer extends StatelessWidget {
  const WinAnalyzer({super.key, required this.device});

  final Device device;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'WinAnalyzer',
      theme: theme(),
      supportedLocales: const [Locale('en'), Locale('de')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: Home(device: device),
    );
  }
}

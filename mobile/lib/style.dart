import 'package:material_ui/material_ui.dart';

const line = Color(0xFF5C5C5C);
const raised = Color(0xFF1C1C1C);
const quiet = Color(0xFFB4B4B4);

/// The same colours as in the Windows app, in the order of FileType in the Rust part.
const typeColors = [
  Color(0xFFF0447A),
  Color(0xFFFFB31A),
  Color(0xFF4F7DFF),
  Color(0xFF1FC7A4),
  Color(0xFFB56CF0),
  Color(0xFFFF7A3D),
  Color(0xFFC9E04A),
  Color(0xFFA3B1BB),
];

/// Black and white. Colour belongs to the file types.
ThemeData theme() {
  const scheme = ColorScheme.dark(
    surface: Colors.black,
    surfaceContainerLow: raised,
    surfaceContainer: raised,
    surfaceContainerHigh: raised,
    onSurfaceVariant: quiet,
    primary: Colors.white,
    onPrimary: Colors.black,
    secondaryContainer: Color(0xFF3D3D3D),
    onSecondaryContainer: Colors.white,
    outline: line,
    outlineVariant: Color(0xFF2E2E2E),
  );
  const shape = RoundedRectangleBorder(
    borderRadius: BorderRadius.all(Radius.circular(10)),
  );
  const padding = EdgeInsets.symmetric(horizontal: 18, vertical: 12);
  return ThemeData(
    colorScheme: scheme,
    scaffoldBackgroundColor: Colors.black,
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        shape: shape,
        padding: padding,
        minimumSize: const Size(48, 48),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        shape: shape,
        padding: padding,
        minimumSize: const Size(48, 48),
        side: const BorderSide(color: line),
      ),
    ),
    snackBarTheme: const SnackBarThemeData(
      backgroundColor: Colors.white,
      contentTextStyle: TextStyle(color: Colors.black),
      behavior: SnackBarBehavior.floating,
    ),
    bottomSheetTheme: const BottomSheetThemeData(
      backgroundColor: raised,
      showDragHandle: true,
    ),
  );
}

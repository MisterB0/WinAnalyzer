/// All texts, in German and English.
library;

import 'dart:ui';

import 'package:material_ui/material_ui.dart';

bool get _german => PlatformDispatcher.instance.locale.languageCode == 'de';

String _pick(String german, String english) => _german ? german : english;

String number(int n) {
  final digits = '$n';
  final out = StringBuffer();
  for (var i = 0; i < digits.length; i++) {
    if (i > 0 && (digits.length - i) % 3 == 0) out.write(_german ? '.' : ',');
    out.write(digits[i]);
  }
  return '$out';
}

/// Like the settings of both systems: 1 GB is a billion bytes.
String size(int bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  var value = bytes.toDouble();
  var unit = 0;
  while (value >= 999.5 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  final text = value.toStringAsFixed(unit > 0 && value < 9.95 ? 1 : 0);
  return '${_german ? text.replaceAll('.', ',') : text} ${units[unit]}';
}

String date(BuildContext context, int seconds) => seconds == 0
    ? ''
    : MaterialLocalizations.of(context)
          .formatShortDate(DateTime.fromMillisecondsSinceEpoch(seconds * 1000));

/// In the order of FileType in the Rust part.
String type(int index) => _pick(
  const [
    'Videos',
    'Bilder',
    'Spieldaten',
    'Programme',
    'Dokumente',
    'Audio',
    'Archive',
    'Sonstiges',
  ][index],
  const [
    'Videos',
    'Images',
    'Game data',
    'Programs',
    'Documents',
    'Audio',
    'Archives',
    'Other',
  ][index],
);

/// Kinds of photos, as ios/Runner/Device.swift calls them.
String group(String key) => switch (key) {
  'videos' => _pick('Videos', 'Videos'),
  'slow' => _pick('Zeitlupen', 'Slo-mo'),
  'screenshots' => _pick('Bildschirmfotos', 'Screenshots'),
  'live' => _pick('Live Photos', 'Live Photos'),
  'panoramas' => _pick('Panoramen', 'Panoramas'),
  'bursts' => _pick('Serienbilder', 'Bursts'),
  _ => _pick('Fotos', 'Photos'),
};
String get noDate => _pick('Ohne Datum', 'No date');

String files(int n) => _pick(
  n == 1 ? '1 Datei' : '${number(n)} Dateien',
  n == 1 ? '1 file' : '${number(n)} files',
);
String photos(int n) => _pick(
  n == 1 ? '1 Aufnahme' : '${number(n)} Aufnahmen',
  n == 1 ? '1 item' : '${number(n)} items',
);
String reading(String count) => _pick('$count gelesen …', '$count read …');

String get cloud => _pick('Wolke', 'Cloud');
String get boxes => _pick('Boxen', 'Boxes');
String get tree => _pick('Baum', 'Tree');
String get newer => _pick('Neu', 'New');
String get older => _pick('Alt', 'Old');
String get picture => _pick(
  'Bild aller Dateien als Punkte. Die Liste darunter enthält die größten.',
  'Picture of all files as points. The list below contains the largest.',
);

String get photoLibrary => _pick('Fotos und Videos', 'Photos and videos');
String get phoneFiles => _pick('Dateien', 'Files');
String get apps => _pick('Apps', 'Apps');
String get chooseFolder => _pick('Ordner auswählen', 'Choose a folder');
String get readAgain => _pick('Neu einlesen', 'Read again');
String get source => _pick('Was wird gezeigt?', 'What to show');
String get up => _pick('Eine Ebene höher', 'One level up');

String get startPhotos => _pick(
  'Sieh, welche Fotos und Videos deinen Speicher füllen',
  'See which photos and videos fill your storage',
);
String get startPhotosWhy => _pick(
  'Jede Aufnahme wird ein Punkt. Was du nicht mehr brauchst, markierst und löschst du. Alles bleibt auf deinem iPhone.\n\nAndere Apps kann hier niemand zeigen, das lässt Apple nicht zu. Ihre Größe steht in den Einstellungen unter „Allgemein“, „iPhone-Speicher“.',
  'Every item becomes a point. Mark what you no longer need and delete it. Everything stays on your iPhone.\n\nNo app may show you other apps, Apple does not allow it. You find their size in Settings under General, iPhone Storage.',
);
String get allowPhotos => _pick('Fotos freigeben', 'Allow access to photos');
String get startFiles => _pick(
  'Sieh, welche Dateien deinen Speicher füllen',
  'See which files fill your storage',
);
String get startFilesWhy => _pick(
  'Jede Datei wird ein Punkt. Was du nicht mehr brauchst, markierst und löschst du. Alles bleibt auf deinem Gerät.\n\nDafür braucht die App den Zugriff auf alle Dateien. Schalte ihn auf der nächsten Seite ein und komm dann zurück.',
  'Every file becomes a point. Mark what you no longer need and delete it. Everything stays on your device.\n\nThis needs access to all files. Turn it on on the next page, then come back.',
);
String get allowFiles => _pick('Zugriff einschalten', 'Turn on access');
String get openSettings => _pick('Einstellungen öffnen', 'Open settings');
String get deniedPhotos => _pick(
  'Der Zugriff auf Fotos ist ausgeschaltet. Du kannst ihn in den Einstellungen einschalten.',
  'Access to photos is turned off. You can turn it on in Settings.',
);
String get limited => _pick(
  'Du siehst nur die Fotos, die du freigegeben hast.',
  'You only see the photos that you have shared.',
);
String get change => _pick('Ändern', 'Change');
String unknownSizes(int n) =>
    _pick('${photos(n)} ohne bekannte Größe', '${photos(n)} of unknown size');
String unreadable(int n) => _pick(
  n == 1
      ? '1 Ordner war nicht lesbar'
      : '${number(n)} Ordner waren nicht lesbar',
  n == 1
      ? '1 folder could not be read'
      : '${number(n)} folders could not be read',
);

String get nothingHere =>
    _pick('Hier ist nichts zu finden.', 'There is nothing here.');
String get cannotRead => _pick(
  'Das ließ sich nicht lesen. Versuch es noch einmal.',
  'This could not be read. Try again.',
);
String get tryAgain => _pick('Noch einmal versuchen', 'Try again');
String onlyLargest(int n) => _pick(
  'Das sind die ${number(n)} größten.',
  'These are the ${number(n)} largest.',
);

String get mark => _pick('Zum Löschen markieren', 'Mark for deletion');
String get unmark => _pick('Markierung entfernen', 'Remove mark');
String marked(int n) => _pick('${number(n)} markiert', '${number(n)} marked');
String get clear => _pick('Markierungen aufheben', 'Remove all marks');
String get review => _pick('Prüfen', 'Review');

String question(int n, bool isPhotos) => _pick(
  '${isPhotos ? photos(n) : files(n)} löschen?',
  'Delete ${isPhotos ? photos(n) : files(n)}?',
);
String get photosNote => _pick(
  'Dein iPhone fragt gleich noch einmal nach. Danach liegen die Aufnahmen etwa 30 Tage in „Zuletzt gelöscht“ und belegen so lange weiter Platz. Mit iCloud-Fotos verschwinden sie auch von deinen anderen Geräten.',
  'Your iPhone will ask once more. The items then stay in Recently Deleted for about 30 days and keep using space until then. With iCloud Photos, they also disappear from your other devices.',
);
String get filesNote => _pick(
  'Das lässt sich nicht rückgängig machen. Einen Papierkorb gibt es hier nicht.',
  'This cannot be undone. There is no recycle bin.',
);
String delete(int bytes) =>
    _pick('${size(bytes)} löschen', 'Delete ${size(bytes)}');
String get cancel => _pick('Abbrechen', 'Cancel');
String get keep => _pick('Behalten', 'Keep');
String get deleting => _pick('Wird gelöscht …', 'Deleting …');
String deleted(int bytes) =>
    _pick('${size(bytes)} gelöscht', '${size(bytes)} deleted');
String partlyDeleted(int n, int all) => _pick(
  '${number(n)} von ${number(all)} gelöscht. Der Rest hat sich geändert oder ist gesperrt.',
  '${number(n)} of ${number(all)} deleted. The others have changed or are locked.',
);
String get notDeleted =>
    _pick('Nichts wurde gelöscht.', 'Nothing was deleted.');

String get appsWhy => _pick(
  'Android zeigt die Größe deiner Apps nur mit dem Nutzungsdatenzugriff. Schalte ihn auf der nächsten Seite für WinAnalyzer ein und komm dann zurück.',
  'Android only shows the size of your apps with usage access. Turn it on for WinAnalyzer on the next page, then come back.',
);
String get appsHint => _pick(
  'Tippe auf eine App, um sie zu deinstallieren oder ihren Speicher zu leeren.',
  'Tap an app to uninstall it or to clear its storage.',
);

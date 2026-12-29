# WinAnalyzer für iPhone und Android

Freigegeben am 29.12.2026 ("setze es so um, wie es für dich am besten ist"). Ziel-iPhone: iOS 27.

## Zweck
Auf dem Handy schnell sehen, was viel Platz belegt, und es sicher löschen. Erster Nutzer: ein Freund mit iPhone, der die App selbst über Xcode aufspielt.

## Was die Systeme erlauben
- iPhone: Fotomediathek (PhotoKit) und Ordner, die man selbst auswählt. Andere Apps bleiben unsichtbar.
- Android: gemeinsamer Speicher mit "Zugriff auf alle Dateien", App-Größen mit "Nutzungsdatenzugriff". Daten anderer Apps kann die App nicht löschen, nur deren Systemseite öffnen.

## Ansätze
1. **Flutter und vorhandener Rust-Kern (gewählt):** Ansichten sind fertig und getestet, eine Oberfläche für beide Systeme. Preis: eine kleine C-Schnittstelle.
2. Nur Dart: einfacher zu bauen, aber alle Ansichten neu.
3. Zwei native Apps: beste Einbindung, doppelte Arbeit.

## Aufbau
- `crates/core`: läuft auch ohne Windows. Windows-Teile (`win`, `guard`, `survey`) nur dort.
- `crates/mobile`: C-Schnittstelle. Eine Sitzung hält den Baum, berechnet Ansichten, bewegt Punkte von alt nach neu, projiziert sie und findet den angetippten Punkt.
- `mobile/`: Flutter-App. `hook/build.dart` baut den Rust-Teil für jedes Ziel, ohne Handarbeit in Xcode oder Gradle.
- Swift und Kotlin: nur Freigaben, Fotos lesen und löschen, Vorschaubilder, App-Größen.

## Oberfläche
- Schwarz, weiße Schrift, graue Linien. Farbe nur für Dateitypen. Systemschrift, folgt der eingestellten Schriftgröße.
- Oben das Bild (drehen mit einem Finger, zoomen und schieben mit zwei, antippen), unten die Liste der größten Einträge in Daumennähe.
- Drei Ansichten: Wolke (Start), Boxen, Baum. Auf dem iPhone sind die "Ordner" der Mediathek Aufnahmeart und Jahr.
- Vormerken in Bild und Liste, dann einmal prüfen und zusammen löschen.
- Deutsch und Englisch nach Systemsprache.

## Löschen
- Nur einzelne Dateien und Fotos, nie Ordner.
- Vorher immer: Vorschau, Anzahl, Größe, und ob es endgültig ist.
- Dateien: Größe und Änderungszeit müssen noch stimmen, sonst wird nicht gelöscht.
- iPhone-Fotos: Das System fragt zusätzlich, danach liegen sie in "Zuletzt gelöscht".
- Danach verschwindet nur aus dem Bild, was wirklich weg ist.

## Nicht dabei
KI-Knöpfe, Duplikatsuche, Cloud-Speicher, 2D-Umschaltung, Einstellungen, Tablets als eigenes Layout.

# Aktionen und Einstellungen vor Version 0.1

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Dateien und Ordner direkt aus der App öffnen, in den Papierkorb legen, endgültig löschen oder eine KI um Hilfe beim Deinstallieren bitten. Dazu Einstellungen mit umschaltbarer Sprache.

Das ändert das Nicht-Ziel „Löschen“ aus dem Design auf Wunsch des Nutzers.

## Regeln für das Löschen
- Nur nach Ende des Scans, nie die gescannte Wurzel.
- Vorher immer ein Dialog mit vollem Pfad, Größe und Dateizahl. Für den Papierkorb abschaltbar, für endgültiges Löschen nicht. Dort muss zusätzlich ein Haken gesetzt werden.
- Gesperrt sind Laufwerke, Windows, Programm- und Benutzerordner selbst und alles, was sie enthält. Der Kern prüft das beim Löschen noch einmal, unabhängig von der Oberfläche.
- Hinweis bei Programmordnern (besser deinstallieren) und bei OneDrive (verschwindet auch in der Cloud).
- Passt etwas nicht in den Papierkorb, fragt Windows nach. Es wird nie stillschweigend endgültig gelöscht.
- Links und Junctions: Nur der Link wird entfernt, nie sein Ziel.
- Danach wird geprüft, was wirklich weg ist. Erst dann ändert sich die Anzeige.

## KI-Hilfe
| Auswahl | Weg |
|---|---|
| Claude | `claude://claude.ai/new?q=`, ohne Claude-App `https://claude.ai/new?q=` |
| Claude Code | `claude://code/new?q=`, kann selbst am PC arbeiten |
| ChatGPT | `https://chatgpt.com/?q=` |

Die App schickt selbst nichts. Sie öffnet einen Link, der den Pfad und die Größe enthält. Bei Browser-Links liegt der Text auch in der Zwischenablage. Der Text ist einstellbar, `{path}` und `{size}` werden ersetzt.

## Einstellungen
Sprache (Windows, Deutsch, Englisch), KI, KI-Text, Startansicht, 2D/3D, Animationen, Punktzahl, Nachfrage beim Papierkorb. Gespeichert unter `%APPDATA%\WinAnalyzer`.

## Review Focus
1. Kann irgendein Weg etwas anderes löschen als das im Dialog Gezeigte? (Auswahl wechselt, Datei inzwischen ersetzt, Groß-/Kleinschreibung, 8.3-Namen, Junction im Pfad, `file.htm` mit Ordner `file_files`)
2. Schutzliste umgehen: `C:\WINDOWS`, `C:\Windows\.`, anderer Weg über eine Junction, Unterordner von Windows
3. Abbruch im Windows-Dialog, Datei in Benutzung, teilweise gelöschter Ordner: Anzeige bleibt wahr
4. Namen mit `&`, `#`, `%`, Umlauten und Zeilenumbruch im KI-Link
5. Beschädigte oder alte Einstellungsdatei: App startet mit Standardwerten

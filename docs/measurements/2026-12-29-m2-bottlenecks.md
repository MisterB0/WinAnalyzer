# Meilenstein 2: Messungen, Zwischenstand

Stand: 29.12.2026. **Der Vergleich mit WinDirStat und WizTree fehlt noch.**

## Rechner
Intel Core i5-12400F (6 Kerne, 12 Threads), 16 GB RAM, NVMe-SSD, Windows 11, Defender-Echtzeitschutz an, ohne Adminrechte.

**Einschränkung:** Während der Messungen lief ein anderes Programm, das 5 bis 6 der 12 logischen Kerne belegte. Absolute Zeiten sind deshalb nicht belastbar und werden nicht veröffentlicht. Verhältnisse aus abwechselnden Läufen sind Hinweise, keine Endergebnisse.

## Wohin die Zeit geht
Ein Ordner in `C:\Windows` (warmer Cache, ein Thread, 7.364 Ordner, je 3 Durchgänge, Bereich in Mikrosekunden):

| Schritt | Win32, wie im Scanner | NT-Funktionen, relativ zum Elternordner |
|---|---|---|
| Öffnen | 35-40 | 33-41 |
| Erste Abfrage | 15-18 | 16-20 |
| Letzte Abfrage („nichts mehr da“) | 14 | 14-15 |
| Schließen | 11-12 | 11-13 |
| Summe | 75-84 | 73-88 |

`FindFirstFileExW` liegt mit 73-92 gleichauf. Den Baum aufzubauen kostet unter 1 Mikrosekunde je Ordner.

## Ergebnisse
1. **Der Engpass ist Windows, nicht unser Code.** Die Zeit hängt vor allem an der Zahl der Ordner, kaum an der Zahl der Dateien.
2. **Andere Windows-Funktionen helfen nicht.** Alle drei Wege sind gleich schnell.
3. **Die Übergabe zwischen den Threads bremst nicht.** Der Scanner war so schnell wie ein Testprogramm, das eine fertige Ordnerliste nur öffnet, liest und schließt (6 Threads: 6,0 und 8,5 s gegen 6,5 und 11,5 s).
4. **Mehr Threads als echte Kerne brachten unter Last nichts Erkennbares.** Auf ruhigem Rechner nachmessen, erst danach den Standardwert ändern.

## Was etwas bringen könnte
- **Letzte Abfrage einsparen**, wenn im Puffer noch viel Platz war: bis etwa 17 % weniger Zeit je Ordner. Risiko: Netzlaufwerke dürfen Teilergebnisse liefern, also nur für lokales NTFS.
- **MFT direkt lesen:** Umgeht das Öffnen der Ordner ganz. Einziger Weg zu deutlich mehr Tempo, braucht aber Adminrechte.

## Noch offen
Auf ruhigem Rechner `scripts/compare.ps1` mit aktuellem WinDirStat und WizTree ausführen, einmal ohne und einmal mit Adminrechten, dazu die Thread-Zahlen neu messen.

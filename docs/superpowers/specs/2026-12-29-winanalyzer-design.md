# WinAnalyzer: Design der Rust-Version

Stand: 29.12.2026. Status: **freigegeben**

Mit **[V]** markierte Punkte sind Vorschläge von Claude, die mit dem Dokument freigegeben wurden. Alles andere stammt aus dem Gespräch oder aus dem freigegebenen Prototyp.

## 1. Worum es geht

WinAnalyzer zeigt, was auf einem Windows-Laufwerk Platz belegt. Statt einer Liste sieht man das Dateisystem als Punkte in mehreren 3D- und 2D-Ansichten. Beim Umschalten fliegen dieselben Punkte an ihren neuen Platz.

**Warum:** Bestehende Werkzeuge wirken träge und trocken. Das Projekt soll außerdem als vorzeigbares Open-Source-Projekt das GitHub-Profil stärken.

**Was es besonders macht:** Schnelle Scanner gibt es bereits (WizTree, aktuelles WinDirStat, eDirStat). Das Besondere sind die Ansichten. Tempo ist die Voraussetzung dafür.

### Ziele
- Kurz nach der Laufwerksauswahl sieht man etwas Sinnvolles, das während des Scans wächst.
- Die Oberfläche bleibt jederzeit bedienbar.
- Reinzoomen zeigt mehr Details, ohne die Festplatte erneut zu lesen.
- Man versteht ohne Anleitung, welcher Ordner wie viel Platz belegt.
- Saubere Architektur, Tests und eine gute README.

### Nicht in Version 0.1
- Dateien löschen oder verschieben
- Duplikatsuche
- MFT-Turbo, gespeicherte Scans, Live-Aktualisierung
- macOS und Linux

### Woran das Projekt scheitern würde
- Die Ansichten sehen gut aus, aber man findet den großen Ordner nicht.
- Angezeigte Größen sind falsch, ohne dass die App darauf hinweist.
- Viele Ansichten, die alle halbfertig sind.

## 2. Was der Nutzer sieht

Vorlage für Aussehen und Gefühl ist `prototype/index.html`. Sein Code wird nicht übernommen.

### Ablauf
1. **Start:** Auswahl der Laufwerke mit belegtem und freiem Platz, dazu „Ordner wählen“.
2. **Scan:** Punkte lösen sich von einer Scheibe und fliegen an ihren Platz. Größen sind als vorläufig gekennzeichnet. Der Scan lässt sich abbrechen, das bisherige Ergebnis bleibt dann als unvollständig stehen.
3. **Erkunden:** Ansicht wechseln, zoomen, Ordner öffnen, Typen hervorheben.
4. **Handeln:** Ordner oder Datei im Explorer zeigen, Pfad kopieren.

### Ansichten

| Ansicht | Darstellung | 2D |
|---|---|---|
| **Boxen** | Verschachtelte Boxen, Grundfläche entspricht dem Platz, Dateien sind Punkte darin | Blick von oben |
| **Punktwolke** | Ein Haufen je Dateityp, Tiefe zeigt das Alter (vorne neu, hinten alt) | Blick von vorn |
| **Baum** | Stamm und Äste bestehen nur aus Dateipunkten, keine Verbindungslinien. Der Baum baut sich von unten nach oben auf | Flach aufgefächert |

Regeln für den Baum:
- Astdicke wächst mit der Wurzel der Ordnergröße.
- Jeder Punkt kommt genau einmal vor.
- Hat ein Ordner selbst zu wenige Dateien für seinen Ast, rücken Dateien aus Unterordnern dorthin. Der Tooltip zeigt immer den echten Speicherort.
- Gleiche Dateitypen liegen im Ast nebeneinander und bilden farbige Stränge.

### Bedienung
- Mausrad zoomt zum Zeiger. In Boxen und Baum öffnet das den Ordner, sobald er den größten Teil des Fensters füllt. Rauszoomen schließt ihn.
- In der Punktwolke ändert Zoomen nur den Bildausschnitt.
- 3D: linke Taste dreht, rechte verschiebt. 2D: linke Taste verschiebt.
- Klick auf Punkt, Beschriftung oder Listeneintrag öffnet den Ordner. Esc geht eine Ebene zurück.
- Rechtsklick ohne Ziehen öffnet das Menü mit „Im Explorer zeigen“ und „Pfad kopieren“. **[V]**
- Seitenleiste mit größten Ordnern, in Endordnern mit größten Dateien.
- Klick auf einen Dateityp hebt nur diesen hervor.
- Einfache Namenssuche. **[V]**

### Gestaltung
- Schwarzer Hintergrund `#000000`, Text weiß, Linien und aktive Auswahl grau.
- Farbe kommt ausschließlich von den Dateitypen.
- Schrift Bahnschrift, zur Laufzeit aus Windows geladen und nicht mitgeliefert. Fehlt sie, gilt die egui-Standardschrift.
- Ist in Windows „Animationseffekte“ ausgeschaltet, springen Punkte direkt an ihr Ziel.
- Die Liste enthält alle Größen auch als Text, damit niemand auf Farbe oder 3D angewiesen ist.

### Dateitypen
Echte Laufwerke brauchen mehr Gruppen als der Prototyp. **[V]** Zuordnung über die Dateiendung:

| Gruppe | Farbe |
|---|---|
| Videos | `#f0447a` |
| Bilder | `#ffb31a` |
| Spieldaten | `#4f7dff` |
| Programme und Code | `#1fc7a4` |
| Dokumente | `#b56cf0` |
| Audio | `#ff7a3d` |
| Archive | `#c9e04a` |
| System und Sonstiges | `#a3b1bb` |

### Sprache **[V]**
Oberfläche auf Deutsch und Englisch, gewählt nach der Windows-Sprache. README und Code-Kommentare auf Englisch, damit das Projekt auf GitHub mehr Leute erreicht.

## 3. Geprüfte Wege

### Laden der Daten
| Weg | Bewertung |
|---|---|
| Erst beim Reinzoomen von der Platte lesen | Verworfen. Eine Ordnergröße ist erst bekannt, wenn alles darunter gelesen ist. Führt zu falschen Größen oder doppeltem Lesen |
| **Einmal im Hintergrund lesen, Darstellung schrittweise verfeinern** | **Gewählt** |
| MFT direkt lesen | Später, optional. Braucht Adminrechte und gilt nur für NTFS |

### Oberfläche
| Weg | Bewertung |
|---|---|
| **`eframe`/`egui` mit eigener `wgpu`-Szene** | **Gewählt.** Schlank, Menüs und Text fertig, volle Kontrolle über Punkte |
| Bevy | Mehr 3D fertig, aber viel Ballast für ein kleines Werkzeug |
| Tauri mit WebGL | Prototyp wäre übertragbar, der sichtbare Teil läge aber in JavaScript statt Rust |

### Ansichten
Zuerst wurden eine Mindmap und verschachtelte Boxen vorgeschlagen. Gewünscht waren mehrere umschaltbare 3D-Ansichten. Version 0.1 enthält die drei aus dem Prototyp, weitere folgen später.

## 4. Architektur

```
crates/core   Scan, Baum, Detailstufen, Layouts. Ohne UI und Grafikkarte testbar
crates/cli    Scan im Terminal und Messungen
crates/app    Fenster, Kamera, Zeichnen, Bedienung
```

```
Scan-Threads ──Ordnerpakete──► Baum-Thread ──fertige Szene──► UI-Thread ──► GPU
      ▲                            ▲                              │
      └────────Vorrang─────────────┴──Fokus, Ansicht, Budget──────┘
```

- Der **Baum-Thread** besitzt die Daten allein. Er berechnet auch Detailstufe und Layout.
- Der **UI-Thread** wartet nie auf ihn. Er zeigt die letzte fertige Szene, eine neuere ersetzt eine ältere.
- Während des Scans entsteht höchstens etwa fünfmal pro Sekunde eine neue Szene.

### Scanner
- Eine Aufgabe ist ein Ordner. Mehrere Threads arbeiten eine gemeinsame Warteschlange ab.
- Gelesen wird mit `GetFileInformationByHandleEx` und `FileIdBothDirectoryInfo` in großen Puffern. Das liefert Name, logische Größe, belegten Platz, Änderungsdatum, Attribute und Datei-ID ohne Öffnen der einzelnen Dateien.
- Ordner im Bereich, den der Nutzer ansieht, kommen zuerst dran.
- Anbindung über `windows-sys`. `unsafe` bleibt in einem einzigen Modul.
- Die Schnittstelle liefert nur Ordnerpakete. Ein späterer MFT-Scanner kann sie ebenfalls bedienen.

### Windows-Eigenheiten
| Fall | Verhalten |
|---|---|
| Symlinks, Junctions, eingehängte Laufwerke | Anzeigen, nicht verfolgen. Erkennung über das „Name Surrogate“-Bit des Reparse-Tags |
| Andere Reparse-Points, z. B. OneDrive-Ordner | Normal lesen. Sonst würde ein ganzer OneDrive-Ordner fehlen |
| Nur online verfügbare Dateien | Zählen mit ihrem tatsächlich belegten Platz. Es darf nichts heruntergeladen werden |
| Kein Zugriff | Ordner markieren, weiter scannen, Anzahl anzeigen |
| Lange Pfade | Intern immer `\\?\`-Pfade |
| Namen mit ungültigem Unicode | Verlustfrei speichern, nur für die Anzeige ersetzen |
| Ordner verschwindet während des Scans | Überspringen und mitzählen, kein Abbruch |
| Hardlinks | Zählen in 0.1 mehrfach, Hinweis in README und App |

### Größen
- Standard ist der **belegte Platz**, denn darum geht es dem Nutzer. Die logische Größe steht im Tooltip. **[V]**
- Beim Scan eines ganzen Laufwerks zeigt die App die Differenz zur Angabe von Windows als „Nicht zugeordnet“. Dazu gehören gesperrte Ordner, Schattenkopien und Verwaltungsdaten.
- Ist die Summe durch Hardlinks größer als der belegte Platz, erscheint statt eines negativen Werts ein Hinweis.

### Datenmodell
- Flache Arrays mit `u32`-Indizes, Kinder eines Ordners liegen hintereinander.
- Namen liegen in einem gemeinsamen Puffer.
- Ordner speichern zusätzlich Summen: Größe, Dateizahl und Größe je Dateityp.
- Ein fertig gelesener Ordner addiert seine Summen auf alle übergeordneten Ordner.
- Ziel: höchstens 150 MB Arbeitsspeicher je Million Dateien.

### Detailstufen
- Je Ordner sind die größten Dateien eigene Punkte. Der Rest wird zu einem Sammelpunkt mit Anzahl und Größe.
- Öffnet man einen Ordner, teilt sich sein Sammelpunkt auf.
- Ein Punktebudget begrenzt die Gesamtzahl. Startwert 100.000, bei anhaltend langsamer Darstellung wird es schrittweise bis 20.000 gesenkt.
- Das Budget wird zuerst im geöffneten Ordner ausgegeben, danach nach Ordnergröße.
- Das gilt für alle Ansichten, auch für den Baum. Der Prototyp zeigt dort noch alle Dateien.

### Layout und Animation
- Eine Ansicht ist eine reine Funktion: sichtbarer Ausschnitt hinein, Positionen, Größen und Umrisse heraus.
- Punkte haben eine feste Kennung (Datei oder Sammelpunkt eines Ordners). So findet jeder Punkt beim Wechsel sein neues Ziel.
- Neue Punkte starten am Sammelpunkt ihres Ordners, verschwindende fliegen dorthin.
- Die Bewegung rechnet die Grafikkarte aus Start, Ziel und Zeit. Eine laufende Bewegung lässt sich jederzeit umlenken.
- Positionen werden relativ zum geöffneten Ordner an die Grafikkarte gegeben, damit tiefes Zoomen nicht zittert.

### Boxen während des Scans **[V]**
Größen sind anfangs unbekannt. Damit Boxen nicht herumspringen:
- Beim Laufwerks-Scan ist die äußere Box von Anfang an so groß wie der belegte Platz. Ein Bereich „Noch nicht gelesen“ schrumpft, während Ordner wachsen.
- Beim Scan eines einzelnen Ordners fehlt diese Zahl. Dort füllt der bisherige Stand immer die ganze Fläche.
- Die Reihenfolge der Ordner bleibt während des Scans fest, nur Flächen ändern sich, höchstens einmal pro Sekunde und animiert.
- Am Ende ordnet sich alles einmal nach Größe.

## 5. Fehler und Grenzen
- Kein Fehler in einem Ordner beendet den Scan.
- Gibt es keine nutzbare Grafikkarte, nennt eine Meldung den Grund und verweist auf die CLI.
- Die `.exe` ist anfangs nicht signiert. Die README erklärt die mögliche SmartScreen-Warnung.
- Die App liest nur und stellt keine Netzwerkverbindung her.

## 6. Tests und Messungen
- **Kern:** Tests auf echten temporären Ordnern mit Junction, langem Pfad, gesperrtem Ordner, leerem Ordner und Sonderzeichen.
- **Summen:** Elternordner ergeben immer die Summe ihrer Inhalte, egal in welcher Reihenfolge Pakete eintreffen.
- **Layouts:** Boxen liegen in ihrer Elternbox, Flächen passen zu Größen, Budget wird eingehalten, gleiche Eingabe ergibt gleiches Ergebnis.
- **OneDrive:** Manuelle Prüfung, dass ein Scan nichts herunterlädt.
- **CI:** Formatierung, Clippy, Tests und Build unter Windows.

| Messwert | Ziel |
|---|---|
| Erste Ordner sichtbar | unter 0,5 s nach Start des Scans |
| Darstellung auf dem Entwicklungsrechner | 60 Bilder/s bei 100.000 Punkten |
| Darstellung mit integrierter Grafik | mindestens 30 Bilder/s nach Anpassung des Budgets |
| Vollscan ohne Adminrechte | nicht langsamer als WinDirStat ohne Adminrechte |

Die Ziele sind Annahmen bis zur ersten Messung. Veröffentlicht werden nur eigene Messungen mit Angabe von Rechner, Dateizahl und kaltem oder warmem Cache.

## 7. Meilensteine

| Nr. | Ergebnis | Fertig, wenn |
|---|---|---|
| 1 | Kern und CLI | Ein Laufwerk wird vollständig gescannt, größte Ordner erscheinen, Tests und CI sind grün |
| 2 | Messungen | Vergleich mit WinDirStat und WizTree liegt vor, Engpässe sind bekannt |
| 3 | Boxen live | Echter Scan mit fliegenden Punkten, Zoom, 2D/3D, Seitenleiste |
| 4 | Punktwolke und Baum | Alle drei Ansichten mit Übergang, Budget greift |
| 5 | Version 0.1 | Laufwerksauswahl, Suche, Explorer-Menü, zwei Sprachen, README mit GIF, fertige `.exe` |

Danach möglich: MFT-Turbo, gespeicherte Scans, Live-Aktualisierung, weitere Ansichten wie eine Stadt oder Planeten.

Der erste Umsetzungsplan umfasst nur Meilenstein 1. Jeder weitere Meilenstein bekommt einen eigenen Plan.

## 8. Dem Umsetzer überlassen
- Zahl der Scan-Threads und Puffergrößen, per Messung
- Aufbau der Warteschlange und Umsetzung des Vorrangs
- Genaue Liste der Dateiendungen
- Aufteilung der Module innerhalb der drei Crates
- Weitere kleine Abhängigkeiten, solange sie mit der Lizenz vereinbar sind

## 9. Rahmen
- Rust Stable ab 1.95, `eframe` 0.38, Ziel `x86_64-pc-windows-msvc`, Windows 10 und 11
- Lizenz: MIT oder Apache-2.0 nach Wahl **[V]**
- Name „WinAnalyzer“ ist ein Arbeitstitel. Vor der Veröffentlichung prüfen, ob er frei ist.
- Der Prototyp bleibt als Vorlage im Ordner `prototype/`.

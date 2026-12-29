# WinAnalyzer für iPhone und Android

Zeigt jede Datei, jedes Foto und jedes Video als Punkt und löscht, was du markierst. Die App hat keinen Netzwerkcode.

| | iPhone (ab iOS 27) | Android (ab 11) |
|---|---|---|
| Fotos und Videos | ja, nach Freigabe | ja, als Dateien |
| Andere Dateien | nur Ordner, die du auswählst | gemeinsamer Speicher, nach Freigabe |
| Größe anderer Apps | nein, das erlaubt Apple nicht | ja, nach Freigabe |

## Auf das iPhone bringen

Du brauchst einen Mac, ein Kabel und eine kostenlose Apple-ID.

1. **Xcode** aus dem App Store installieren, Version 27 oder neuer. Einmal öffnen und die iOS-Unterstützung mitinstallieren lassen.
2. **Flutter** installieren, wie auf <https://docs.flutter.dev/get-started/install/macos> beschrieben. Getestet mit 3.50.2.
3. **Rust** installieren, wie auf <https://rustup.rs> beschrieben. Danach im Terminal:

   ```sh
   rustup target add aarch64-apple-ios
   ```

4. **Code holen:**

   ```sh
   git clone https://github.com/MisterB0/WinAnalyzer.git
   cd WinAnalyzer/mobile
   flutter pub get
   open ios/Runner.xcworkspace
   ```

5. **Unterschreiben:** In Xcode links auf „Runner“ klicken, dann „Signing & Capabilities“. Bei „Team“ die Apple-ID hinzufügen und auswählen. Meldet Xcode, dass die „Bundle Identifier“ vergeben ist, hänge etwas Eigenes an, zum Beispiel deinen Namen.
6. **iPhone vorbereiten:** Per Kabel anschließen und dem Computer vertrauen. Unter Einstellungen, „Datenschutz & Sicherheit“, den Entwicklermodus einschalten. Das iPhone startet dabei neu.
7. **Aufspielen:**

   ```sh
   flutter run --release
   ```

8. **Einmal vertrauen:** Beim ersten Mal auf dem iPhone unter Einstellungen, „Allgemein“, „VPN & Geräteverwaltung“, der Apple-ID vertrauen.

Mit einer kostenlosen Apple-ID läuft die App 7 Tage. Danach Schritt 7 wiederholen.

## Auf Android bringen

Mit Flutter, dem Android SDK und Rust:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd mobile
flutter run --release
```

## Gut zu wissen

- **Fotos auf dem iPhone** liegen nach dem Löschen etwa 30 Tage in „Zuletzt gelöscht“. Der Platz wird erst frei, wenn du sie dort endgültig entfernst.
- **iCloud-Fotos:** Die App zeigt die Größe der Originale. Liegen die nur in iCloud, wird auf dem iPhone weniger frei. Gelöschte Fotos verschwinden auch von deinen anderen Geräten.
- **Dateien** werden sofort endgültig gelöscht, einen Papierkorb gibt es nicht. Hat sich eine Datei seit dem Einlesen geändert, bleibt sie erhalten.

## Aufbau

- `../crates/core` liest Ordner und berechnet die Ansichten, wie in der Windows-App.
- `../crates/mobile` verbindet das mit Flutter: Kamera, Bewegung, Antippen, Löschen.
- `hook/build.dart` baut den Rust-Teil automatisch mit.
- `lib` ist die Oberfläche. Was nur das System kann, steht in `ios/Runner/Device.swift` und `android/app/src/main/kotlin/.../Device.kt`.

Prüfen: `cargo test -p winanalyzer-mobile` und in diesem Ordner `flutter test`.

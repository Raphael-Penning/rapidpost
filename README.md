# RapidPost

[![CI](https://github.com/Raphael-Penning/rapidpost/actions/workflows/ci.yml/badge.svg)](https://github.com/Raphael-Penning/rapidpost/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Raphael-Penning/rapidpost)](https://github.com/Raphael-Penning/rapidpost/releases/latest)

Ein schneller, nativer API-Client in Rust (GUI mit [iced](https://iced.rs)).

Requests bauen und senden, Collections & History, Environments mit `{{variablen}}`,
Import von Postman-Collections (v2.1) und cURL, Export als cURL und Code-Snippets.

> Eigenständige Clean-Room-Implementierung. Nicht mit Postman, Inc. verbunden.
> „Postman“ ist eine Marke der Postman, Inc.; der Name wird hier nur zur Beschreibung der Import-Kompatibilität verwendet.

## Funktionen

- Requests: GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS, Params (mit URL synchronisiert), Header, Body (Raw JSON/Text/XML/HTML/JS, x-www-form-urlencoded, form-data), Auth (Bearer, Basic, API Key)
- Response-Viewer: Status, Zeit, Größe, Pretty/Raw-Body, Header, Kopieren
- Tabs mit Ungespeichert-Markierung, Collections mit Ordnern, History (200 Einträge)
- Environments, Collection-Variablen und Globals mit `{{variable}}`-Ersetzung
- Import: cURL, Postman Collection v2.0/v2.1, Postman Environment – Export als v2.1
- Code-Snippets: cURL, HTTP, Python requests, JS fetch, Node axios, Rust reqwest, Go net/http, HTTPie
- Shortcuts: ⌘↩ Senden, ⌘S Speichern, ⌘T neuer Tab, ⌘W Tab schließen

## Installation

Fertige Builds gibt es unter [Releases](https://github.com/Raphael-Penning/rapidpost/releases/latest):

| Plattform | Datei |
|---|---|
| macOS (Apple Silicon + Intel) | `RapidPost-vX.Y.Z-macos-universal.dmg` – App in „Programme“ ziehen |
| Linux x86_64 | `rapidpost-vX.Y.Z-linux-x86_64.tar.gz` |
| Windows x86_64 | `RapidPost-vX.Y.Z-windows-x86_64.zip` |

Die Builds sind nicht notarisiert bzw. signiert. Unter macOS beim ersten Start Rechtsklick → „Öffnen“ (oder `xattr -dr com.apple.quarantine /Applications/RapidPost.app`), unter Windows „Weitere Informationen → Trotzdem ausführen“.

Lokal als macOS-App bauen und installieren:

```bash
scripts/bundle-macos.sh && ditto target/bundle/RapidPost.app /Applications/RapidPost.app
```

## Release erstellen

Version in `Cargo.toml` erhöhen, mergen, dann `git tag vX.Y.Z && git push origin vX.Y.Z` – der Release-Workflow baut alle Plattformen und veröffentlicht das GitHub-Release.

## Bauen & starten

```bash
cargo run --release
```

Daten liegen in `~/Library/Application Support/RapidPost/workspace.json` (überschreibbar mit `RAPIDPOST_DATA_DIR`).

## Tests

```bash
cargo test                                   # Unit-Tests
cargo test --lib http::network -- --ignored  # Netzwerk-Tests gegen httpbin.org
```

## Lizenz

MIT

# Abschlussbericht: Umbau des ZFS Dashboards auf Rust

Stand: 29.11.2026, Branch `dev`.

## Basis-Branch

Basis ist `main` (Stand nach dem Merge von PR #36). Einen `dev`-Branch gab es
vorher nicht; er wurde aus dem fertigen Umbau angelegt und ausschließlich
dorthin gepusht. `main` ist unverändert.

## Was umgebaut wurde

Das Backend (`rust-backend/`, Axum) war bereits in Rust. Das Frontend war
React 19 + TypeScript + Vite (ca. 18 000 Zeilen) und ist jetzt eine
Rust-Crate (`web/`, Leptos 0.8, kompiliert zu WebAssembly). Node.js wird
weder zum Bauen noch zur Laufzeit benötigt.

| Alt (React) | Neu (Rust) |
|---|---|
| `api.ts` | `web/src/api.rs` (gleiche Pfade, Methoden, JSON-Bodies, Header) |
| `App.tsx`, `Sidebar`, `NotificationContext` | `app.rs`, `components/sidebar.rs`, `notifications.rs` |
| recharts | `charts.rs` (SVG, recharts-Tickalgorithmus, monotone Kurven) |
| lucide-react | `icons.rs` + `icons_data.rs` (gleiche SVG-Pfade) |
| framer-motion | CSS-Animationen in `web/style/motion.css` |
| Tailwind / `index.css` | `web/style/app.css` (exakt das kompilierte CSS des alten Builds) |
| `utils/*`, `hooks/*` | `format.rs`, `js.rs`, `layout.rs`, `nav_storage.rs`, `module_cache.rs`, `theme.rs`, `state.rs` |
| 13 Seiten / Komponenten | `web/src/pages/*`, `web/src/components/*` |

## Checkliste (Funktionsumfang)

- [x] Login/Logout, Default-Passwort-Hinweis, Startbildschirm bei nicht erreichbarem Backend
- [x] Dashboard: anpassbare Widgets (Drag & Drop, serverseitig gespeichertes Layout), I/O-Diagramm, Pool-Karten, Physical Disks, Aktivitäts-Log, Modul-Widgets
- [x] Performance: Live-/Verlaufsdiagramme, Intervalle, Füllstandsprognose, SMART, Per-Disk-I/O
- [x] Storage Pools: anlegen, importieren, zerstören, erweitern (RAIDZ-Expansion), Disk ersetzen/entfernen, Scrub/Resilver, Einstellungen & Features, Import-Konfigurationen, Auto-Mount, Spare/Cache/Log-Geräte, SMART
- [x] Datasets & ZVOLs: Baumtabelle, Anlegen/Löschen, Eigenschaften, Rewrite mit Fortschritt, Persistent Mount
- [x] Snapshots (anlegen, löschen, Rollback) und System-Logs (Filter, Suche, Export)
- [x] Modulsystem: Store, Registries (inkl. Discovery), Installation mit Versionswahl, Updates, aktive Module, Konfiguration inkl. Secrets und Datenbank-Einstellungen, Läufe, Aktionen, eigene Tabs mit Widgets
- [x] Benachrichtigungen: Regeln, Kanäle (Webhook, Discord, Gotify, Telegram, SMTP), Log, Toasts, Benachrichtigungs-Center
- [x] Settings (alle Tabs, Navigations-Editor, Akzentfarbe, API-Keys, GitHub-Token, Advanced Mode)
- [x] Advanced: Dateisystem-Browser und Datenbank-Konsole
- [x] Nach außen unverändert: API, localStorage-Schlüssel, Umgebungsvariablen, Port 3000, Datenbankschema, Image-Name/Tags, Entrypoint, Volumes, Healthcheck

## Tests und Prüfungen

Alle Befehle laufen fehlerfrei (lokal nach `cargo clean` und in CI):

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo clippy -p zfs-dashboard-web --target wasm32-unknown-unknown -- -D warnings`
- `cargo test --workspace` – 179 Tests (Backend 25, Frontend 154)
- `cargo build --workspace --release`

Vergleich alt gegen neu (alter React-Build und neuer Rust-Build mit denselben
Mock-Daten):

- Screenshots aller 13 Seiten, Desktop 1440×900: Pixelabweichung ≤ 0,25 %;
  Mobil 390×844: ≤ 0,10 %; keine Laufzeitfehler.
- Storage Pools interaktiv: Dialoge „Pool erstellen“, „Import“, „Expand“,
  „Replace“ und Scrub-Bestätigung sind pixelgleich (0,00–0,08 %). Der komplette
  Ablauf „Pool erstellen“ (Name, RAIDZ-1, drei Disks) erzeugt dieselbe
  Befehlsvorschau und denselben `POST /api/v1/pools`-Inhalt (nur die
  Reihenfolge der JSON-Schlüssel unterscheidet sich; das Backend liest die
  Felder per Name).
- Resilver (Pool `backup`): Bestätigungsdialog pixelgleich, beide senden
  `POST /api/v1/pools/backup/resilver`. Wie im alten UI ist der Button
  deaktiviert, solange auf dem Pool ein Scrub läuft.
- Weitere Interaktionstests je Seite (Formulare, Dialoge, Drag & Drop) mit
  Vergleich der gesendeten API-Requests.

## Docker

`compose.yaml` verwendet drei Images. Gebaut wird davon nur eines:
`ghcr.io/zfs-dashboard/zfs-dashboard` (Backend + Frontend, aus dem
`Dockerfile`). `postgres:16-alpine` und `redis:7-alpine` sind unveränderte
Standard-Images ohne `build:`-Abschnitt; es gibt kein weiteres Dockerfile.

- Multi-Stage-Build nur mit Rust (`rust:1.97-alpine`, cargo-chef-Caching,
  `wasm-bindgen-cli`); Laufzeit-Image unverändert `alpine:3.20` (ZFS-2.2-ABI).
- Der Container läuft weiterhin als root (Entscheidung des Auftraggebers):
  `zpool`/`zfs`/`smartctl` brauchen `/dev/zfs` und die Disks.
- Lokal geprüft: `docker build` erfolgreich (105 MB); die **unveränderte**
  `compose.yaml` startet mit dem neu gebauten Image, alle drei Container werden
  healthy, Login über die Oberfläche und alle Seiten funktionieren ohne Fehler.
- CI (`docker-build.yml`) baut und pusht unverändert; auf `dev` entstehen die
  Tags `dev` und `sha-<kurz>`, `latest`/Version weiterhin nur auf `main`.
  Plattform weiterhin amd64.

## Abweichungen und Hinweise

- **Bundle-Größe:** 3,9 MB WebAssembly statt 1,3 MB JavaScript (eigenes
  Profil `wasm-release`: LTO, `opt-level = "z"`).
- **Optik:** X-Achsen-Beschriftungen der Diagramme werden leicht anders
  ausgedünnt; lange Y-Beschriftungen werden nicht umbrochen;
  Ausblende-Animationen entfallen.
- **JSON-Schlüsselreihenfolge:** In JSON-Ansichten (Datenbankzellen,
  Webhook-Header) und Request-Bodies sind Schlüssel alphabetisch sortiert.
- **Übernommene Altfehler** (bewusst 1:1, im Code kommentiert): GitHub-Token
  „Remove“ sendet den eingetippten Text; gesetzte Pflicht-Secrets müssen neu
  eingegeben werden; Settings-Toasts schließen sich praktisch nur per Klick.
- **Backend:** einmalig rustfmt; Clippy-Befunde ohne Verhaltensänderung
  behoben; Doctest-Namenskonflikt behoben; Wasmtime 48.0.10 und `url` 2.5.9
  (Sicherheitsmeldungen). `chrono` ist als „unmaintained“ gemeldet (keine
  Lücke) und in `deny.toml` begründet ausgenommen.
- **Bestehend, nicht neu:** Bei leerem `ZFS_SECRETS_MASTER_KEY` aus der
  Compose-Datei warnt das Backend und erzeugt einen temporären Schlüssel.

## Bauen, Testen, Starten

Siehe Abschnitt „Development“ in der `README.md`.

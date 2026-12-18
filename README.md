# RackCraft

**A native Rust rack and structured-cabling diagram designer, compatible with
Visio stencils (`.vssx`) and Excel bills of materials.**

[![CI](https://github.com/emilio-n8n/rackcraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/emilio-n8n/rackcraft/actions/workflows/ci.yml)
[![Release](https://github.com/emilio-n8n/rackcraft/actions/workflows/release.yml/badge.svg)](https://github.com/emilio-n8n/rackcraft/actions/workflows/release.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Made with Rust](https://img.shields.io/badge/made%20with-Rust-orange?logo=rust)](https://www.rust-lang.org)

RackCraft is a focused desktop alternative to Microsoft Visio for assembling
equipment in technical racks: drop in a rack, patch panels, switches, cable
managers and keystone jacks, snap them to rack units and modular apertures, fill
in manufacturer shape data, then export the inventory to Excel.

![RackCraft editing the example rack with the connector tool: stencil browser on the left, vector canvas with green ports, connector inspector on the right, PDF and Excel export in the toolbar](docs/images/rackcraft-sample.png)

It follows the layout and engineering conventions of the
[ArtCraft ecosystem](https://getartcraft.com/) (`cargo` workspace, pure-Rust
`egui`/`eframe` UI, `--sample` convention, checksum-published releases), but it
is a **community project**: it is not developed, endorsed or supported by
Storytold or the ArtCraft team.

> **Project status: 0.3.0.** Rack diagrams, network topology diagrams,
> magnetically glued cables, direct manipulation, crash-safe project recovery,
> vector PDF/Excel inventories, and Visio stencil import (`.vssx` natively,
> legacy `.vss` through bundled `vss2xhtml`, LibreOffice or a native metadata
> fallback).

## What works

- **Native, vector canvas** — infinite zoom to port level, pan, drag to place,
  select, duplicate and delete. Everything is drawn from embedded normalized
  paths, never from raster screenshots.
- **Direct manipulation** — resize with eight canvas handles (Shift keeps the
  aspect ratio) or exact millimetre fields in the inspector; arrow keys nudge
  by 1 mm (Shift: 10 mm); `Ctrl+C`/`Ctrl+V` copy and paste; lock items and
  change painter order without losing undo history. Attached cables follow
  resized items automatically.
- **Workspace controls** — Fit (including free connector anchors), zoom
  in/out and 100% reset, plus status-bar toggles for grid, magnetic snapping
  and labels for every item.
- **Stencil browser** — bundled rack, structured-cabling and generic network
  packs (including L2/L3 switches, routers, firewalls, VPN, cloud, servers,
  storage and clients); import `.vssx` libraries, vendor `.zip` archives or
  legacy `.vss` files; search by name and browse categories with thumbnail
  previews.
- **Persistent user library** — imported libraries are copied to the user
  stencil folder (`RackCraft/stencils`, override with `RACKCRAFT_LIBRARY_DIR`)
  and reloaded automatically on the next launch. An imported library can be
  removed from the browser when no longer needed.
- **Magnetic snapping** — equipment aligns to rack `U` slots and stencil
  connection points; a bright green marker confirms the glue.
- **Connectors / cables** — a dedicated connector tool (`C`) glues cables to
  ports or free canvas points, follows equipment moves, and supports labels,
  colours, straight/orthogonal routing, dashed lines and arrowheads. Moving or
  edge-clicking a cable opens its inspector.
- **Vector PDF export** — A4 landscape schematic with a project cartouche plus
  an inventory page (`Part Number | Description | Quantity`).
- **Shape data** — manufacturer, part number and product description are read
  from the stencil, while installed date, warranty expiry, location, building
  and notes are editable project fields.
- **BOM / inventory** — live grouping by part identity and quantity; export to
  a formatted `.xlsx` workbook, UTF-8 `.csv` or the PDF inventory page.
- **Vendor EMF/WMF artwork** — stencils such as Cisco Catalyst 9000 store their
  switch faces as embedded metafiles. RackCraft converts them to vector paths
  lazily on placement, so Cisco equipment renders as real switches, not blank
  rectangles.
- **Legacy `.vss`** — native OLE/CFB inspection (streams, PNG/ICO previews,
  metadata) as a fallback; `vss2xhtml` and LibreOffice are detected
  automatically. The AppImage bundles `vss2xhtml` so old industrial stencils
  work without installing LibreOffice, and a sibling `.vssx` is always preferred
  when a vendor package contains both formats.
- **Self-contained documents** — save and open `.json` files with undo/redo
  history intact during the session. Documents do not need the original stencil
  library to render or compute a BOM. Saves are atomic (temporary file, flush,
  rename).
- **Recent files and recovery** — the last ten projects appear in a Recent
  menu. Dirty work is autosaved to a crash-recovery journal in the per-user data
  directory (`RACKCRAFT_DATA_DIR` override) and offered for restore on the next
  launch; closing with unsaved changes asks to save, discard or cancel.
- **Offline samples** — five `.vssx` libraries ship in `samples/` (three
  hand-authored fixtures plus two public-domain network packs); the binary's
  `--sample` flag opens a ready-made rack.

## Quick start

Prerequisites: Rust 1.95+ and the usual Linux windowing development packages
(`libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libx11-dev`,
`libxcursor-dev`, `libxrandr-dev`, `libxi-dev`, `libgl1-mesa-dev`).

The prebuilt Linux archive is built on Ubuntu 22.04 (glibc 2.35) and needs the
runtime libraries `libxkbcommon-x11-0`, `libwayland-client0` and `libgl1`
(normally already installed on a desktop Linux system).

```bash
cargo run -p rackcraft -- --sample
```

Or launch empty and import a stencil library:

```bash
cargo run -p rackcraft
```

In the app: use **Load sample** in the toolbar, **Import stencil** to add a
library (a vendor `.zip` containing `.vssx`/`.vss` works directly), then drag a
shape from the left panel onto the rack. Use **V** for
selection and **C** to draw a cable between two ports (or free canvas points);
click a cable in selection mode to edit its label, color, routing and arrows in
the right panel. In selection mode drag the selection handles to resize, use
arrow keys to nudge (Shift for 10 mm), `Ctrl+C`/`Ctrl+V` to copy and paste,
and `F`/`G`/`S`/`L` to fit, toggle the grid, snapping or labels. Middle-drag
(or space-drag) pans; the wheel zooms under the cursor. **Inventory** shows the
BOM; **Export PDF** writes the vector schematic and inventory, and **Export
Excel** writes the `.xlsx`.

### Build for release

Release builds are produced by GitHub Actions for Linux x86_64 (tar.gz and
AppImage), Windows x86_64, macOS Apple silicon and macOS Intel. To build
locally anyway:

```bash
cargo build --release -p rackcraft
```

### Linux AppImage

Download `rackcraft-x86_64.AppImage` from the
[latest release](https://github.com/emilio-n8n/rackcraft/releases/latest), then:

```bash
chmod +x rackcraft-x86_64.AppImage
./rackcraft-x86_64.AppImage --sample
```

The AppImage is built on Ubuntu 22.04 (glibc 2.35) and runs on rolling
distributions such as Arch Linux and CachyOS. It uses the system's Wayland/X11,
Mesa and font libraries. `vss2xhtml` (libvisio-tools) is bundled inside the
AppImage, so legacy `.vss` stencils import out of the box. If FUSE 2 is
unavailable, run it with `APPIMAGE_EXTRACT_AND_RUN=1` or install `fuse2`.

## Samples

| File | Contents |
| --- | --- |
| `samples/rackcraft-datacenter.vssx` | 25U wall rack, 24-port CAT6 patch panel, 24-port switch, 1U cable manager |
| `samples/rackcraft-modular.vssx` | 24-aperture modular panel, keystone RJ45 jack |
| `samples/network-topology.vssx` | Cloud/FAI, Firewall, Router, Core Switch, Server, Workstation |
| `samples/network-2d-flat.vssx` | 14 generic network symbols (L2/L3 switch, router, firewall, NAT, load balancer, VPN, cloud, servers, fabric) |
| `samples/network-icons-misanthrop.vssx` | 126 generic network/IT symbols (Internet, VPN, access point, firewall, servers, clusters, SAN, clients, printer, UPS) |
| `samples/README.md` | fixture provenance, third-party licence and regeneration instructions |

The three RackCraft fixtures are hand-authored samples with the same XML
structure as vendor Visio stencils (masters, geometry, connections, shape
data). They are free to use under the project's licences and keep the
application fully functional offline and the test suite deterministic. The two
additional network packs are unmodified public-domain files from
`bhdicaire/visioStencils`; see [`samples/README.md`](samples/README.md) and
[`packaging/THIRD_PARTY.md`](packaging/THIRD_PARTY.md).

## Architecture

```
apps/rackcraft        native binary, --sample flag
  └── crates/ui-egui  dark egui UI: browser, canvas, connectors, BOM window
        ├── crates/io     .vssx/.vss import, xlsx/csv/vector-PDF export
        │     └── crates/engine  document, connectors, units, snap, undo, BOM, JSON
        └── (egui, eframe, rfd)
```

- `engine` is UI- and filesystem-free; all geometry is in millimetres, with
  `1 U = 44.45 mm`.
- `io` parses OPC/ZIP + Visio XML with `roxmltree`, converts master geometry to
  `kurbo` paths, extracts normalized graphics, connection points and shape
  data, imports legacy `.vss` through SVG/CFB, writes XLSX/CSV/vector PDF, and
  owns the atomic project store, recent-files list and recovery journal.
- `ui-egui` owns only presentation and interaction state. Stencil parsing is
  done by `io`, document mutations by `engine`.
- See [`AGENTS.md`](AGENTS.md) for the full contribution and environment rules,
  and [`docs/visio-format.md`](docs/visio-format.md) for the supported Visio
  subset.

To inspect a stencil from the command line:

```bash
cargo run -p rackcraft-io --example stencil_info -- samples/rackcraft-datacenter.vssx
```

To open an existing project on startup:

```bash
cargo run -p rackcraft -- --open downloads/rack.json
```

### Visio compatibility

- `.vssx` (Visio 2013+ Open XML stencil) is the primary format; vendor ZIP
  archives are opened directly and their `.vssx` is preferred over `.vss`.
- Groups, rotated/flipped shapes, lines, cubic/quadratic Béziers, ellipses,
  arcs and NURBS endpoints are flattened into normalized drawable paths.
- `Connection` rows become snap anchors; `Property`/`ShapeData` rows become
  editable shape data. Masters without glue points get four default edge
  anchors (top/right/bottom/left) so imported network icons can be cabled.
  Master icons are decoded from the embedded ICO payload for the stencil
  browser.
- Vendor faceplate art stored in `ForeignData` EMF/WMF metafiles is converted
  to vector paths lazily when an item is placed. This is what makes Cisco
  Catalyst 9000 and similar stencils render as real switches.
- Binary `.vss` is detected by its CFB signature. RackCraft tries LibreOffice
  first, then `vss2xhtml` (bundled in the AppImage), then a native OLE reader
  that recovers streams, preview icons and printable metadata. The native
  fallback is clearly labelled and never pretends to contain full Visio geometry.
  Visio for the web / desktop can also re-save a `.vss` as `.vssx` for maximum
  shape-data fidelity.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

In the constrained Cloud Shell environment, always build into `/tmp`:

```bash
export CARGO_TARGET_DIR=/tmp/cargo-target
cargo test -p rackcraft-engine -p rackcraft-io
```

CI runs the three checks above on Ubuntu. The release workflow builds all four
platform targets, packages `.tar.gz`/`.zip` archives, publishes a
`SHA256SUMS.txt` and attaches everything to the GitHub Release.

For the reusable, domain-agnostic workflow used to build this application — and
to bootstrap other native Rust desktop apps — see the
[App Factory playbook](docs/app-factory/README.md).

## Community & independence

RackCraft is an independent open-source project maintained by its contributors.
It is **not** an official ArtCraft application. “ArtCraft”, “VectorCraft”,
“Visio” and other names are trademarks of their respective owners and are used
only to describe compatibility and inspiration. Please report RackCraft issues
to this repository, not to Storytold or Microsoft.

Contributions are welcome under the MIT OR Apache-2.0 dual licence.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in this project shall be dual-licensed as
above, without any additional terms or conditions.

The Linux AppImage bundles the third-party `vss2xhtml`/libvisio conversion
libraries; their notices are in
[`packaging/THIRD_PARTY.md`](packaging/THIRD_PARTY.md).

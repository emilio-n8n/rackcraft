# Changelog

## 0.3.0 — 2026-12-18

- **Direct manipulation:** drag any of the eight selection handles to resize an
  item (hold Shift to keep the aspect ratio), or edit X/Y/width/height in the
  inspector. Connection points stay normalized and attached cables follow the
  resized item; every move and resize is one undoable snapshot.
- **Faster editing:** arrow keys nudge the selection by 1 mm (Shift: 10 mm),
  `Ctrl+C` / `Ctrl+V` copy and paste equipment, and the inspector can lock,
  unlock, bring-to-front and send-to-back items. Locked items stay selectable
  for inspection and unlock but cannot be moved, resized, reordered or deleted.
- **Workspace controls:** grid, magnetic snapping and item-label toggles in the
  status bar; zoom in/out, 100% reset and Fit; Fit now includes free connector
  anchors as well as item bounds.
- **Document safety:** project saves are atomic (temporary file, flush, rename),
  the last ten projects are remembered in a Recent menu, and unsaved work is
  autosaved to a crash-recovery journal in the per-user data directory
  (`RACKCRAFT_DATA_DIR` overrides it). The next launch offers to restore or
  discard a recovery copy, and closing the window with unsaved changes asks to
  save, discard or cancel.
- **UX polish:** clearer selection handles, locked-item warning feedback, move
  and resize cursors, editable display name, geometry controls and updated help
  and empty-state tips. Document schema remains version 2; existing 0.2.x
  projects open unchanged.
- **Architecture:** new `rackcraft-engine` editing primitives and tests
  (`ResizeHandle`, bounds/lock/z-order helpers, workspace bounds, history
  revision) and a filesystem/JSON `rackcraft-io` project store for atomic
  saves, recent files and recovery.
- **Tests:** 52 engine, 47 io and 12 UI tests, including resize geometry,
  locked-item guards, connector follow-through, atomic save/recovery parsing
  and view/zoom controls.

## 0.2.4 — 2026-12-15

- **Bundled network stencils:** added two public-domain generic network packs
  from `bhdicaire/visioStencils` — *Network 2D Flat* (14 masters: L2/L3 switch,
  router, firewall, firewall/NAT, load balancer, VPN concentrator, cloud,
  servers, fabric) and *Misanthrop Network Shapes* (126 masters: Internet, VPN,
  access point, routers, firewall, servers, clusters, SAN, clients, printer,
  UPS, database).
- **Persistent user library:** imported `.vssx`, `.vss` and `.zip` libraries
  are copied into the per-user stencil folder (`RackCraft/stencils`, or
  `RACKCRAFT_LIBRARY_DIR`) and reloaded automatically on the next launch.
  Re-importing the same file reuses the saved copy; imported libraries can be
  removed from the browser.
- **Default glue anchors:** Visio masters without `Connection` rows receive
  four edge connection points (top/right/bottom/left) so imported network icons
  can be wired with the connector tool.
- **Docs:** sample provenance, Unlicense attribution and AppImage third-party
  notices updated.

## 0.2.3 — 2026-11-30

- **Infinite workspace:** the central canvas is now an endless grid instead of
  a floating page. Large network maps and 42U+ racks can be placed anywhere,
  including negative coordinates, without a page boundary.
- **Fit to content:** Fit frames the actual item and connector bounds; it no
  longer fits the saved page.
- **Free placement:** item drop, drag and connector points are no longer
  clamped to the page. The document page size remains only for PDF export.
- **Adaptive grid:** the grid coarsens automatically at low zoom so the whole
  workspace stays readable.
- **Tests:** 44 engine, 33 io and 7 UI tests, including infinite-canvas fit.

## 0.2.2 — 2026-11-24

- **Large stencils / 42U racks:** the page grows automatically when an item is
  placed, moved or loaded past its edge. Placement is no longer clamped to the
  fixed 760 × 1420 mm canvas, so a standard 42U rack (1866.9 mm) fits and stays
  usable.
- **Fit to content:** the Fit action now frames the page union all item bounds,
  instead of the page alone.
- **Old projects:** opening a document repairs its canvas when items extend
  beyond the saved page.
- **Tests:** 44 engine tests, 33 io tests and 7 UI tests, including a 42U canvas
  regression test.

## 0.2.1 — 2026-11-22

- **Cisco/vendor EMF artwork:** Visio `.vssx` masters whose visuals live in
  `ForeignData` EMF/WMF files are now converted to normalized vector paths the
  first time they are placed. Cisco Catalyst 9000 switch faces render instead of
  plain 1U rectangles; conversion is lazy and cached per master.
- **Vendor ZIP import:** `.zip` downloads are opened directly; the contained
  `.vssx` is preferred over `.vss`, with a size-safe fallback chain.
- **Companion `.vssx`:** importing a legacy `.vss` automatically uses a sibling
  `.vssx` with the same stem when present, avoiding huge lossy conversion of
  vendor packages that ship both formats.
- **Open project from CLI:** `rackcraft --open project.json` (or a positional
  `.json` path) starts directly in an existing project.
- Import detection now records ForeignData image entries without loading
  hundreds of megabytes at import time; vector rendering happens on placement.
- Third-party notices include the Apache-2.0 `metafile` renderer.

## 0.2.0 — 2026-11-21

- **Connectors:** new document model (`Connector`, glued/free endpoints, labels,
  colours, straight/orthogonal routing, dashed lines, arrowheads), full undo/redo
  and JSON persistence. Attached endpoints follow moved equipment; deleting
  equipment detaches them at their last position.
- **Connector tool:** `V` / `C` modes, green connection-point targeting,
  click-A/click-B creation, connector inspector and deletion.
- **Vector PDF:** A4 landscape schematic with project cartouche and an inventory
  page (`Part Number | Description | Quantity`); toolbar button and `Ctrl+E`.
- **Legacy `.vss`:** automatic `vss2xhtml` and LibreOffice discovery, SVG/XHTML
  import, plus a native OLE/CFB fallback with streams, printable metadata and
  PNG/ICO previews. The Linux AppImage now bundles `vss2xhtml` and its libraries.
- **Samples:** new `network-topology.vssx` library (Cloud/FAI, Firewall, Router,
  Core Switch, Server, Workstation), four connection points per symbol.
- **Tests:** 75 tests covering connectors, PDF generation, SVG conversion,
  native CFB fallback and existing engine/io behaviour.

## 0.1.1 — 2026-11-21

- Add a self-contained x86_64 Linux **AppImage** to releases, with desktop
  metadata and a 256 px icon.
- Ship release documentation and docs images in the downloadable archives.
- Build Linux releases on Ubuntu 22.04 so the binary requires only glibc 2.35.
- Fix GitHub Release publishing permissions in the release workflow.

## 0.1.0 — 2026-11-21

Initial public MVP.

- Native Rust workspace: `engine`, `io`, `ui-egui`, `rackcraft` app.
- Visio `.vssx` parser: masters, nested geometry, Bézier/arc/NURBS endpoints,
  connection points, shape data, embedded ICO previews, `.vss` detection and
  optional LibreOffice conversion.
- Document model in millimetres with 25U/19-inch conventions, bounded undo/redo,
  self-contained JSON save/load.
- Magnetic rack-U and connection-point snapping, including modular panel
  apertures.
- Dark native egui UI: searchable stencil browser, vector canvas with zoom/pan,
  drag-and-drop placement, shape-data inspector and live BOM.
- Exports: formatted `.xlsx` and UTF-8 `.csv`.
- Offline sample rack (`--sample`) and two hand-authored `.vssx` fixture
  libraries.
- CI on every push/PR; release workflow for Linux x86_64, Windows x86_64 and
  macOS arm64/Intel with `SHA256SUMS.txt`.

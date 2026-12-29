<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo-light.svg" alt="LaserCraft" width="370">
  </picture>
</h1>

**Laser / Engraver Software for Everyone - Written in Rust.**

An open-source laser design and control app: a laser workflow with Photoshop-style image tools and Onshape-style
CAD sketching, that opens LightBurn projects and keeps all the sheets of a big project in one file.

**[Download for Linux](https://github.com/Toomanyhurdles/LaserCraft/releases/latest)** · [Many sheets, one file](#many-sheets-one-file) · [Features](#features)

> LaserCraft is a renamed fork of [BurnCraft](https://github.com/amruthwo/BurnCraft) by amruthwo, forked in December 2026.

![LaserCraft with a project of five sheets side by side. Sheet 4 has a red frame, and its name is on the green Start button](docs/screenshot.png)

## Many sheets, one file

A big project rarely fits on one sheet of material. With a separate file for every sheet, it soon gets hard to keep
track of what belongs together and what has been cut.

In LaserCraft, every sheet is an **artboard**. They lie side by side in one window, and one `.lcab` file saves them
all. The picture above is one project: five sheets of 900 × 600 mm, in one file.

* **Click a sheet to choose what burns.** It gets a red frame, and its name shows on the Start button. Only that
  sheet burns.
* **See what's done.** With a Ruida or G-code laser, a finished sheet gets a tick and the next one is selected.
  The laser never starts by itself: change the sheet, then press Start.
* **Bring in the files you already have.** Add several at once (LightBurn projects, SVG, DXF, PDF or pictures), and
  each becomes its own artboard.
* **Use different materials.** All sheets share the same speed and power for each color, or a sheet can have its own.
* **Let it fill the sheets for you.** Nest packs all your parts onto as few sheets as it can, and adds artboards when
  it needs them.
* **Move things around.** Name, copy, resize and arrange artboards, and drag parts from one sheet to another.

More about it: [how artboards work](help/09-artboards.md).

> [!WARNING]
> **LaserCraft is rough around the edges.** It's a hobby project for tinkerers, and you should expect bugs.
> If you need stable, mature software for your laser, and can afford it, I recommend
> [LightBurn](https://lightburnsoftware.com/). It's excellent.

## About this project

LaserCraft is a fork of [BurnCraft](https://github.com/amruthwo/BurnCraft), which amruthwo built mostly with AI
(Claude, through [Craft Anything](https://github.com/storytold/craft-anything)), inspired by the ArtCraft apps
(PhotoCraft, WordCraft and others). Projects and material files made with BurnCraft still open here.

This is a hobby project: bug reports are welcome, but replies and fixes may be slow or may never come.

## Laser safety

LaserCraft controls real hardware that can start fires and cause permanent eye damage. It is provided **with no
warranty** (see [LICENSE](LICENSE)). Never leave a running laser unattended. Wear the right eye protection for your
laser's wavelength, keep a fire extinguisher nearby, and know where your emergency stop is. Check every new job
with **Preview** and **Frame** at low power before burning it for real.

## Features

* Artboards: [many sheets in one window and one file](#many-sheets-one-file).
* Its own project files (`.lcab`: everything kept, pictures stored as real files, a preview picture), and
  LightBurn projects (opens and saves `.lbrn2`, reads older `.lbrn`).
* SVG: import or drop `.svg` files, or paste SVG from a drawing program or browser, keeping sizes, curves,
  transforms and embedded pictures, with each color on its matching layer. Copy puts the selection on the
  clipboard as SVG for other programs; Copy as Picture copies it as an image for documents and chats.
* DXF (lines, polylines with arcs, arcs, circles, ellipses, splines, nested blocks, units and colors) and
  vector PDF (paths, curves, colors and embedded pictures, from the page you choose) import, by Import, drag
  and drop, or pasting files copied in the file manager. Text is left out with a note; DWG isn't supported.
* Export the design or the selection as SVG, DXF, PDF, PNG (choose the DPI) or G-code.
* A window laid out like LightBurn's: menus, toolbars, tools down the left, Cuts / Layers and Laser panels docked on
  the right, and the color palette along the bottom. Light display, or dark.
* CAD-style navigation: scroll to zoom at the cursor, middle- or right-drag to pan, window selection
  left-to-right and crossing selection right-to-left, `Ctrl+K` command search.
* Every command has a changeable shortcut (LightBurn preset or CAD preset), conflict warnings, import/export.
* Project tabs above the bed; copy and paste between tabs; layer settings can be saved as defaults.
* Sketch: line (Shift = 15° angles), pen/curve, 3-point / center / tangent arcs, rectangle (rounded), ellipse,
  polygon (rounded), star, text with installed system fonts (bold, italic, case, spacing, weld), QR / Data Matrix /
  Code 128 / EAN-13 / UPC-A / Code 39 barcodes, trim, fillet (round or conic) and chamfer (equal, two distances,
  distance + angle), measure.
* Point editing: multi-select by click, box or lasso, scroll over a point to grow the selection, smooth/corner,
  line/curve, insert, break, delete (LightBurn keys S C L I M B D).
* Modify: weld, union, subtract, intersect (with a live preview on hover), offset (inward/outward/both,
  round/bevel/sharp, simplify, outer shapes only), grid and circular arrays, align, distribute.
* Nest: pack parts tightly onto as many artboards as they need (new ones are added), or into any closed shape such as
  an offcut. Imported drawings are taken apart into their parts, and holes and engraving stay on their panel. With
  spacing, margin, any rotation, optional mirroring and parts in holes, copies or fill-the-sheet, and a preview.
* Mark to Recut: paint over the places a sheet wasn't cut through, and only those pieces of the lines are cut again.
* Distance Between Parts: click two parts and type how far apart they should be, middle to middle or edge to edge.
* Dock: slide parts left, right, up or down until they touch, by their real outlines, with an optional gap.
* Images: brightness/contrast/gamma; threshold, grayscale, Floyd–Steinberg, Jarvis, Stucki, Sierra, Atkinson and
  halftone dithering, and 3D slice depth engraving, all resampled to the burn resolution and shown as they burn;
  masking a picture with a shape; tracing (precise or smooth curves via VTracer) with a live preview,
  magic wand and (magnetic) lasso selections that become outlines.
* Optional AI outlines with the tool of your choice: Claude, any OpenAI-compatible service (OpenAI, Ollama,
  LM Studio…), or any MCP server. Images are only sent to the service you pick, and only when you use the
  feature. LaserCraft is also an MCP server: `lasercraft --mcp`.
* Lasers: GRBL and other G-code controllers over USB/serial: connect, jog, home, frame, start/pause/stop,
  console, estimated/elapsed/remaining time. Animated job preview with play and speed controls; G-code export.
  K40 lasers with the M2 Nano board over USB (home, frame, start, stop, `.egv` files; not yet tested on every
  board). Galvo lasers with an EZCad2 / JCZ (LMC) board over USB: fiber, UV and CO2 sources, lens correction
  files, red-pointer framing (not yet tested on a real machine). Ruida DSP controllers over USB or the network: frame, start,
  pause, stop, home, move the head, stored files, and `.rd` files (new, not yet tested on a real laser). Shapes outside the bed are left out.
* Test & Calibrate: power × speed grids, cut-through ladders, line interval, focus ramp, kerf and fit, picture
  modes, color on metal (MOPA) and fine detail tests, each square with its own settings; a material library to
  save the settings that worked, apply them to layers and share them as a file.
* Vertical text (stacked letters, or turned on its side), and a spell check in Australian, British and American
  English that works offline. Dictionaries for other languages can be added.
* Text on a path or around a circle (still editable), warps (arch, arc, bulge, wave, rise, fisheye, perspective,
  mesh) with live handles, skew, rotate around a chosen point, bolden / thin, and stencil bridges.
* Generators: finger-joint boxes, living hinges, spur gears and jigsaw puzzles.
* Burn Colony tiles: collectible cards or coins with the ant mark, a serial number, the material and settings,
  and a QR code holding the settings; and the BurnAnt benchmark card.
* Job set-up: Start from (absolute, a user origin or the head's current position, with a 9-point job
  anchor), where the head goes when a Ruida job is finished, kerf offset, overscan on fills and images, and tabs on cuts (per layer, or clicked on by hand).
* Variable text from `.csv` / `.txt` rows, serial numbers and the date, moving to the next row after each job.
* Camera overlay: a USB camera (Linux), a network camera's snapshot address or a photo, lined up with four points.
  The network camera address you type is the only place LaserCraft fetches pictures from.
* Imports EZCad2 projects (`.ezd`): shapes, text, pictures, hatches, and pens as layers.
* Rotary attachments (roller or chuck, as the Y axis or an A axis; new, not yet tested on real rotaries).
* Update checker: Help → Check for Updates shows the version and can download the matching new release (same package
  type and processor), checked against GitHub's checksum. At start LaserCraft asks GitHub for its latest release;
  this can be switched off, and nothing about you is sent.
* Autosave: copies of unsaved projects in the app's own data folder, offered back after a crash (Recover /
  Discard). Your own files are only written when you save.
* Built-in help and a replayable Welcome Tour.

## Download

**[LaserCraft-x86_64.AppImage](https://github.com/Toomanyhurdles/LaserCraft/releases/latest/download/LaserCraft-x86_64.AppImage)**
is one file for Linux on a normal 64-bit PC (Linux Mint 22, Ubuntu 24.04 or newer). There is nothing to install:

1. Download it, right-click it and choose *Properties*.
2. On the *Permissions* tab, allow it to run as a program.
3. Double-click it.

All versions are on the [Releases](https://github.com/Toomanyhurdles/LaserCraft/releases) page. There are no
ready-made files for Windows, macOS or other systems yet, but you can build LaserCraft for them yourself.

## Build from source

```
cargo build --release
```

Every platform is built by `.github/workflows/release.yml` when a `v*` tag is pushed. Locally:
`cargo packager --release` (installers), `cargo generate-rpm` (.rpm),
`flatpak-builder build packaging/flatpak/org.lasercraft.LaserCraft.yml` (Flatpak), `trunk build --release web/index.html` (web).

> **Laser control in the web version is experimental.** It works with GRBL lasers in Chrome or Edge only. Stay with the
> laser and keep its emergency stop or power switch within reach. If the tab is closed, the browser crashes or the
> computer sleeps mid-job, the laser stops getting commands and may stop with the beam on.

## Command line

```
lasercraft [project.lcab | project.lbrn2 | image.png]
lasercraft --mcp
lasercraft --vectorize picture.png picture.svg
lasercraft --screenshot out.png
```

## License

LaserCraft is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any
later version. See [LICENSE](LICENSE).

## Credits

- LaserCraft is based on [BurnCraft](https://github.com/amruthwo/BurnCraft) by amruthwo (GNU GPL v3 or later).
- K40 / M2 Nano support is ported from [K40 Whisperer](https://www.scorchworks.com/K40whisperer/k40whisperer.html)
  by Scorch (GNU GPL v2 or later; its speed-code library is MIT licensed).
- Galvo (JCZ / LMC board) support and the EZCad2 file layout follow the open-source
  [MeerK40t](https://github.com/meerk40t/meerk40t) project (MIT license).
- Ruida support follows the protocol as documented by the [EduTech wiki](https://edutechwiki.unige.ch/en/Ruida),
  MeerK40t and [Ruida Protocol Analyzer](https://github.com/StevenIsaacs/ruida-protocol-analyzer) (MIT license).
- Nesting is adapted from [sparrow](https://github.com/JeroenGar/sparrow) (MIT license) and uses
  [jagua-rs](https://github.com/JeroenGar/jagua-rs) (MPL 2.0), both by Jeroen Gardeyn and others at KU Leuven.
- Spelling is checked with [Spellbook](https://github.com/helix-editor/spellbook) (MPL 2.0) and the English
  dictionaries made from [SCOWL](http://wordlist.aspell.net/) by Kevin Atkinson.
- Their license notices are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
- Contributors: [@0xF1o](https://github.com/0xF1o) (GRBL lasers over Web Serial in the browser) and
  [@3ddruck12](https://github.com/3ddruck12) (the machine origin setting's idea and design). Thank you!
- SVG files are read with [usvg](https://github.com/linebender/resvg) (MIT / Apache-2.0).
- PDF files are read and written with [lopdf](https://github.com/J-F-Liu/lopdf) (MIT), `.lcab` files use
  [zip](https://github.com/zip-rs/zip2) (MIT), and PNG export draws with
  [tiny-skia](https://github.com/linebender/tiny-skia) (BSD-3-Clause).

## Not affiliated

LaserCraft is an independent project. It is not affiliated with, endorsed by or sponsored by LightBurn Software,
ArtCraft, Craft Anything, or their authors. "LightBurn" is a trademark of its owner and is used here only to
describe file compatibility. Other names are used only to say what inspired LaserCraft and how it was made.

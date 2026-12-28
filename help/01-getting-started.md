# Getting started

LaserCraft designs, traces and burns laser jobs. It saves its own projects as **.lcab** files, which can hold many sheets (see **Artboards**), and opens and saves LightBurn projects (.lbrn2, and opens older .lbrn).

## The window

- **Menus** (top): every command, with its keyboard shortcut. The magnifying glass at the top right finds a command by name.
- **Toolbars** (under the menus): files, copy and paste, zoom, Preview, Settings and lining things up. The row below has the position, size and angle of the selection, then the font and spacing of text. With no text selected, the font boxes set what the next text starts with.
- **Tools** (left): drawing tools, then ones that change shapes. The rest are in the **Tools** menu.
- **Canvas** (middle): your sheets, called artboards. The one with the red frame burns. The cross marks the laser's (0, 0): the front-left corner unless you choose another corner or the center in Settings → **Origin**.
- **Panels** (right), in two groups. Above: **Cuts / Layers**, **Artboards**, **Move**, **Console**, **Properties** and **Shapes**. Below: **Laser**, **Materials** and **Camera**. Click a tab to change panel, and drag the line between the groups to share the space. F12 hides or shows them all, and **Window → Reset to Default Layout** puts them back.
- **Shapes** lists every shape in the project. The top of the list burns first. To rename a shape, right-click it and choose **Rename…**, or click a selected name again and wait a moment. Enter keeps the name; Escape cancels.
- **Palette and status bar** (bottom): the layer colors, then switches for **Move**, **Size**, **Rotate** and **Shear**. Switch one off to protect the design from accidental drags. At the right: the cursor position, zoom, and the Smart guides and Grid snap switches.
- **Project tabs** (above the bed): several projects open at once. Right-click a tab to rename, duplicate or close it.

## Your first job

1. Pick a color in the palette, then draw with **Rectangle**, **Ellipse**, **Line** or **Text**.
2. Under **Cuts / Layers**, set the layer's mode (Line, Fill, Image), speed and power.
3. Press **Preview** to see the path the laser will take and how long it will take.
4. **Start** sends the job to a connected laser, or **Save G-code** writes a file (**Save RD File** for a Ruida laser).

## Moving around

- Scroll to zoom at the cursor. Drag with the middle or right mouse button to pan.
- Shift + scroll moves left and right, Alt + scroll up and down. The bars at the bottom and right edge do the same.
- Shift + middle-drag zooms. Use the zoom buttons in the toolbar to fit the artboard or the selection.
- On a touch screen: pinch to zoom, two fingers to pan.

## Finding commands

Press **Ctrl+K** and type to find any command. Press **F1** for this help, or replay the **Welcome Tour** from the Help menu.

## Light or dark

LaserCraft starts with a light display. Choose **Dark display** in the **Window** menu, or under **Look and feel** in Settings.

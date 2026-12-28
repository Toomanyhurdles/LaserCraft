# Artboards

## Many sheets in one file

An artboard is one sheet of material. A project can have many of them side by side in one window, and one **.lcab** file saves them all.

- **New artboard**: the **+** beside the last artboard's label, or **Artboards → New Artboard**. It gets the size of the one you're on.
- **Add Files as Artboards** (Artboards menu) brings in several files at once: LightBurn and LaserCraft projects, SVG, DXF, PDF and pictures. Each becomes an artboard with the file's name.
- **Scroll bars** at the bottom and right move along the artboards. Scroll the wheel to zoom, or drag with the middle or right mouse button. **PgUp** and **PgDown** go to the artboard before or after, and **Ctrl+9** shows them all.

## Which one burns

The laser burns **one artboard: the selected one**. It has a **red frame** and a red label, and its name is on the **Start** button.

- Click an artboard, its label, or its name in the **Artboards** panel to select it. **Burn** in the Laser panel does the same.
- Frame, Preview, Send and Save work on the selected artboard only.
- When the laser finishes an artboard, LaserCraft ticks it as **Done** and selects the next one that isn't done. **It never starts by itself**: change the sheet, then press Start.
- A job that was stopped, or ended much too soon, isn't ticked. Click **Done** in the panel to change a tick yourself.

## Where it lands on the laser

The selected artboard is placed in your laser's **home corner**, wherever it is in the window. Put every sheet in that same corner of the laser bed. For an artboard smaller than the bed, set its **Size** in the Artboards panel.

A shape belongs to the artboard its middle is on. Shapes beside the artboards don't burn, so you can keep spare parts there.

## Arranging

- **Drag the label** to move an artboard with everything on it. Artboards can't lie on top of each other.
- Drag shapes from one artboard to another to move them.
- **Double-click** a name to change it. Right-click it to duplicate or delete the artboard.
- The arrows in the panel change the order, and **Arrange Artboards** puts them in neat rows in that order.

## Speed and power

All artboards share the project's cut settings: red is the same speed and power everywhere. For a sheet of another material, tick **Own speed and power** in the Artboards panel. Cuts / Layers then shows and changes the settings of that artboard only.

When files come in as artboards, a file with other settings for the same color keeps its own.

## Saving

**Save** writes everything to one .lcab file: the artboards, their names, sizes and settings, and which are done. A LightBurn file (.lbrn2) can hold only one sheet, so **Save As** a LightBurn project saves the selected artboard.

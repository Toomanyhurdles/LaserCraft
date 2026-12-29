# Arranging, arrays and patterns

## Selecting and moving

- Click to select; Shift or Ctrl adds. Drag left-to-right to select shapes fully inside the box, right-to-left to select anything touched.
- Drag the handles to scale, the round handle above to rotate (Shift snaps to 15°). Arrow keys nudge by 1 mm (Shift: 10 mm).
- Type exact position, size and angle in **Properties**. X and Y are the bottom-left corner of the selection by default; click another dot of the small 3 × 3 grid to use the center or another corner. Sizes change from that point too. Tab moves between the boxes; a typed number is used when you press Enter or Tab, and a comma works as the decimal point.

## Arrange

Align, distribute, center on the bed, bring to front or send to back, group and ungroup, and the arrays (grid, circular, along a path) — in the Arrange menu.

## Dock

**Dock Left, Right, Up** and **Down** (the four buttons with an arrow against a line, or Arrange → Dock) slide the selected parts until they touch another part or the edge of the artboard. It goes by the real outlines, so round parts nestle into each other.

The small arrow after the buttons has the options:

- **Move as group**: all selected parts stop together, as soon as one of them touches something. Off: each goes on until it touches something itself.
- **Lock inner objects**: holes and engraving go along with the part they lie in.
- **Gap**: stop this far before touching, for example the width of the laser's cut.

A part that lies inside another one isn't held by it: it slides out, until it meets the outside of another part.

## Distance between parts

**Distance Between Parts** (the last of the drawing tools, or the Arrange menu) puts two parts exactly as far apart as you want.

- Click the part that **stays**, then the part that **moves**. Type the distance and press Enter.
- **Middle to middle** is for holes: two mounting holes 13 mm apart, for example. **Edge to edge** is the gap between two parts, or from a hole to the side of its panel.
- **Straight line** keeps the direction they lie in now. **Across** moves only left or right, **Up and down** only up or down.
- What lies inside the part goes along with it. **Swap** moves the other part instead.

The distance is set once: it isn't held when you move a part later. To hold sizes in a sketch, use **Dimension** and **Relations**.

## Nest

**Arrange > Nest** moves and turns the selected shapes so they fit tightly together, to save material. Parts that don't fit go on more artboards.

1. Select the parts (Ctrl+A takes everything on the artboard) and choose **Nest**.
2. Press **Nest**. It keeps looking for a better layout until the **time limit**; **Stop** keeps the best one so far.
3. The new places are shown, with new artboards in dashed lines. **Apply** keeps them (one Undo puts everything back), **Cancel** leaves everything as it was.

- **Sheet**: **This artboard**, where other shapes lying on it stay and are kept clear, or the **Last selected shape**: an offcut you traced, or a rectangle you drew. Its holes are avoided.
- **What doesn't fit**: goes on the empty artboards after this one that have the same size. New ones are added when needed. An artboard with its own cut settings passes them on.
- **Drawings of many pieces**: an imported drawing is often one shape made of many parts. They are taken apart and nested one by one. Group a drawing first if its pieces must stay together.
- **Shapes inside others**: holes and engraving stay in their place on a panel.
- **Spacing** is the smallest gap between two parts, **Margin** the smallest gap from the sheet's edge. Allow for the width of the laser's cut.
- **Rotations**: none, 90° steps, every so many degrees, or **any** angle. For wood with a grain, choose every 180°.
- **Mirroring** allows flipping parts over. Leave it off if the material has a good side.
- **Holes** lets small parts go inside the holes of bigger ones.
- **Copies** nests that many of each part. **Fill the sheet** adds copies until nothing more fits.

The parts gather at the laser's home corner, so what is left of the last sheet is one large piece. With many parts or odd shapes, 30 seconds or more can save a sheet.

## Mirror

- **Flip Horizontal / Vertical** mirror the selection in place.
- **Mirror Line**: select shapes, then click any straight edge or construction line to make mirrored copies about it. Or, like LightBurn, select the shapes and then the line last before pressing Mirror Line.

## Arrays and patterns

- **Grid Array**: columns, rows and spacing (center to center or padding between edges), with the total size shown.
- **Circular Array**: copies around a center — the bed center, below the selection, or the last selected shape.
- **Pattern on Path**: copies along the last selected curve (number of copies or spacing, rotate and scale copies), following LightBurn's Copy Along Path.
- **Align to Path**: moves the selected shapes onto a curve in their left-to-right order.

Arrays stay editable: select any copy and press the **Edit array** button under the selection, double-click a copy, or use Edit Array in the Arrange menu or Properties.

## Offset

**Offset** grows or shrinks outlines (outward, inward or both; round, bevel or sharp corners). Offsets of circles stay true circles, and the offset distance shows as a dimension you can change later.

## Boolean operations

Weld, Union, Subtract and Intersect combine closed shapes (Modify > Combine).

# Layers and burning

## Layers

Each palette color is a layer with its own settings. The **Cuts / Layers** panel lists them with the ones you change most. Double-click a layer, or press **All settings…**, for the rest:

- **Mode**: Line (follow outlines), Fill (scan back and forth), Fill + Line, Offset Fill, Image.
- **Speed** (mm/s), **Max / Min power** (%), **Passes**, **Line interval** for fills, scan angle, cross-hatch, bi-directional.
- **Fill shapes individually** finishes each shape before moving on — much faster when shapes are far apart.
- **Constant Power Mode** burns the layer at constant power (M3) instead of dynamic power (M4).
- **Overscan** (fills and images): the head runs on past each end of a scan line with the laser off, so it's at full speed while it burns and edges come out even. It's a percentage of the speed: 2.5% at 100 mm/s is 2.5 mm. It never runs off the bed.
- **Kerf offset** (cut layers): the laser cuts away a thin line of material, so parts come out slightly small and holes slightly big. The kerf offset moves cuts outward on outer edges and inward on holes. Measure the width of a test cut and use half of it. A negative value does the opposite (for inlays).
- **Tabs** (cut layers): short places the laser skips so parts stay in the sheet until you snap them out. Choose a number of tabs per shape or one every so many mm, and the tab width. **Skip holes** leaves shapes inside other shapes without tabs, so their scrap falls out.
- **Output**, **Show** and **Air** (the ticks in the list) switch whether a layer goes to the laser, whether it shows on the bed, and air assist. T1 and T2 are tool layers and never burn (T2 holds construction lines).

## Color defaults

Each color in the bottom palette can have its own **default** settings: mode, speed, power, passes and the rest, and a material if the layer is linked to one. A color starts with its default in every new project, and the first time it's used in any project. Change a layer in a project and only that project changes.

- **Default → Use for this color** (in All settings…) makes this layer's settings the color's default. Other colors keep theirs.
- **Default → Reset to default** puts the layer back to its color's default. Hover over either button to see the default.
- **Save Layer Defaults** (Laser Tools menu) does the same for every color used in the project at once. Colors the project doesn't use keep their defaults.
- A color without a saved default starts with LaserCraft's own settings.

For example: apply your "Plywood 3 mm cut" material to the red layer and press **Use for this color**. From then on, red starts as that cut in every project.


## Test & Calibrate

**Test & Calibrate** (Laser Tools menu) makes a labeled test design in a new tab, ready to burn:

- **Power × speed grid**: squares (filled, outlined or a gradient picture), each at its own power (across) and speed (down).
- **Cut-through ladder**: squares cut at different speeds and numbers of passes. The ones that drop out cut through.
- **Line interval (LPI)**: filled squares at different intervals. The lowest lines per inch that still looks solid is the fastest.
- **Focus ramp**: a line with a scale. Prop one end of the material up; the thinnest part of the line is in focus.
- **Kerf and fit**: a kerf gauge (ten strips in a frame) and a row of slots for your material's thickness. Push the strips to one side, measure the gap and type it in the window: it works out the kerf offset and can put it on a layer. The slot that fits snugly shows how much to allow for joints.
- **Picture modes strip**: the same gradient in every picture mode.
- **Color on metal**: squares at different frequencies and pulse widths, for MOPA fiber lasers on stainless steel or titanium.
- **Fine detail ladder**: text from 4 mm down to 0.5 mm, holes from 2 mm to 0.2 mm, and line pairs with gaps down to 0.05 mm.

Each square of a test burns with its **own settings** (shown in Properties when you select it), so a whole grid fits on one layer. The labels are on their own layer, burned lightly: check its settings before burning.

## Burn Colony tiles and the BurnAnt

The **Burn Colony** tiles are small collectibles that record the settings that worked, so they stack up into a
reference collection for your laser:

- In **Materials**, choose a tile size (card 80 × 50 mm, large card 120 × 80 mm or a 60 mm coin) and press
  **Colony tile** on a material. The tile has the ant mark, its serial number (**Ant #1**, #2… counted on
  this computer), the material, the laser, the settings, the date, a keyring hole, a sample burned with the
  saved settings and a **QR code holding the settings themselves**: scan it with any phone to read how it was
  made (no website involved).
- In **Test & Calibrate**, tick **On a Colony tile** to put the test on the smallest standard card it fits,
  with the ant mark, its serial number and a QR code with the test's settings.
- The **BurnAnt benchmark** (Test & Calibrate) is one standard 80 × 50 mm card, like a Benchy for 3D printers:
  a gradient, a dithered ant, fine text from 2 to 0.5 mm, small holes, a washer that drops out when the
  inside and outside cuts go through, boxes to tick and lines to write the speed, power and date on. Burn one
  on each new material or laser and compare them.
- The tiles' cut, engrave and score layers start with ordinary settings, named "(check)": set them for your
  material first. The QR code's dots are 0.35–0.5 mm (smaller when a material has many settings), so focus the laser well.

## Materials

The **Materials** library keeps the settings that worked, for each material, thickness and laser.

- After a test, select the square you liked best and press **Save as material…** in Properties. Or save a whole layer's settings with **Save as material…** in All settings….
- A layer's **Material** list applies a saved material to it. **Unlink** keeps the settings but forgets which material they came from.
- **Materials** (the tab beside Laser) lists your library: rename, add notes, apply, delete, and **Export…** or **Import…** it as a file to share.
- The library is kept in LaserCraft's data folder (in the browser: the browser's storage for this site).

## Tabs by hand

**Tabs** (the tool on the left) puts tabs exactly where you want them: click on a cut outline to add one, click a tab (the small orange marks) to remove it. Tabs placed by hand replace the layer's automatic ones on that outline, and they're used even when the layer's Tabs box is off. The layer's **Tab width** sets their length. Preview shows the gaps.

## Start point

**Set Start Point** (Tools menu) chooses where the laser begins a closed outline. Click a corner, or anywhere on the line; a green dot marks it. Click the dot to remove it. Without one, LaserCraft chooses.

## Preview

**Preview** draws the job as the laser will run it, with cut distance, travel and estimated time. **Play Preview** (a play button on a screen) animates it. Shapes outside the bed are outlined in red and left out of the job.

Preview and Play Preview never burn, and Frame only moves the head around the outline with the laser off. **Start** (the green button in the Laser panel) fires the laser.

**Cut Selected Graphics** in the Laser panel sends only the shapes that are selected. It counts for Preview and saved job files too. With Start from User origin or Current position there is also **Use Selection Origin**. On, the job's anchor point is taken from the selected shapes alone. Off, from everything on the artboard, so the selected shapes burn where they would in the whole job.

## Cutting some places again

Plywood often has hard glue spots where the laser doesn't get through. You don't have to cut the whole sheet again:

1. **Leave the sheet where it is.** If it or the loose parts move, the second cut won't land in the first one.
2. Choose **Mark to Recut** (the marker among the drawing tools) and paint over the bad places. The lines that will be cut again turn red. **Erase**, or Alt while you paint, wipes paint off. The brush stays the same size on the screen, so zoom in to paint more exactly.
3. Press **Recut…**, check the sheet once more, and press **Start recut**.

- Only the painted pieces of **cut lines** are burned, with their layer's speed and power. **Passes**, **Speed** and **Power** in that window change them for the recut. Fills and pictures aren't burned again, and tabs stay uncut.
- When it's done, the marks stay, so you can cut there once more. **Clear** takes them off. They are saved in the project.
- With **Start from: Current position**, first put the head back where it was when you pressed Start.
- A recut doesn't change the artboard's Done tick. It doesn't work with a rotary.

## Cut order

Layers burn in the order of the Cuts / Layers list, top first: use the arrows beside the list, or drag a layer by its colored number. The order is saved with the project. Within a layer LaserCraft uses LightBurn-compatible defaults: nearest shape next, inner shapes before the shapes around them, and open lines from whichever end is closer. Change these with **Optimization Settings** in the Laser panel. **Optimize Cut Path** switches all of them off at once: then shapes are cut in the order they were drawn.

## Running a job

- **In the browser** (Chrome or Edge): press **Choose port…** in the Laser panel, pick the laser's USB serial adapter, then **Connect**. Only GRBL-type lasers work this way. **This is experimental:** stay with the laser and keep its emergency stop or power switch within reach. If the tab is closed, the browser crashes or the computer sleeps during a job, the laser stops getting commands and may stop with the beam on. For long jobs, use the desktop app.
- **G-code lasers**: choose the port and speed in the Laser panel and press **Connect**. **Frame** traces the job outline, **Start** burns, **Pause** and **Stop** control it. The Laser panel shows elapsed and remaining time.
- **Start from** (Laser panel, G-code and Ruida lasers) sets where the job goes:
  - **Absolute coordinates**: where it sits on the bed in LaserCraft (the default).
  - **User origin**: the job's anchor point goes to a point you save. Type it, or press **Here** to use the head's position (connect and home first).
  - **Current position**: the job's anchor point goes where the head is now. Frame brings the head back to that point afterwards, so Start still begins there.
  - **Job anchor** (the nine dots) picks which point of the job that is: a corner, an edge's middle or the center.
  - LaserCraft still checks that the job stays on the bed. A laser that hasn't been homed doesn't know where its head is on the bed, so with Current position LaserCraft can only check that the job is no bigger than the bed: Frame it first.
- **When finished** (Ruida lasers) sets where the head goes after a job, with the laser off:
  - **Back to where it started**: where it was when you pressed Start (the default). Frame comes back too.
  - **Go to a point**: a point you type, or the head's position now with **Here**.
  - **Leave it to the laser**: a Ruida parks the head by itself, where its own **Return position** setting says. That is often an origin saved on its panel long ago.
  - The laser always parks first; then LaserCraft moves the head. To skip the detour, set Return position to **No return** on the laser. After Stop, the head stays where it is.
- **Save G-code** writes the job as a file named Project_-_Device_-_Time.gcode. With Current position, the file starts from wherever the head is when it runs.
- **Ruida** controllers: see **Devices and settings → Ruida lasers**. **Start** sends the selected artboard to the laser and runs it. **Frame**, **Frame Shape**, **Home**, **Pause** and **Stop** work over the USB cable or the network. **Send to Laser** stores the job in the laser without starting it, **File List** shows what is stored, and **Save RD File** writes a file for a USB stick.
- **Frame** goes round the job's box, **Frame Shape** round the shapes themselves like a rubber band. **Position Laser** moves the head to where you click, and **Go to Origin** to the point jobs count from. The laser is off for all of these.

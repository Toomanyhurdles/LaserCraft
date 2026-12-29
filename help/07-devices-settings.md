# Devices and settings

## Setting up your laser

Open **Settings** (gear icon, top right):

- **Controller**: G-code controllers (GRBL, GRBL-M3, GRBL-LPC, FluidNC, Smoothieware, Marlin, RepRap/Duet, LinuxCNC, custom G-code), K40 lasers with the M2 Nano board, galvo lasers with an EZCad2 / JCZ board, and Ruida DSP controllers. Trocen, TopWisdom, EZCad3 and BSL galvo controllers are listed but not supported yet.
- **Origin**: where the laser's (0, 0) is: the front-left corner (the usual), another corner or the center. The cross on the bed, the rulers, the cursor position and the X / Y boxes in Properties count from it. Your design stays where it is on the bed.
  - **G-code lasers (GRBL and others):** choose the point where your laser says X 0 Y 0 (usually where it homes). Frame, Start, jogging and saved G-code are sent counting from there, and the arrows still move the head the way they point. Check it once: jog a little with the arrows and see that the head goes the same way.
  - **Ruida lasers:** choose the corner the head goes to when you turn the laser on. Jobs are placed from that corner, so this must be right.
  - **K40 and galvo lasers:** only the numbering on screen changes. These lasers keep their own home and coordinates, so jobs burn in the same place as before.
- **Work area**, **Max S value** (GRBL $30, usually 1000; Marlin 255), travel speed and dynamic power (M4).
- **Import LightBurn device (.lbdev)**: reads the laser's name, work area and controller from a LightBurn device profile. Opening or dropping an .lbdev file does the same.
- **Safety:** Frame traces only what Start will burn, and LaserCraft never sends a move outside the work area. Set the work area to your machine's real size. As a second safety net on GRBL lasers, switch on the machine's own soft limits: send `$20=1` in the console, with `$130` and `$131` set to the bed's width and height in mm (homing must be on, `$22=1`). Press **Home** after connecting if your laser has home switches. **Set origin here** (Laser panel) makes jobs start from where the head is; after homing, LaserCraft remembers where that is and still keeps every move on the bed. **Clear origin** goes back to the laser's own (0, 0) (Settings → **Origin**).

**FreeBSD:** everything works except USB lasers (K40 and galvo), which aren't supported there yet. GRBL over serial, Ruida over the network, and saving G-code or K40 .egv files all work.

## Ruida lasers

**New, and not yet tested on a real laser.** Make the first job small, on scrap, at low power, and keep a hand near the laser's own stop button.

1. In Settings, choose **Ruida** as the controller. Close LightBurn: only one program can use the laser at a time.
2. In the Laser panel, choose the **Home corner**: the corner the head goes to when you turn the laser on, seen from the front.
3. Turn the laser on, plug in its USB cable and press **Connect**. LaserCraft finds the port by itself. For a network cable, choose **Network** and see below. If something is in the way, a window says what, with a button that puts it right where LaserCraft can.
4. Check it: press **Frame** and see that the head goes round the right place. If it is mirrored, choose another home corner.
5. If the laser says its bed has another size, press **Use that size**.

- **Stop** tells the laser to stop, but it goes through the computer and the cable. In an emergency use the laser's own stop button.
- **Pause** and **Resume** work while a job runs. The time left is an estimate: the laser doesn't say how far it is.
- **USB on Linux:** Linux keeps USB lasers closed until the computer's owner says yes. The first time, press **Allow the USB Laser** in the window that opens and type your computer password; LaserCraft then connects by itself. This is needed once. By hand instead: open a terminal, type `sudo usermod -aG dialout $USER`, press Enter, then restart the computer. To undo the button: delete `/etc/udev/rules.d/70-lasercraft.rules`.
- **Max power** is used for cutting, and **Min power** where the head slows down for corners, like in LightBurn. Fills get their run-up from the laser.
- To delete files stored in the laser, use its own control panel.

### A Ruida laser on a network cable

A network cable needs no permission, and is usually steadier than USB. In the Laser panel, choose **Network**.

The cable can go straight from the computer to the laser, or into your internet box (router). Then press **Find My Laser** (or **Find** next to the address). It takes up to half a minute and tries everything for you:

1. your home network,
2. every other network socket of this computer, for a cable straight to the laser (Linux),
3. your home network again, for a laser with an address from another network (Linux).

When it finds the laser, it connects, and remembers the way for next time. Your internet stays as it is, and with another cable in the socket the computer's own settings count again. **Undo** in the Laser panel removes what was set up. If nothing is found, the window says what it saw and what to try; **Copy This Message** copies it for someone who helps you.

- **By hand** (needed on Windows and macOS for a cable straight to the laser): the laser and the computer need different addresses. The first three numbers are the same, the last one is not: for example 192.168.1.100 for the laser and 192.168.1.50 for the computer. In LaserCraft, type the **laser's** address: it is on the laser's own screen, often under Menu, then IP or Network.
- **No small lights next to the network socket?** Then there is no signal: try another cable or the other socket. Some computers' network chips (Intel I225 and I226) don't always see a slow device like a laser. A small network switch between the two, or plugging the laser into your internet box, gets around that.
- Close LightBurn and RDWorks first: the laser talks to one program at a time.

## K40 lasers (M2 Nano board)

Choose **K40 (Lihuiyu M2 Nano)** as the controller and pick your **Board** (printed on the board, usually M2). The work area switches to the K40's usual 325 × 220 mm.

- LaserCraft talks to the board over USB directly; K40 Whisperer and LaserDRW don't need to be running (close them first).
- **Home** before the first job: jobs start from the back-left corner. **Frame** traces the job's outline with the laser off. **Stop** cancels a job.
- The board only switches the laser on and off: set the power with the knob on the machine. Each layer's speed is used.
- **Unlock rail** (Laser panel) lets you push the head by hand.
- **Save G-code** writes an **.egv** file, the format K40 Whisperer and LaserDRW use.
- **Linux**: if Linux doesn't allow the laser yet, a window opens: press **Allow the USB Laser** and type your computer password, once.
- **Windows**: install the **WinUSB** driver for the laser once, with Zadig (choose the "USB-EPP/I2C... CH341A" device, USB ID 1A86 5512). This replaces the LaserDRW driver.

This support comes from the open-source K40 Whisperer and hasn't been tested on every board; try a slow, low-power job first.

## Galvo lasers (EZCad2 / JCZ)

Choose **EZCad2 / JCZ** as the controller for fiber, UV and CO2 galvo markers with a JCZ "LMC" board (the kind EZCad2 drives; USB ID 9588:9899). Close EZCad2 first.

- **Laser source**: Fiber, UV or CO2 galvo. Power and frequency are sent the way each kind expects.
- **Lens field**: the size marked on the lens (e.g. 110 mm). The work area becomes that square, with the field's middle in the middle.
- **Correction file**: pick the machine's `.cor` file from its EZCad folder (it corrects the lens's distortion). The lens field is read from the file too.
- **Orientation**: if Frame traces the outline turned or mirrored, change Flip X, Flip Y or Swap X/Y.
- **Frame** traces the job's outline with the red pointer for about 20 seconds (Stop ends it sooner). If the pointer doesn't land where the laser marks, mark a small test square, frame it, and enter the difference as the **Red pointer offset**. **Start** marks the job. **Stop** stops at once.
- Each layer's **speed**, **power** and **frequency** (in Hz, e.g. 30000 for 30 kHz) are used. Travel speed, laser on/off/corner delays and MOPA pulse width are in Settings.
- **Windows**: install the WinUSB driver for the board once, with Zadig. **Linux**: press **Allow the USB Laser** if the window for it opens, as described for the K40.

This support follows the open-source MeerK40t project's galvo driver and **hasn't been tested on a real machine yet**: start with a small test at low power, and keep a hand near the emergency stop.

You can also **import EZCad2 projects (.ezd)**: shapes, text, pictures and hatches come in, and each EZCad pen becomes a layer with its speed, power, passes and frequency. Hatched areas become Fill layers. Exporting to .ezd isn't possible: the format is undocumented.

## Rotary (roller or chuck)

**Rotary** (Laser Tools menu) sets up burning around cylinders such as tumblers, bottles and pens. This is new and hasn't been tested on real rotaries yet: try a cheap object first.

1. Draw the design flat, as if the object's surface were unrolled: its height is the distance around the object. The canvas shows a dashed band for one full turn.
2. Choose **Roller** (the object rests on turning rollers) or **Chuck** (the object is clamped and turns).
3. **Connected as**: **Y axis** when the rotary is plugged in instead of the Y motor (most diode, GRBL and K40 machines), or **A axis** on G-code controllers with a fourth axis (the G-code then says A instead of Y).
4. **Travel per turn**: how far the axis moves for one full turn of the roller or chuck. Put a mark on it, jog until it has turned exactly once, and read the distance. (An A axis set up in degrees: 360.)
5. Enter the **roller diameter** (rollers) and the **object diameter**.
6. Put the laser over the middle of where the design should go, **Frame**, then **Start**. The rotary turns about the middle of the design.

Not covered yet: galvo rotaries, and engraving that follows tapered objects.

## About LaserCraft and updates

**Help → Check for Updates** (also in Settings) shows the version, how this copy was installed and the computer it runs on. **Check for updates** asks GitHub for a newer version; **Check when LaserCraft starts** does it automatically (only LaserCraft's release list is asked, and nothing about you is sent). It looks at LaserCraft's own page, github.com/Toomanyhurdles/LaserCraft. A newer version can be downloaded straight away: LaserCraft picks the same kind of file (.rpm, .deb, Flatpak, Windows installer or zip, macOS app, tarball) for the same processor, and checks it against GitHub's checksum. **Install** then opens it with your system's installer; zips and tarballs are unpacked in place of the old copy by hand.

## Other settings

- Light or dark display, interface size, units (mm or inches), grid spacing. With inches chosen, every size, distance and speed in LaserCraft is shown and typed in inches (speeds in in/s). Projects are still saved in mm, so they open the same for everyone.
- Cut optimization (see Layers and burning).
- AI provider for AI Outline.
- **Replay Welcome Tour** shows the tour again. **Show the welcome window at start** brings back the card you can hide with "Don't show this again".
- **Use the system title bar**: off (the default), the window's minimize, maximize and close buttons sit beside LaserCraft's menus: drag empty space there to move the window, double-click it to maximize, drag the edges to resize. Turn it on if your desktop handles that badly.

## Keyboard shortcuts

**Keyboard Shortcuts** (Edit menu) lets you change any shortcut, choose LightBurn-style (the usual) or CAD-style defaults, and export or import your set. Conflicts are shown as you type.

## Files

- **LaserCraft projects (.lcab)** keep everything in one file: all artboards, shapes, layers and their settings, relations, editable offsets and arrays, variable text and notes. Pictures are kept inside as real PNG or JPEG files (exactly as they came in), with a small preview picture. Fonts aren't put in the file, only their names. New projects save as .lcab. Older .burn projects still open.
- **LightBurn projects (.lbrn2)**: LaserCraft opens .lbrn2 and older .lbrn files, and a project opened from one keeps saving as .lbrn2. To change, use **Save As** and choose LaserCraft project (.lcab). Sketch relations, editable offsets and arrays go in .lbrn2 files as extra details that LightBurn ignores.
- **Save As** offers both. If a .lcab made by a newer LaserCraft has details this version doesn't know, they're kept when you save it as .lcab, and LaserCraft tells you when a .lbrn2 can't hold them.
- **Open**, **Import** (adds a project's shapes and layers to the open one) and dropping files on the window take .lcab too.
- Settings and your layer defaults are kept in your user settings folder (%APPDATA%\LaserCraft on Windows).

## Export

**Export** (File menu, Ctrl+Shift+E) saves the design, or just the selection, as:

- **SVG**: for drawing programs and other laser software. Real size, curves, layer colors and pictures.
- **DXF**: for CAD programs. Millimeters, each layer as a DXF layer in its color, curves as fine lines. Pictures can't go in a DXF.
- **PDF**: vector, at real size, with curves, colors and pictures.
- **PNG**: a picture at the resolution you choose (300 DPI to start with), on white or see-through.
- **G-code**: the laser job (the same as File → Save G-code).

Layers that don't burn and construction lines are left out unless you tick **Include layers that don't burn**. For SVG, PDF and PNG, the page is the work area (shapes keep their place) or just fits the design. In the browser, the file downloads.

## Autosave and recovering unsaved work

- While a project has unsaved changes, LaserCraft keeps a copy of it a few seconds after you stop editing, and at least every 2 minutes while you keep going (Settings → Autosave changes the time, or turns it off).
- The copies go in LaserCraft's own data folder (in the browser, the browser's storage), never next to your files. Your own files are only written when you Save.
- Saving a project, closing its tab or quitting normally removes its copy.
- If LaserCraft or the computer stops unexpectedly, the next start shows **Recover unsaved work**: **Recover** opens a project as a new, unsaved tab (save it to keep it); **Discard** throws the copy away. Closing that window keeps the copies for next time.
- Two LaserCraft windows open at once don't take each other's copies.

# Troubleshooting

**Shapes outside the bed won't burn.** Anything over the edge is left out so the head can't crash. Move it inside the bed, or set the right work area in Settings.

**Two arcs or lines don't make a closed shape.** Draw the second one starting on the first one's end (it snaps and joins), or select both and press Join / Close (Alt+J).

**A relation won't apply.** It conflicts with another relation or driving dimension — nothing is moved. Remove a relation (Relations tool: click its tag) or make a dimension driven.

**Ctrl+V pastes the wrong thing.** LaserCraft pastes whatever was copied last: its own shapes, or a picture, SVG or text from another app.

**The laser doesn't connect.** A window says what is in the way and stays until you close it. **Copy This Message** copies it, with details for someone who helps you. For GRBL and Marlin lasers, also check the port and speed (115200 for GRBL, 250000 for Marlin). For Ruida lasers, see Devices and settings.

**A message went away too soon.** Red messages wait while the mouse is on them, and have a Copy button.

**Big projects feel slow.** LaserCraft caches outlines and draws only what's visible; turning off the filled view (Window menu) helps with very large fills.

**Windows warns about the program.** It isn't code-signed yet; choose More info > Run anyway.

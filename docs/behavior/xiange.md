# Xiange selection marks

In **Tools > Plugins > Plugin Manager > Offline catalog**, search for
**Xiange** and install it. Alternatively, choose **Install Plugin** and open
[xiange.js](../../examples/plugins/xiange.js). The catalog embeds that file
at build time. It cannot overwrite an existing installation, even a disabled
one. Importing a file explicitly can replace a plugin of the same name.

Select artwork on the current page. In **Tools > Plugins > 弦格 Xiange**
choose one command. There are no default shortcuts. As for other plugin
commands, assign them in **Options > Customization**.

| Command | Added objects |
| --- | --- |
| Each object | Eight separate single marks per selected object. A group counts as one item. |
| Selection | Eight single marks around the union, leaving every original in place. |
| Proof | Selection marks and two editable dimensions, width above and height on the left. Requires a 1:1 drawing. |
| Double marks | Eight marks at the selection plus eight around a second box expanded by 3 mm on every side. This does not create bleed artwork. |

The page-aligned box includes parent transforms and excludes outline width.
Every corner has two black, unfilled line segments pointing outwards along
the sides. Single marks start 1 mm out and run 1.5 mm at 0.1 mm width.
Double marks start 3 mm out from their own box and run 5 mm at 0.12 mm
width. Both use 100% K. The plugin keeps the original selection. Use Undo
once to remove one command's additions.

Proof dimensions use decimal millimetres with two places. The label size
in points is one fifth of the shorter side in mm, limited to 8 through 24.
The dimension lines sit at least 12 mm out, or twice the label height
(`2 * points * 25.4 / 72` mm) if larger. Extension lines start 3.5 mm out.
Only the new dimensions get these settings. Their normal anchor rules apply.
The cut lines are independent paths and do not track later changes.

- Finish editing a clip frame or symbol first. Select a whole frame, never
  its contents. Use visible, unlocked artwork and a printable, editable
  target layer. Empty or flat boxes, dimensions and existing trim effects
  are rejected before drawing. Each object takes up to 50 items at a time
  and needs 5 mm of clearance horizontally or vertically between boxes.
- Marks and dimensions have names starting with `Xiange`. A repeat checks
  top-level names on this page, skips shared corners and adds missing
  lines. Coordinates in the names are rounded to 0.0001 mm only for this
  check. A hidden or moved mark may still have its name. Undo before
  changing styles. Recheck after moving, renaming, hiding or grouping
  marks. No existing object is removed or overwritten.
- These are real drawing objects. Leave space on the page, avoid also
  adding print marks at output, and use a separate proof for dimension
  labels. Exporting just the original selection omits the new marks.
- Older hosts without `Document.DrawingScale` cannot run Proof. They also
  lack `Document.EditingContents`, so leave all nested editing modes before
  using the file. The plugin makes no file, network or external tool calls.

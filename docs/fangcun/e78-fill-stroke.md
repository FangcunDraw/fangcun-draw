# E78 Fill and outline editing (#295)

Open Properties and select an object. The Fill and Outline sections show
numbered paint rows above the full editor. Tab to a preview or action and
press Enter to activate it. Narrow panels stack the name above the swatch
and keep the action buttons out of the field editor's horizontal scroll area.
The [paint order and storage rules](../behavior/multiple-paint.md) apply.

## Implementation

- The list reads the selection and its paint targets. It keeps only the
  active index in the interface. Text ranges and new-object defaults
  continue to use their own editors. The list and the command builder
  both require aligned slots on directly rendered objects. Containers
  draw their children before the renderer reaches `Shape::layers`, so
  they retain the primary editor alone. Each selected fill keeps its
  own untouched Grow, Move and Blur values.
- A fill uses its real colour or a small rendered sample. A direction
  marker follows the gradient angle where there is an axis. The outline
  preview uses the same open-path renderer as the arrowhead dialog, with
  both ends in view. It illustrates the line style at a fitted scale.
  Only visible samples need textures, cached by drawing revision and row.
- Primary edits use the existing selection patches. Extra paint uses
  `SetExtraPaint`. Crossing the primary boundary batches the corresponding
  `SetFill` or `SetStroke` with the new order. The arrowhead dialog checks
  the original drawing, selection and revision before changing a further
  outline. Edit Line Style opens the preset library on that row's dash.
  Effects use the existing live and parked stack commands.
- A list length change fades the current rows in place. Effect eyes use
  the shared transition. Reduced motion and high contrast finish immediately.

## Verification status

Static review covers the command paths, translated placeholders and the
patch against the baseline. Builds, tests, performance measurements and
screen captures have not been run locally.

The tests in `ui::dockers::paint::tests` cover gradient orientation,
line and canvas pixels before and after undo and redo, multiple objects,
paint order, removal, stale arrowhead edits, preset initialization, mismatched
layers, containers, per-object fill settings and keyboard reordering.
`ui::panel_motion::tests` checks list transitions. The layout test uses
English and Simplified Chinese at 180, 240 and 340 points. Setting
`FANGCUN_PANEL_SHOTS` for that test requests PNGs in its `paint` subfolder.
Check the grouped and classic layouts and live pointer edits on a native
build before visual acceptance.

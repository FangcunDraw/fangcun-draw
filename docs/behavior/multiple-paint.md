# Several fills and outlines

An object can carry further fills and outlines over its own
(`Shape::extra_fills`, `Shape::extra_strokes`, saved in `.tdraw`).

## Properties docker

- In Fill and Outline, choose a numbered row to open its editor. The
  swatch and name form one keyboard target. Each arrow moves one place.
  Add Fill and Add Outline copy the object's primary paint and select
  the new row. These buttons appear only when the primary paint exists.
- Remove on the primary row clears that paint. The other rows keep
  their paint and order. Use the regular editor to restore the primary
  paint. Remove on a further row deletes that entry.
- Grow, Move and Blur travel with a further fill. At the primary boundary,
  the first extra slot keeps its look because the primary has none.
- To edit the list together, select individual objects with the same
  number of further rows and the same presence of the primary paint.
  Add requires a primary paint on every target. Group, clip, table and
  symbol containers retain the regular primary editor.
- Each object contributes its own paint to an addition. Editing a further
  fill changes only the fields edited, including Grow, Move and Blur.
  The other stack stays intact. A change takes one undo step.
- The palette, the Fill tool and the other fill and outline tools still
  set the object's own fill and outline.

## Drawing order

From the bottom: the outlines marked Behind fill, the fill, each
further fill in order, then the other outlines, the object's own first
(`Shape::layers`). The object's shadow goes under the first of them.
Screen, bitmaps, SVG (a group of the parts) and PDF draw it so; `.cdr`
files keep the object's own fill and outline only.

## Checks

- `ui::dockers::paint::tests` (see [E78](../fangcun/e78-fill-stroke.md))
- `document::tests::further_fills_and_outlines_draw_in_layers` (core)
- `tests::further_fills_and_outlines_paint_over_the_first` (render)
- `ui::dockers::tests::properties_sections_open_close_and_jump`
- `ui::dockers::tests::properties_sections_are_titled_and_add_buttons_need_a_paint`

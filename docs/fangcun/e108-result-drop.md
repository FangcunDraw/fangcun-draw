# E108. Drag a generated picture onto the canvas

Issue #424 covers the result thumbnails in AI Generate. Click a thumbnail
to select it as before. Drag from the picture to place a copy. The tools
on the thumbnail keep their own actions. A phone sheet covers the drawing,
so use the existing Insert button there. Touch gestures can still scroll
the results. The button also works with keyboard focus and Enter.

## From preview to insertion

1. The gallery passes the source result index, picture and cached thumbnail
   texture to egui when the primary pointer starts a drag. The gallery's
   display order does not change the identity of the picture.
2. The starting size matches Insert. The scale is the smaller of
   `0.8 * page_width / pixel_width` and `0.8 * page_height / pixel_height`.
   Both dimensions keep that scale throughout the gesture.
3. The canvas converts the pointer through the current zoom and pan.
   It locates the visible sheet under the pointer and subtracts its desktop
   offset. The picture's upper left corner snaps to the document grid and
   visible page or master guides according to their switches and tolerances.
   Turning snapping off preserves the pointer position.
4. Page coordinates run upwards. The drop model measures downwards from
   the top. The model receives `(x, page_height - y)`. The picture's lower
   edge in document space is `page_height - model_bottom`. Preview and
   release share this conversion and the same page fit calculation.
5. A picture near an edge moves just far enough to stay inside the page.
   The fixed size never shrinks to fit a smaller sheet. A drop between
   multiple sheets, outside the canvas or on a page without an editable
   layer inserts nothing. On a single sheet, the surrounding canvas clamps
   the picture to the nearest page edge.
6. Release inserts the original pixels through the same bitmap command as
   Insert. One undo removes the picture. Pressing Esc discards the payload
   without changing the drawing, active page, gallery or selection. Preview
   draws the cached texture without commands or additional service calls.

## Code and verification

- `apps/tracedraw/src/ai_result_drop.rs` validates millimetre geometry and
  drag transitions. The optional uniform grid in this module serves simple
  hosts. The editor supplies a point snapped with its document grid,
  including separate axes, subdivisions, origin and zoom.
- `apps/tracedraw/src/ui/ai_result_cards.rs` starts drags and keeps the
  existing Insert icon and tooltip. `ui/ai_result_drag.rs` resolves the
  sheet, paints the preview and dispatches a drop. `ai_image.rs` shares
  the insertion command and default size with the button.
- The Rust tests cover model bounds and transitions, snap and fit agreement,
  page offsets, thumbnail drag events, painted preview coordinates, Escape,
  releasing outside the canvas, undo and the phone fallback. The simulated
  gallery uses widths of 180, 240 and 340 points and local sample images.
- Compilation, test results and visual checks on native and browser builds
  remain unverified.

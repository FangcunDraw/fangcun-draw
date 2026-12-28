# E143. Hover to expand in the Objects panel

Issue #459. The Objects panel accepts a dragged object or group on a closed
group or layer. Hold over the middle of a group for about 400 ms to reveal
its children without releasing the pointer. A short pass leaves it closed.
The arrow still opens or closes a row manually. A layer header accepts a
dragged object on its entire row. Whole layers keep their existing reorder
gesture among layers. They cannot become children of object groups.

## Choosing a position

The panel lists the frontmost object first. The document stores the
backmost object first. The preview measures the pointer fraction from the
bottom of a group row so a slot and the command that uses it agree.

| Pointer position | Preview | Document operation |
| --- | --- | --- |
| Top quarter of a group | Line above the header | Insert in front of the group |
| Middle half of a group | Framed header and indented line below it | Append to the group's children, at the front |
| Bottom quarter of a group | Line after the last displayed descendant | Insert behind the group, in its parent |
| Top or bottom of a child | Line beside the child | Insert beside that object in its actual parent |
| Layer header | Line above its first object | Move to the top of that layer |

The middle third of an eligible non-group object retains the clip gesture.
Its frame indicates that action. Guide rows keep their own feedback.
A locked layer, group or object cannot supply a dragged object or accept
an insertion. A selected group cannot be moved onto one of its descendants,
even when another member of the selection starts the drag.

## State and history

The controller in `apps/tracedraw/src/layer_drag_expand.rs` uses stable
`RowId` values from the layer tree. Each drag begins in `Dragging`. A valid
row enters `Hovering`. Leaving the row or changing targets resets the dwell
count. The panel schedules six samples with 80 ms between them using egui
input time and repaint requests. The timer works with a stationary pointer
on desktop and web. It does not depend on the number of frames painted.

The preview in `apps/tracedraw/src/ui/objects_docker/drag_expand.rs` keeps
the temporary disclosures separate from manual and saved state. Escape,
loss of focus, an invalid release or a document change discards them.
Only a successful move keeps the previewed rows open. A hover never edits
the document or adds history. The existing object move commands handle the
actual insertion and undo. The panel obtains the sibling index from the
document, including siblings omitted by filtering. It sends the stable
reference and side to the engine so removing the source rows cannot shift
the destination.

A drag can disclose up to 64 containers. The controller accepts target
depths through 32 and refuses an insertion inside a container at that
limit. The bounded overview API validates at most 200 children and 128
label characters. The live panel reads a child count directly from the
document and uses it as an offset, so a long layer retains its full order.
The insertion line needs no duplicate text label.

## Verification

The controller tests cover transitions, dwell reset, cancellation, invalid
fractions, depth, cycles and real offsets beyond the overview limit. Panel
tests in `apps/tracedraw/src/ui/objects_docker.rs` send egui pointer events,
inspect painted lines at widths of 180, 240 and 340 points, and check the
resulting document order, undo and redo. They also cover cancellation,
manual disclosures, locked parents and mixed selections.

These tests were added for CI. Local compilation, visual inspection and
interactive acceptance have not been performed for this change.

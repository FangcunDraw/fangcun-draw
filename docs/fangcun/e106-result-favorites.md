# E106 Result favorites and ratings

Issue #422 adds marks to the AI Generate results panel.

## Using the gallery

- Each result starts without a star or a rating. Click the star below its
  thumbnail to add or remove it from Favorites. Pick a number from 1 to 5
  to rate it. Pick the selected number again to clear the rating.
- Tab moves between the controls. Enter or Space activates a focused
  control. The controls wrap under each card in narrow panels.
- Favorites shows starred results for the active drawing. Click Favorites
  again to return to the previous filter, or pick All, Successful or
  Failed. Sorting live cards still follows the existing gallery order.
  Opening a favorite for detail returns to the Successful view.
- Removing a star leaves the rating in place. Clearing both removes the
  mark. Neither operation edits the picture, changes its prompt, selects
  a different card or submits a generation request.
- Pictures in the current batch remain shared by the existing generation
  session. Windows of the same drawing share marks. Switching drawings
  switches marks and the Favorites filter, even for identical pictures.

## Saving and reopening

Save the full drawing as a local `.tdraw` file to keep the marks. A mark
makes the drawing unsaved without adding a drawing edit to Undo. The
Favorites filter itself lasts for the session only.

The All view also shows marks from previous batches. Favorites restricts
these saved entries to starred pictures. A placed bitmap with the same
PNG bytes supplies its thumbnail after reopening. An unplaced picture has
no pixels in the file, so its entry shows a short identifier and editable
marks. The existing gallery still owns the current batch. Regenerating or
loading identical PNG bytes matches the same entry. Re-encoding the image
can change its identifier.

The local writer adds one versioned property to a copy of the drawing
only when there are marks. A normal local open extracts the property
before the drawing reaches the editor. Generation requests, GitHub saves,
selection exports, recovery snapshots and other file formats do not
receive the local marks. A file shared manually includes whatever was
saved in that file. Existing remote properties are preserved.

## Data and limits

`ai_result_favorites.rs` provides the original `FavoriteStore`. Its version
1 JSON holds up to 256 results. Each entry contains the lowercase SHA-256
digest of the PNG, a favorite flag and a rating from 1 to 5 or null.
The mark record contains no prompt, pixels, account details or service
address. Saved entries are ordered by star, descending rating and then
identifier.

`ai_result_marks.rs` manages the active drawing's marks. The local property
key is `org.fangcundraw.local.result-marks.v1`. The reader validates a single
record before extracting it. Unsupported, malformed or duplicate records
stay in the drawing unchanged and prevent this version from overwriting
them. Older drawings without a record start with an empty store.

## Verification

The store tests cover independent stars and ratings, ordering, limits,
malformed input and round trips. Additional tests exercise the local save
and reopen path, drawing and window switches, the captured GitHub request,
keyboard activation, filtering, narrow panel layout and restored entries
with and without thumbnails. Execution and interactive verification are
pending.

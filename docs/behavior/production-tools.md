# Production tools

Open TraceCut and choose Cost. These controls have no dedicated shortcuts.

* Select a rectangle and open Banner grommets. The default inset is 15 mm
  and the maximum spacing is 300 mm. Each inset edge of length L has
  ceil(L / spacing) equal intervals with shared corner centres. The
  printable 4 mm rings follow the banner axes. Select the original banner
  to replace or clear only its rings. Unlock its layer first.
* Material prices accept square metres, running metres of roll, sheets
  and items. Each billed block consumes one sheet or item per copy.
  CSV keeps the seven columns. The by_roll column takes true for rolls,
  false for area, sheet or piece. Old settings retain area or roll.
* A ticket uses the selection size or current page size and the drawing
  page count. Choose a saved material or type one. After assigning a number,
  save text or open the A4 preview as a separate drawing. Check long notes
  for overflow before printing. The text export retains the complete notes.
* Die lines default to separate dashed frames with 2 mm outward offset and
  5 mm corner radius. Negative offsets shrink the box. Twice the inset must
  be less than the shorter side. Radius is limited to half the new short
  side. Use solid hairlines for cutting.

In the Data Merge panel open Variable text from CSV. Use exact column names
in braces such as {Name}. The first row names columns. Missing cells become
empty strings. Unknown names block copying. Preview starts at record one
and lists matching text objects in page and layer order. Copy record and
advance sends one result to the clipboard for pasting before the next click.
Data stays in memory and the template remains editable.

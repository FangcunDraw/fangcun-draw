# Production tools

Open TraceCut > Cost > Production tools. There is no dedicated shortcut.
All dimensions are in mm. Roll quotes, mixed layouts and board cutting
share a list of up to 100 lines starting with two 400 × 600 pieces.
Prices and inputs are local to the drawing session.

## Roll quote (#536)

Select 914 (default), 1070, 1270, 1520 or a custom width. Enter a material,
price per square metre and bleed per edge. Price and bleed start at zero.
For each line add twice the bleed to both dimensions. In each orientation,
divide the width of the roll by the piece width and round down. Skip zero
capacity. Multiply the piece height by the number of rows rounded up.
Use the shorter run and sum the runs. The billable area is the full roll
width times the run length divided by 1,000,000, including unused space.
Copy the text for the dimensions, quantities, rate, subtotals and total.

## Mixed layout (#537) and board cutting (#538)

Choose a board (default 1220 × 2440) or edit its dimensions. Both plans
accept up to 1000 pieces, longest side first, with optional quarter turns.
Usage is the sum of fitted areas divided by board area. Waste is the rest.

Mixed layout fills the first available shelf, favouring the tallest fit
there or the shortest new shelf. Unplaced line numbers repeat per copy.
Preview adds fitted outlines on a new layer at the page origin.
Undo once to remove the layer and outlines. The page size stays unchanged.

Board cutting selects the smallest fitting free rectangle or opens another
board. Cut horizontally across the free rectangle and vertically through
the part strip. Subtract the kerf (default 3) from each remaining span.
Page through sheets to see coordinates, usage and waste. Copy includes
all sheets. These greedy methods do not guarantee a global optimum.

## Tiled export (#540)

Start with a 914 × 1200 tile, 10 overlap and PNG at 100 dpi or select PDF.
For each axis use one tile plus the positive excess over the maximum
divided by (maximum minus overlap), rounded up. Clip the last tile to the
page. Overlap must be nonnegative and smaller than both maxima.
Rows start at the top and columns at the left. The highlighted tile can
be saved separately. Export all creates a ZIP with one file per tile.

Limits are 1024 tiles, 64 million pixels and 32768 pixels per PNG side,
and 256 MiB of encoded files per archive. Reduce resolution or export
separately if needed. Keep the panel open until the save dialog appears.

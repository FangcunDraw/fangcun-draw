# Panel icon audit

| Surface | Previous source | Current treatment |
| --- | --- | --- |
| AI action bar | x and dots in the UI font | Cross and Options |
| Create and Remix | light bulb, reset arrow, refresh, die | Wand, Reset and Refresh |
| Source and reference rows | square, folder, full width plus, multiplication sign | Picture, Folder, Plus and Cross |
| Gallery and result cards | existing library | Keep directional icons and actions |
| Main toolbar, toolbox, layer and font panels | scaled tool artwork and specialised line drawings | Keep semantic artwork and button size preferences |
| Fold indicators, menu shortcuts, canvas previews | disclosure, text and document geometry | Keep separate from action icons |

The replaced glyphs depended on font fallback for baseline, stroke and size.
Use the shared button painter at the button text height (12 to 16 points,
two points smaller in compact controls). Its 16-unit drawing uses a 1.2
primary stroke, 0.9 for detail and 1.7 for emphasis. Inspect new glyphs
with the panel action test and the Create and Remix panel render tests.

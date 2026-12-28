# E91 Welcome Screen

The header uses the application icon, name and colours shared with About.
The language picker lists the interface languages and the system option.
Viewing the page leaves the saved language untouched. Choosing a language
updates the interface and saves the choice, including the system option.

## Get Started

- New Document respects the existing dialog preference. Open Document and
  New from Template use the same dialogs as the File menu. The business
  card and poster shortcuts create unsaved drawings directly, using the
  built-in templates and the template browser's thumbnail cache.
- Recent documents keep their pinned order, file checks, thumbnail cache,
  context menu and remove and clear actions. Long folders shorten in the
  middle and labels use the remaining room before the pin and remove
  buttons. Hover shows the local path or just a picker document's name.
  An empty list explains how to begin. The browser shows no recent paths.
- On desktop the list scrolls independently. Below 740 points wide or 544
  points high, or on a phone, the start page scrolls as one column. The
  first visit guide, quick actions, template cards and both recent views
  remain reachable.
- Dragging files over the page previews the file name or file count. A
  browser that supplies no name gets a generic hint. Hover reads no file
  contents. The [shared file drop handler](../behavior/drop-files.md)
  processes the release once, including delayed drops.

## Verification

`ui::welcome::start_tests` covers narrow layouts at 100%, 150% and 200%,
English and Simplified Chinese labels, empty history, opening an existing
drawing twice, template and new document actions and picker privacy.
`drop_files::tests` covers name and count previews and a synthetic file
drag followed by one SVG drop. The synthetic hover check excludes Windows,
where the physical mouse button state also controls the overlay.

Run the welcome and file drop suites, then check the header, language
switch, keyboard focus, file drag and thumbnail controls in a desktop
window. Confirm the browser uses its upload flow and never shows local
history. These runtime and visual checks are pending.

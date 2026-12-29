# E97 notification toasts (#314)

The editor posts a typed event when a drawing save finishes, an automatic
backup succeeds or Quick Export finds a missing destination. Explicit events
keep filenames, paths and raw errors out of both the cards and the polite
screen-reader announcements. The status bar retains its details, expiry
rules and links. Drag hints, progress and modal confirmations stay separate.

| Event | Symbol and theme colour | Visible time | Action |
|---|---|---|---|
| File saved | Check, success | 3 seconds | Dismiss |
| Automatic backup saved | Information symbol, info | 6 seconds | Open Options > Save or dismiss |
| Missing Quick Export folder | Triangle, warning | 8 seconds | Dismiss |
| Save failed | Circled cross, error | Until dismissed | Dismiss |

The stack uses up to three fixed slots at the lower trailing corner of the
drawing, mirrored in right-to-left layouts. Slots are independent foreground
areas. Removing one leaves the other hit targets in place. Short windows
use fewer slots. If there is no room for a readable card, display waits.
Duplicate events share a count and keep their original deadline. When space
runs out, a higher severity replaces the lowest one. Pausing over a card,
focusing a button or opening a modal pauses the visible-time countdown.
The normal animation only changes opacity. Reduced motion and high contrast
skip the fade.

Use Ctrl+Alt+N (Command+Option+N on macOS) to focus or cycle notifications.
An existing user binding takes precedence. Tab and Shift+Tab move between
the focused card's controls. Enter or Space activates the focused button.
Ordinary Tab on the canvas keeps its existing drawing behaviour.

## Verification

The tests in `ui/notifications.rs` cover priority, timing, duplicate bursts,
privacy, stable positions, accessible names and activation by pointer and
keyboard. The optional `notification_stack_shots` case uses the existing
panel screenshot harness at 180 and 340 logical points. The interaction
tests also exercise 100%, 150% and 200% display scale.

For manual acceptance, save a document, trigger an automatic backup, enter
a missing Quick Export folder and try saving to an unwritable destination.
Check the original status bar text after dismissing the cards. Check that
the backup action opens Save settings without changing them. Verify both
desktop and browser builds, including a right-to-left layout and reduced
motion. Runtime and visual checks are pending.

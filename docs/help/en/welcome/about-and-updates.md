# About Fangcun Draw and updates

Fangcun Draw is free and open source. This page explains how to see which
version you have, how to get a newer one, and where to ask for help.

## The About box {#about}

Choose [[menu.help > menu.help.about]] to see the version you are running,
the author, the license, a link to the source code and what the program is
built with. Press [[dialog.close]], <kbd>Enter</kbd> or <kbd>Esc</kbd> to
close it.

![The About dialog](../../img/welcome-about-and-updates-about.png)

## Checking for updates {#updates}

Desktop copies of Fangcun Draw installed outside the Microsoft Store can
notify you of new releases. You can also check manually.

1. Choose [[menu.help > menu.help.updates]].
2. Fangcun Draw compares your version with the latest release on GitHub.
   Drafts and prereleases are excluded.
3. If an update is available, choose an action.
   - **Download** opens the download link for your system in a browser.
     If there is no matching file, it opens the release page.
   - **Release notes** opens the list of changes of that version.
   - **Skip this version** turns off reminders for that version.
   - [[dialog.close]] closes the box.

When an automatic check finds a newer version, a card shows both version
numbers. **What's new** opens the release notes. **Dismiss** hides the
card. **Update now** starts an in-app update if available, or opens the
Updates dialog for a manual download. If you dismiss the card during a
download, it reappears when the update is ready.

The dialog offers **Install** when your copy supports in-app updates and
a suitable package is available. The **Updating Fangcun Draw** window
shows both versions and tracks the following steps.

1. **Downloading** shows the percentage complete, megabytes downloaded,
   speed and estimated time remaining when available. **Cancel** stops
   the download. Closing the window lets the download continue.
2. **Checking the download** compares the file's SHA-256 digest with the
   one published for the release.
3. **Installing** prepares the update. You cannot cancel this step.

When the update is ready, Fangcun Draw shows the new version number and
offers **Restart Now** and **Later**.

- For a **Windows installer** update, Restart Now closes Fangcun Draw after
  asking about unsaved drawings. The installer updates the existing copy
  and starts the new version.
- For a **Linux `.deb`** update, Restart Now closes Fangcun Draw. The system
  asks for your administrator password to install the package. If you
  cancel the prompt, the old version starts again.
- For a **Windows portable zip**, a **Mac** app, a **Linux archive** or
  a **Linux AppImage** updated in place, Restart Now opens the new version.

Choose **Later** to keep working. Windows installer and Linux `.deb` updates
wait for **Restart Now** to install. For in-place updates, the new version
runs the next time you open Fangcun Draw. If the update fails, the window
explains what happened and offers **Try Again** and **Download from the website**.

If the check fails (for example without an internet connection), the box
says so and offers the releases page.

![The Updates box](../../img/welcome-about-and-updates-updates.png)

### Checking automatically {#automatic-check}

For desktop copies installed outside the Microsoft Store, change the
startup check under [[menu.tools > menu.tools.options > menu.tools.options_global]] on the
[[options.general]] page.

At first launch, Fangcun Draw asks you to choose [[updates.policy_always]]
or [[updates.policy_never]]. Automatic checks wait for your answer. If
enabled, the check normally runs once a day at startup. An update you
have neither installed nor skipped can trigger a check at each startup.

In the browser, [[menu.help > menu.help.updates]] checks the latest release
on demand. There is no automatic startup check.

Microsoft Store and Google Play copies receive updates through their store.
For these copies, [[menu.help > menu.help.updates]] opens the store page.
If you installed an Android APK directly, the same command opens the
releases page. You can opt into release notifications in the general options.

## The Welcome Screen {#welcome-screen}

The Welcome Screen is the first tab when Fangcun Draw starts. From it you can
create a drawing, open one of the drawings you used last (each shown with a
thumbnail; [[menu.file.clear_recent]] forgets them), start from a template,
read the news and find learning material. When a page is taller than the
window (a long list of recent drawings), it scrolls with the mouse wheel or
its scroll bar; the row of tabs at the top stays in place. Choose
[[menu.help > menu.help.welcome_screen]] to bring it back.
[[menu.help > menu.help.video_tutorials]], [[menu.help.quick_start_guide]]
and [[menu.help.user_guide]] open its learning page, and
[[menu.help.whats_new]] its news.

## Community and support {#community}

- [[menu.help > menu.help.community]] opens the project's discussion forum,
  where you can ask questions and share ideas.
- [[menu.help > menu.help.support]] opens the issue tracker, where you can
  report a problem.
- [[menu.help > menu.help.message_settings]] opens the options where
  Fangcun Draw's messages are set.

## When Fangcun Draw closes with an error {#problem-reports}

After a crash, Fangcun Draw can offer a report at the next startup if the
report is from the same version and no more than 14 days old. A temporary
freeze alone does not trigger this prompt.

1. Click **[[report.show]]** to review the report. Check for private information
   before sharing.
2. Clicking **[[report.send]]** sends a summary to GitHub to open a prefilled
   issue form and opens the folder containing the report. It does not attach
   the full report or submit the issue.
3. Attach the report if you want to share it, describe what happened and
   submit the issue on GitHub.

Click **[[report.not_now]]** to dismiss the prompt. Each report is offered once.

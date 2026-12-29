# Plugins

A plugin adds commands of its own to [[menu.tools > menu.tools.plugins]]:
a packaging box, a cutting layout, a shape you draw often, or a feature
you miss. It is a script, written in JavaScript like the scripts of the
[[docker.scripts]] panel, that you install once and then run from the
menu. Plugins can be shared as `.js` files.

## To install a plugin {#install}

1. Choose [[menu.tools > menu.tools.plugins > menu.tools.plugin_install]].
2. Pick the plugin's `.js` file. When the plugin is on, look under
   [[menu.tools > menu.tools.plugins]] for its commands and canvas tools.
   A plugin with several regular commands groups them in a submenu.

For layer commands, right-click a layer in the [[docker.objects]] panel
and open [[menu.tools.plugins]].

Installing a plugin with the same name replaces the script and keeps its
on/off setting. If the commands are missing after an update, check
**[[dialog.plugins_on]]** in the [Plugin Manager](#manager).

A plugin's commands can have keyboard shortcuts: find them by name in
[[menu.tools > menu.tools.options > menu.tools.options_customization]] and give
them keys like any other command.

## To write a plugin {#write}

1. Choose [[menu.tools > menu.tools.plugins > menu.tools.plugin_new]]. The
   [[docker.scripts]] panel opens with an example plugin of two commands.
2. Change the plugin's name and description. Give each example command
   a `name` and write its `run()` function to work with the drawing
   (see [Scripts and automation](scripts.md)).
3. Click [[docker.install_plugin]].

A plugin defines one object, `TraceDrawPlugin`:

```js
const TraceDrawPlugin = {
  name: 'Boxes',
  description: 'Packaging boxes.',
  version: '1.0',
  commands: [
    { name: 'Square box', run() { ActiveLayer.CreateRectangle(20, 20, 50, 50); } },
  ],
};
```

Each command's changes are one step to undo. What it prints goes to the
[[docker.scripts]] panel's output. When a command stops with an error,
the status bar says why and what it did before the error is kept.

## The Plugin Manager {#manager}

[[menu.tools > menu.tools.plugins > menu.tools.plugin_manager]] lists the
installed plugins. Open **[[plugin.manager_details]]** to see a plugin's
description, commands and management actions. The badges describe what the script
can do when run. Only install scripts you trust. Script plugins have no
permission manifest and do not declare network access. You cannot grant
or revoke permissions by clicking a badge.

- **[[dialog.plugins_on]]** Turned off, a plugin stays installed but its
  commands leave the menu.
- **[[dialog.plugins_edit]]** Opens the plugin in the [[docker.scripts]]
  panel, to change it and install it again.
- **[[plugin.manager_reload]]** Reads the script again when its original
  file is available. The on/off setting stays the same.
- **[[dialog.plugins_remove]]** Turn off **[[dialog.plugins_on]]** first.
  Then open **[[plugin.manager_details]]** and choose **[[dialog.plugins_remove]]**.

Plugins are kept with your preferences.

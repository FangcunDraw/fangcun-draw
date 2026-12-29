# 插件

插件能给 [[menu.tools > menu.tools.plugins]] 菜单添加命令，用来绘制包装盒、安排切割布局或生成常用图形。插件和 [[docker.scripts]] 面板中的脚本一样，使用 JavaScript 编写。安装一次后就能从菜单运行，也可以用 `.js` 文件分享。

## 安装插件 {#install}

1. 选择 [[menu.tools > menu.tools.plugins > menu.tools.plugin_install]]。
2. 选择插件的 `.js` 文件。启用插件后，在 [[menu.tools > menu.tools.plugins]] 中查找常规命令和画布工具。多条常规命令会列在该插件的子菜单中。

如果插件提供图层命令，请在 [[docker.objects]] 面板中右键点击图层，再打开 [[menu.tools.plugins]]。

安装同名插件会替换原脚本，并保留原来的启用状态。如果更新后找不到命令，打开[插件管理器](#manager)，检查是否勾选了 **[[dialog.plugins_on]]**。

要给插件命令设置快捷键，在 [[menu.tools > menu.tools.options > menu.tools.options_customization]] 中按名称查找命令，再为它指定按键。

## 编写插件 {#write}

1. 选择 [[menu.tools > menu.tools.plugins > menu.tools.plugin_new]]。[[docker.scripts]] 面板会打开一个包含两条命令的示例插件。
2. 修改插件的名称和说明。给示例中的每条命令设置 `name`，再编写 `run()` 函数。操作画稿的方式见[脚本和自动化](scripts.md)。
3. 点击 [[docker.install_plugin]]。

插件在 `TraceDrawPlugin` 对象中定义。下面的示例添加了一条绘制正方形的命令。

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

一条命令产生的改动可以一次撤销。命令输出显示在 [[docker.scripts]] 面板中。命令出错时，状态栏会显示原因，出错前的改动会保留。

## 插件管理器 {#manager}

选择 [[menu.tools > menu.tools.plugins > menu.tools.plugin_manager]] 可以查看已安装的插件。打开 **[[plugin.manager_details]]** 查看说明、命令和管理操作。

能力标记说明脚本运行时可以做什么。点击标记无法授予或撤销权限。脚本插件没有权限清单，也没有声明网络访问情况。请只安装来源可信的脚本。

- **[[dialog.plugins_on]]** 取消勾选后，插件仍保留在电脑上，菜单里会隐藏它的命令。
- **[[dialog.plugins_edit]]** 在 [[docker.scripts]] 面板打开插件，修改后可以重新安装。
- **[[plugin.manager_reload]]** 如果保留了原脚本的文件路径，可以从原文件重新加载，启用状态保持不变。
- **[[dialog.plugins_remove]]** 先取消勾选 **[[dialog.plugins_on]]**，再打开 **[[plugin.manager_details]]**，选择 **[[dialog.plugins_remove]]**。

插件随偏好设置一起保存。

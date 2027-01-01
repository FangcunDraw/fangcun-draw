# 关于方寸 Draw 和更新

方寸 Draw 免费且开源。本页介绍如何查看你的版本、如何获取更新的版本，以及在
哪里寻求帮助。

## 关于对话框 {#about}

选择 [[menu.help > menu.help.about]] 可查看正在运行的版本、作者、许可证、源
代码链接以及程序的构成。按 [[dialog.close]]、<kbd>Enter</kbd> 或
<kbd>Esc</kbd> 关闭。

![关于对话框](../../img/welcome-about-and-updates-about.png)

## 检查更新 {#updates}

方寸 Draw 桌面版（Microsoft Store 版除外）支持新版本提醒和手动检查更新。

1. 选择 [[menu.help > menu.help.updates]]。
2. 方寸 Draw 会比较当前版本和 GitHub 上的最新正式版本，跳过草稿和预发布版本。
3. 如有新版本，选择相应操作。
   - **下载** 在浏览器中打开适合当前系统的下载链接。没有匹配的文件时，会打开该版本的发布页面。
   - **发行说明** 打开该版本的更改列表。
   - **跳过此版本** 不再提醒你更新到该版本。
   - [[dialog.close]] 关闭对话框。

如果当前安装方式支持应用内更新，且有匹配的更新包，对话框还会提供 **安装**。
选择后，方寸 Draw 会显示下载、检查和安装进度。更新就绪后，按窗口提示重启。

如果检查失败（例如没有网络连接），对话框会说明并提供发布页面。

![更新对话框](../../img/welcome-about-and-updates-updates.png)

### 自动检查 {#automatic-check}

支持自动检查的桌面版可在 [[menu.tools > menu.tools.options > menu.tools.options_global]] 的
[[options.general]] 页面更改启动时检查更新的设置。

首次启动时，方寸 Draw 会请你选择 [[updates.policy_always]] 或 [[updates.policy_never]]。
在你选择前，应用不会自动检查更新。开启后，通常每天启动时检查一次。如果你既未安装
也未跳过已发现的新版本，应用可能在每次启动时重新检查。

网页版可通过 [[menu.help > menu.help.updates]] 手动查询最新版本，启动时不会自动检查。

通过 Microsoft Store 或 Google Play 安装的版本由商店更新，更新命令会打开相应的商店页面。
手动安装 Android APK 的用户可用同一命令打开发布页面，也可在常规选项中开启新版本提醒。

## 欢迎屏幕 {#welcome-screen}

欢迎屏幕是方寸 Draw 启动时的第一个选项卡。你可以在这里新建绘图、打开最近
使用的绘图（每个都带缩略图；[[menu.file.clear_recent]] 会清除它们）、从模板
开始、阅读新闻和查找学习资料。选择 [[menu.help > menu.help.welcome_screen]]
可再次显示它。[[menu.help > menu.help.video_tutorials]]、
[[menu.help.quick_start_guide]] 和 [[menu.help.user_guide]] 打开它的学习页面，
[[menu.help.whats_new]] 打开它的新闻。

## 社区和支持 {#community}

- [[menu.help > menu.help.community]] 打开项目的讨论论坛，你可以在那里提问和
  分享想法。
- [[menu.help > menu.help.support]] 打开问题跟踪器，你可以在那里报告问题。
- [[menu.help > menu.help.message_settings]] 打开方寸 Draw 的消息设置。

## 方寸 Draw 因错误退出时 {#problem-reports}

方寸 Draw 因错误退出后，如果崩溃报告来自同一版本且生成时间未超过 14 天，
下次启动时会提示你查看或发送报告。短暂卡顿不会触发这条提示。

1. 单击 **[[report.show]]** 阅读报告，分享前先检查是否有隐私信息。
2. 单击 **[[report.send]]** 会将摘要发给 GitHub，打开预填的问题表单，同时打开报告所在的文件夹。这一步不会自动附上完整报告或提交问题。
3. 如果愿意分享完整报告，把它拖到表单里。写下当时的操作，在 GitHub 上提交问题。

单击 **[[report.not_now]]** 关闭提示。每份报告只提示一次。

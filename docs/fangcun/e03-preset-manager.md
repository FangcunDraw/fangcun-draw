# E03 生图提示词预设管理（#173、#411）

## 在哪里使用

在「创建图像」里，点击提示词下方的「我的预设」。输入名称后保存当前生图提示词。
点击已保存的名称会把文字加入提示词框。空框直接填入，已有文字时另起一段，已经包含的内容不会重复添加。
完整内容超过 4000 个字符时保留原输入并提示，粘贴留下的第 4001 个字符也会保留，以便用户先缩短提示词。
选择预设不会生成图片、执行助手指令、修改画布或发送请求。

| 操作 | 面板行为 |
|---|---|
| 保存 | 名称去掉首尾空白后匹配。遇到同名项，确认替换后才写入。 |
| 重命名、复制 | 保留原提示词。目标名已存在时拒绝重命名或复制。 |
| 删除 | 先显示要删除的名称，确认后才移除。取消会保留原项。 |
| 导入 | 先预览条数、名称与重名项。默认跳过重名项，勾选「覆盖同名」才允许替换。点击合并后显示新增、替换和跳过的数量。 |
| 导出 | 只导出用户保存的生图提示词，建议文件名为 `fangcun-image-prompts.json`。没有预设时导出按钮不可用。 |

## 数据和文件边界

- `apps/tracedraw/src/ui/ai_generate_docker.rs` 的 `quick_presets` 接入
  `ui/ai_prompt_presets.rs`。选择预设沿用 `ai_image::apply_prompt_preset`，追加前校验整段长度。
- `Settings.image_prompt_presets` 通过应用的设置自动保存机制保存在本机或浏览器本地存储。
  旧设置缺少该字段时从空列表开始，`reset_keeping_history` 保留已存预设。名称编辑和导入预览只放在临时界面状态中。
- E11 仍在助手面板使用 `Settings.assistant_presets`，其指令与生图提示词分开存放。
  两类文件使用不同的必填字段，两个入口都会拒绝对方的文件。生图预设不包含服务地址、密钥、模型参数或图像文件。
- `preset_manager_images.rs` 定义生图文件及专用操作。文件版本为 1，`image_prompts` 是非空数组，
  每条必须同时有 `name` 和 `prompt`。示例使用虚构内容。

```json
{
  "version": 1,
  "image_prompts": [
    { "name": "山间明信片", "prompt": "蓝色山湖，远处有松林" }
  ]
}
```

每个名称最多 40 个字符，每条提示词最多 2048 个 UTF-8 字节，支持换行。列表最多 64 项，导入和导出文件最多
64 KiB。这些限制分别计算，单条能够保存也可能因整份文件太大而无法导出。
文件选择通过 `files::Dialog`，导入用 `files::head` 读取上限加一个字节，导出用 `save_bytes`。
格式错误、版本不支持、缺字段、未知字段、文件内重名、超限或合并后超过 64 项都会拒绝整次导入，原列表保持不变。

## 底层模型

`preset_manager.rs` 的 `PresetManager` 复用 `assistant::presets` 的名称校验、数量限制和列表操作。
下表描述公共模型的指令接口。生图界面使用 `save_prompt`、`preview_prompts`、`merge_prompts` 和
`export_prompts` 处理独立的文件格式与多段提示词，并在调用前处理同名确认。

### 通用管理器操作表

| 方法 | 作用 | 复用的 presets API | 成功返回 |
| --- | --- | --- | --- |
| `new()` | 建立空管理器 | 无 | `PresetManager` |
| `presets()` | 读取已保存列表 | 无 | `&[Preset]` |
| `count()` | 已保存条数 | 无 | `usize` |
| `save(name, instruction, category)` | 保存当前指令为预设，同名替换 | `save_custom` | `SaveResult`（`Added` 或 `Replaced`） |
| `rename(old, new)` | 重命名，校验并拒绝重名 | `rename_custom` | `()` |
| `delete(name)` | 删除并返回已存名称 | `remove_custom` | `String` |
| `duplicate(name, new_name)` | 以新名复制一份，保留分类与指令 | `save_custom` | `()` |
| `import_preview(bytes)` | 只读预览，给出条数、名称、冲突名 | `parse_import` | `ImportPreview` |
| `merge(bytes, overwrite)` | 合并导入，可覆盖或仅新增 | `parse_import` 加 `merge_import` | `MergeOutcome` |
| `export()` | 导出为带版本的 JSON 文本 | `export_json` | `String` |
| `MAX_PRESETS` | 列表上限常量，直接复用 `MAX_CUSTOM_PRESETS` | 无 | `const usize = 64` |

### 通用接口的重名与合并规则

- 保存重名：去首尾空白比较，命中已存名称则原地替换，返回 `SaveResult::Replaced`；未命中则新增，返回 `SaveResult::Added`。
- 重命名重名：目标名已被其他预设占用时拒绝，错误码 `duplicate_name`，列表保持不变。
- 复制：目标名已存在（包括等于源名）一律拒绝 `duplicate_name`，避免复制悄悄覆盖别的预设；复制保留源分类与指令。
- 导入预览：完全只读，返回 `count`（条数）、`names`（按文件顺序的名称）、`conflicts`（已在本机保存、合并时会被替换的名称）。
- 合并 `overwrite = true`：直接调用 `merge_import`，同名替换，`replaced` 计入替换数，`skipped` 为 0。
- 合并 `overwrite = false`：先剔除与本机同名的冲突项（计入 `skipped`），再把剩余新名称交给 `merge_import` 只做新增，`replaced` 为 0。
- 两种合并都在改动前整份校验；合并后超过 64 条返回 `too_many`，已保存列表保持不变。

### 模型错误码

`PresetManagerError` 有两种来源：`Preset(PresetError)` 承接 presets 模块的类型化错误，`NotFound` 表示管理器自身的目标缺失。`code()` 返回稳定的 snake_case 代码，`Display` 为固定英文，不回显任何字段值。

| 情形 | `code()` | `Display` |
| --- | --- | --- |
| 目标预设缺失 | `not_found` | preset not found |
| 名称为空 | `name_empty` | preset name is empty |
| 名称过长 | `name_too_long` | preset name is too long |
| 名称含控制字符 | `name_invalid` | preset name has control characters |
| 分类过长 | `category_too_long` | preset category is too long |
| 分类含控制字符 | `category_invalid` | preset category has control characters |
| 指令为空 | `instruction_empty` | preset instruction is empty |
| 指令过长 | `instruction_too_long` | preset instruction is too long |
| 指令含控制字符 | `instruction_invalid` | preset instruction has control characters |
| 超过列表上限 | `too_many` | too many presets |
| 空列表（导出/导入） | `no_presets` | there are no presets |
| 文件过大 | `too_large` | preset file is too large |
| JSON 非法 | `bad_json` | preset file is not valid JSON |
| 版本不支持 | `unsupported_version` | preset file version is not supported |
| 重名 | `duplicate_name` | a preset with that name already exists |

## 验证范围

| 测试过滤器 | 覆盖内容 |
|---|---|
| `preset_manager::tests` | 通用模型的增删改、复制、重名、错误码、导入合并和边界条件。 |
| `preset_manager::images::tests` | 生图文件往返、两类文件互相拒收、整份失败回滚、旧设置兼容和重置保留。 |
| `prompt_presets::tests` | 点击预设、删除和取消、重名确认、提示词长度保护、窄面板及只读预览。 |

设置 `FANGCUN_SHOTS` 后，`ui_pr411_shots` 可输出 `411-100.png` 和 `411-150.png`。
这些测试使用本地样例和软件渲染。系统文件选择器、浏览器下载和重启后读取本机设置仍需分别实机验证。

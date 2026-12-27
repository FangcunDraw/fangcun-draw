# E198 状态色与主题

见 [#514](https://github.com/mxl2498/fangcun-draw/issues/514)。成功、警告、错误、信息由
`apps/tracedraw/src/theme.rs` 的当前调色板提供。绘制时取值，切换主题无需重开面板。

| 状态 | 接口 | 用法 |
|---|---|---|
| 成功 | `Tokens::success()` | 已保存、已安装、检测通过 |
| 警告 | `Tokens::warning()` | 部分可用、缺少字体、需要检查 |
| 错误 | `Tokens::error()` | 操作失败、输入无效、危险操作 |
| 信息 | `Tokens::info()` | 连接中、正在生成、普通状态提示 |

一般次要文字和停用项仍用 `text_dim()`。传递状态时保留 `PillStatus` 或
`BannerVariant`，不要通过颜色相等判断是否出错。高对比度下多个状态可能使用
相同的系统色，保留文字、下划线和符号。只剩一个状态点时，连接状态栏和宏检查
用圆、三角、叉区分正常、警告、失败。生图进度的未完成段改用空心轮廓。

## 审查与清理

在 `apps/tracedraw/src` 下检索固定 RGB、命名颜色、局部状态常量及
`warn_fg_color` / `error_fg_color`，再按控件的实际用途检查。
下表文件位于 `ui/`。包含直接颜色值、局部明暗判断和借用链接或品牌色表达状态的用法。

| 原有用法 | 位置 | 本次处理 |
|---|---|---|
| 单一错误红，例如 `#C42B1C` | `ai_bar`、`ai_docker`、`ai_generate_docker`、`barcode_wizard`、`formula_dialog`、`github_dialogs`、`math_shapes_docker`、`package_dialog`、`pdf_pages`、`pdf_password`、`publish_pdf`、`save_as` | 错误用 error，等待和完成区分 info 与 success |
| 各自按主题挑红、绿、蓝或比较 RGB 推测出错 | `connections`、`connection_status`、`connection_rows`、`connection_secret`、`status`、`assistant_docker` 及其 `hero`、`timeline`、`comparison` | 保留连接和历史功能，状态显式传递。部分可用统一为 warning |
| 生成进度、预设提示和服务结果借用强调色 | `ai_generation_progress`、`ai_prompt_presets`、`ai_ui` | 进度、同名覆盖提示和请求结果各按含义取色 |
| 属性栏握柄 `#D02B2B`、消息划线 `#D91E18`、菜单危险项及对话框固定色 | `bars`、`chrome`、`menus`、`modal_template`、`dialogs` | 保留交互和划线，焦点和图标使用可读的前景色，打孔预览只调整页面周边 |
| 成功、缺失、性能等级和兼容性各有一套颜色 | `dockers`、`dockers2`、`font_manager`、`benchmark`、`macros_ui`、`path_pattern_docker` | 统一状态色，保留名称、原因和禁用状态 |
| 黄色状态条、固定录制色、印前图标与更新结果中的固定填色 | `tracecut`、`time_tracker`、`preflight_dialog`、`update_progress` | 文字、符号及其衬底随主题变化 |
| 词典缺失、打印裁切、放置批注、等待字体与描摹进度沿用固定色 | `writing_tools`、`print_preview`、`comments_docker`、`font_list`、`trace_dialog` | 改为 warning 或 info。预览上的提示单独绘制主题底色并按可用宽度换行，保留用户图像和批注标记 |
| 共用控件保留语义 | `panel_components`、`../theme.rs` | 复用状态标记，egui 的警告和错误前景跟随令牌 |

图稿色值、印刷色样、调色板、页面内容、品牌图形以及装饰图标不属于这四类状态。
没有改变文件颜色、文案键、服务端请求或持久化格式。未对每一种自定义系统配色
或画布上任意背景作可读性保证。

## 对比度与复核

相对亮度按线性化 sRGB 计算。每个前景取面板、深面板、输入框、按钮、控件底、
标签栏六种底色，并在面板、控件底和输入框上各叠加透明度为 20/255 和 24/255
的同色背景，按 egui 合成后对比。以下是四种普通主题共 192 组中各自的最低值。
文字门槛为 4.5 比 1，最低值出现在中暗主题的错误色与控件底色叠加处。

| 主题 | 成功 | 警告 | 错误 | 信息 |
|---|---:|---:|---:|---:|
| 浅 | 5.606 | 5.863 | 5.073 | 5.755 |
| 中浅 | 5.581 | 5.815 | 5.096 | 5.290 |
| 中暗 | 4.852 | 4.833 | 4.583 | 4.686 |
| 暗 | 6.984 | 7.402 | 5.520 | 6.536 |

测试另核对系统黑、白高对比预设。普通主题对比度与组件测试可用下列命令复核。

```sh
cargo test --locked -p tracedraw --lib -- semantic_status unfinished_segments_are_hollow_only_in_high_contrast
python3 -B scripts/ci/check_lang_keys.py --no-baseline
```

将 `FANGCUN_STATUS_SHOTS` 指向空目录可输出 16 张离线渲染图，使用四种普通主题、
180 与 320 逻辑点宽、100% 与 150% 两档缩放，检查状态标签、提示文字和标志。
测试中的英文样本只用于排版，不进入用户界面。原生窗口、真实高对比桌面和硬件
显示效果需要另行验收。

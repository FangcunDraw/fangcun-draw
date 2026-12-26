# E09 生图结果网格与候选图详情（GitHub Issue #179）

分支：`feat/e09-image-results-gallery`
实现文件：`apps/tracedraw/src/ai_gallery.rs`（新增）、`apps/tracedraw/src/ui/ai_generate_docker.rs`、`apps/tracedraw/src/ai_image.rs`、`apps/tracedraw/src/ui/btn_icons.rs`、`apps/tracedraw/src/lib.rs`
语言包：`apps/tracedraw/lang/*.toml`（24 个，新增 `aigen.gallery_*`、`aigen.make_again*`、`aigen.again_filled`、`aigen.discard*` 共 11 键，插在 `aigen.results_note` 行后）
测试：`apps/tracedraw/src/ai_gallery.rs` 的 `mod tests` 新增 15 个单元测试；`apps/tracedraw/src/ui/ai_generate_docker.rs` 的 `mod tests` 新增 2 个交互测试
不改 `ai_image_result.rs`（E10 范围），不改 `apps/tracedraw/src/assistant/`（方寸助手面板），不改 `docs/features.md` 表格，不新增依赖。

## 目标与范围

- 把 AI 生图的结果做成网格与选中详情，可放大查看、候选对比、按原参数重生成、丢弃无用结果。
- 所有操作都不改文档、不产生撤销步：选择、对比、放大只是看，丢弃只动内存里的结果列表。
- 重生成不自动重复计费、不自动重复提交：只把参数填回面板，等用户自己按 Generate。
- 丢弃不删除磁盘上的任何文件。

不在范围内：图片入库协议（E10 的 `ai_image_result.rs`）、结果落盘、图片编辑/打标/收藏等扩展能力。

## 状态归属

按 AGENTS.md「一切皆命令，UI 不直接改 document」的要求，界面不直接改文档状态，改动只落在两处：

1. **画廊状态**（`apps/tracedraw/src/ai_gallery.rs` 的 `Gallery`）：比较中的图片、放大窗口开关与缩放、结果批次参数、提示条。用线程局部 `RefCell` 保存（`gallery()` / `gallery_mut()` 访问器），与本会话同生命周期。
2. **结果列表**（`app.ai_image.results: Vec<GenImage>`，在 `ai_image.rs`）：丢弃时用 `ai_gallery::throw_away` 从这个列表移除元素，列表本身仍在既有结构里。

界面（`ui/ai_generate_docker.rs` 的 `results()` / `detail()` / `enlarged_window()`）只读状态并发出动作，唯一的文档改动仍走既有的 `ai_place_image` / `ai_replace_selected_image`。

## 数据模型

### `GenParams`：一张图是用什么参数做出来的

`ai_gallery::GenParams` 记录一次生图的全部可复用参数：模式（Create / Remix / Vector）、矢量引擎、服务（`ImageProvider`）、是否用户自有地址、自有地址原文、图片模型、宽高比（`Aspect`）、分辨率（`ImageResolution`）、张数、发送方式（`ImageGenMode`）、每轮张数、风格、配色、Create 提示词、Remix 提示词、参考图（`SourceImage`）。

### `Gallery`：画廊自己的状态

| 字段 | 含义 |
|---|---|
| `batch: GenParams` | 当前结果列表里这些图是用哪套参数做出来的 |
| `order: Option<GenParams>` | 正在跑的那一次订单的参数（开始时记下，图回来时交给 `batch`） |
| `marks: Vec<u64>` | 每张图的指纹（字节长度、宽高、前 16 字节的哈希），用来分辨「列表换了」和「只是丢了一张」 |
| `compare: Option<usize>` | 正在与当前图对比的另一张图的下标 |
| `enlarged: bool` | 放大窗口是否打开 |
| `zoom: f32` | 放大窗口里的缩放倍数（0.25 到 4.0） |
| `note: Option<&'static str>` | 刚发生了什么的一句话提示（只显示一次） |

### 批次参数的来源

- `ai_image.rs` 的 `ai_generate()`（面板的 Generate 按钮走的入口）在发起订单前调用 `ai_gallery::gallery_mut().begin_order(ai_gallery::panel_params(self))`，把此刻面板的参数记下来。
- `Gallery::sync(app)` 每帧对比 `marks`：列表变了且非空时，新图继承 `order` 的参数；`order` 为空（订单从菜单等别处发起）时退回 `panel_params(app)`。
- 订单失败没出图时 `order` 被清掉，下一次订单重新取面板参数，不会把上一单的参数串味。

## 界面

`results()`（`ui/ai_generate_docker.rs`）在原有的 `CollapsingHeader` 「结果」下面组织：

1. **网格**：`ui.horizontal_wrapped` 里每张图一个缩略图（沿用既有 `texture()` 贴图缓存和两列布局）。点击缩略图 = 选中该图（描边加粗）。每张图右上角有一个「✕」可点区，点了就把这张图丢掉。被对比的那张图另有一圈强调描边。
2. **详情**：`detail()` 画出当前选中的大图；若有对比图，则并排画对比图。下面一行按钮：上一张 / 下一张（走到头就灰掉）、对比（选中下一张不同的图作对比）、放大。
3. **放大**：`enlarged_window()` 用 `egui::Window` 单独开窗，图片按 `zoom` 缩放，窗口里可滚动；下方有上一张 / 下一张与缩放滑杆。放大窗口是纯视图，不碰文档。
4. **动作行**：原有的「置入绘图」「替换选中图片」不变，后面新增「重新生成」。

### 重新生成（不自动提交、不重复计费）

`aigen.make_again` 按钮只调用 `ai_gallery::fill_panel(app, &params)`：把 `batch` 里的参数写回面板（模式、提示词、宽高比、分辨率、张数、风格、配色、服务与模型、参考图），然后在结果区下方显示一句 `aigen.again_filled`（提示用户自己按 Generate）。

**不调用 `ai_generate()`、不发任何 HTTP 请求、不进 `sent` 列表**，所以既不会重复计费也不会重复提交；这一点由单元测试 `making_a_picture_again_fills_the_panel_and_sends_nothing` 断言（`ai_image.sent` 为空、`busy()` 为假）。

服务回填的细节：已知服务（Gemini / OpenAI / OpenRouter）跟着图片走（`ai_image_set_provider`）；用户自有地址（`ImageSupport::Custom`）不覆盖用户当前的地址，只保留原样。

### 丢弃（不删磁盘文件）

`aigen.discard` 只做两件事：`ai_gallery::gallery_mut().discard(...)` 更新状态（比较对象跟着挪位或清空、当前选中落到还存在的图上），然后 `ai_gallery::throw_away(&mut app.ai_image.results, i)` 把元素从内存列表移除。

代码里没有任何文件删除或路径操作，`GenImage` 本身也不带路径字段，所以磁盘上的原文件不受影响。丢弃同样不改文档、不产生撤销步。

### 状态一致性

- 选中的图始终是 `app.ai_image.result_index`；`Gallery::select` 保证它落在列表范围内（越界时取最后一张）。
- 丢弃后 `Gallery::discard` 返回新的选中下标，界面写回 `result_index`；列表为空时 `results()` 直接返回，不画网格。
- 比较对象的下标在丢弃时会跟着前移，指向的对象被丢时清空；`Gallery::sync` 每帧也会检查比较对象是否已不存在。
- 换选另一张图时（`shown_changed`），若比较对象正是新选的那张，比较作废。

## 语言包

- 新增 11 键，只放在 `aigen.*` 段，紧接 `aigen.results_note` 行后，不改整文件格式：
  `aigen.gallery_enlarge`、`aigen.gallery_enlarge_note`、`aigen.gallery_compare`、`aigen.gallery_compare_note`、`aigen.gallery_previous`、`aigen.gallery_next`、`aigen.make_again`、`aigen.make_again_note`、`aigen.again_filled`、`aigen.discard`、`aigen.discard_note`。
- en、zh-CN、zh-TW 为人工译文，其余 21 个语言包用英文源文本（文件里不带 `# mt` 标记，与其它尚未翻译的条目一致）。
- `python3 scripts/ci/check_lang_keys.py` 结果：通过（exit 0；uk.toml 有 3 条既有 baseline 提示，与本次改动无关）。

## 离线测试

### 单元测试（`apps/tracedraw/src/ai_gallery.rs`，15 个）

1. `the_picture_shown_is_the_asked_one_or_the_last_one`：选中下标越界时取最后一张。
2. `a_thrown_away_picture_leaves_the_list`：丢弃后当前图落到还存在的图上；`throw_away` 只从内存列表移除，越界下标不动列表。
3. `stepping_walks_through_the_pictures`：上一张 / 下一张的邻接关系，两端没有邻居。
4. `a_comparison_is_between_two_different_pictures`：同一张图不算对比，不存在的图不算对比；换选后对比作废。
5. `the_pictures_keep_the_parameters_they_were_made_with`：这一单的参数跟着图走，丢图不改变参数，下一单换成新参数。
6. `the_pictures_of_one_order_carry_its_parameters`：同一订单陆续回来的图片都带这一单的参数。
7. `an_order_from_elsewhere_keeps_the_parameters_of_the_panel`：从菜单发起的订单取面板当时的参数。
8. `an_order_that_made_nothing_changes_nothing`：失败订单不留参数，下一单重新取面板参数。
9. `a_thrown_away_picture_leaves_the_comparison`：被丢的就是对比图时对比清空；丢的是前面的图时对比跟着前移。
10. `the_zoom_stays_within_reach`：缩放夹在 0.25 到 4.0 之间。
11. `making_a_picture_again_fills_the_panel_and_sends_nothing`：重新生成只填面板（模式、提示词、宽高比、分辨率、张数、风格、配色、模型、服务都回填），且 `sent` 为空、`busy()` 为假。
12. `an_address_of_the_users_stays_as_it_is`：用户自有地址与模型不被已知服务的回填覆盖。
13. `a_known_service_follows_the_picture`：已知服务（OpenRouter）跟着图片走，模型也回填。
14. `the_parameters_of_the_panel_are_the_ones_it_shows`：面板参数与面板显示一致。
15. `the_mark_of_a_picture_tells_pictures_apart`：图片指纹能区分不同的图。

### 交互测试（`apps/tracedraw/src/ui/ai_generate_docker.rs`，2 个）

1. `the_gallery_shows_compares_enlarges_again_and_throws_away`：结果网格存在时，对比 / 放大 / 重新生成 / 丢弃四个按钮都在可访问性树里；点对比后比较对象是另一张图且没有发出请求；点放大后放大窗口打开；点重新生成后提示词被换成这一批的参数且 `sent` 仍为空、`busy()` 为假；点丢弃后结果少一张，而文档形状数前后不变（没有撤销步）。
2. `the_gallery_fits_narrow_panels`：240 / 320 / 400 点宽、900 / 400 点高的面板里，画廊不越出右边缘和下边缘。

### 验证命令（在仓库根执行）

```sh
cargo test -p tracedraw ai_gallery::tests
cargo test -p tracedraw ai_generate_docker::tests
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/ci/check_lang_keys.py
git diff --check
```

实际结果：

- **本机没有 Rust 工具链**（无 cargo / rustc / rustfmt），上面的编译、测试与 clippy 没有在本地跑过，结果以云端 CI 为准。
- `python3 scripts/ci/check_lang_keys.py` 已在本地运行通过（exit 0）。
- `git diff --check` 已在本地运行通过（exit 0，无空白问题）。
- 代码为人工审读，未完成真实编译验证。

## 未验证项

- Rust 编译、`cargo test` 与 clippy 的真实结果（待云端 CI）。
- 面板与放大窗口在桌面版与网页版的实机显示、键盘焦点、窄窗、100% 与 150% 缩放下的截图（待云端构建后补）。
- 24 个语言包中 21 个用英文源文本，未逐语言人工校对小语种措辞。
- 放大窗口与结果区在 `egui::Window` 下的层级与焦点表现。
- `aigen.discard` 的可点区很小（13x13 点），触屏上的手感未做实机验证。

## 回退方法

- 新功能全部挂在结果区的四个新按钮上：不点就与改动前完全一致（网格、选中、置入、替换的行为没变）。
- 画廊状态是线程局部的，回退代码后不留任何数据。
- 如需整项回退：回退本分支的提交（源码与语言包），或合并后由主分支回退对应 PR；无需数据迁移，语言包里多出来的键会被忽略（`check_lang_keys.py` 会把多余键报为 extra，所以回退时语言包也要一起回退）。

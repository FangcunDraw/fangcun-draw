# E04 参考素材排序（GitHub Issue #174 补充部分）

分支：`feat/e04-reference-order`（基于 `main` 8f890e4）
范围：`apps/tracedraw/src/ai_reference_order.rs`（新增）、`apps/tracedraw/src/ui/ai_reference_order_ui.rs`（新增）、`apps/tracedraw/src/ai_image.rs`（新增 4 个 `App` 方法 + 8 个测试）、`apps/tracedraw/src/lib.rs`（mod 声明）、`apps/tracedraw/src/ui/mod.rs`（mod 声明）。

未改动：`apps/tracedraw/src/ui/ai_generate_docker.rs`（该文件由 E09 结果网格、E06 分辨率映射、E10 候选池三队并行开发）、`apps/tracedraw/src/ai_image_result.rs`、`apps/tracedraw/src/assistant/` 下任何文件、24 个语言包（未新增任何文案键）。

## 目标

E04 的其余部分（参考素材 0–4 张、添加、移除）已在 `main` 实现，本分支只补排序：参考素材可以调整顺序。

排序只改「这一轮发给服务的参考图」的顺序，不改已经放进画布里的图片：

- 已经置入画布的图片是画布上的对象，与参考素材列表无关，重排不动它们，也不需要撤销。
- 列表里的第一张是「当前参考图」（`source`），它决定按参考图算宽高比、Remix 重绘和发给服务的那一张；重排后第一张换了，`source` 跟着换（见下文同步说明）。
- 重排不写文件、不发网络，只改内存里的列表。

## 排序逻辑（`ai_reference_order.rs`）

纯逻辑模块，不持有任何状态、不接触界面，只对 `Vec<SourceImage>` 做重排：

| 函数 | 签名 | 行为 |
| --- | --- | --- |
| `move_reference` | `(references: &mut Vec<SourceImage>, from: usize, to: usize) -> bool` | 把第 `from` 张移到第 `to` 位（先 `remove(from)` 再 `insert(to)`，其余图片保持相对顺序）。`from == to` 或任一下标越界时返回 `false` 且**不动数据**。 |
| `move_reference_up` | `(references: &mut Vec<SourceImage>, index: usize) -> bool` | 上移一位。`index == 0`（已是第一张）或 `index` 越界时返回 `false` 且不动数据。 |
| `move_reference_down` | `(references: &mut Vec<SourceImage>, index: usize) -> bool` | 下移一位。`index + 1 >= len`（已是最后一张）或 `index` 越界时返回 `false` 且不动数据。 |
| `swap_reference` | `(references: &mut Vec<SourceImage>, a: usize, b: usize) -> bool` | 交换两处。`a == b` 或任一下标越界时返回 `false` 且不动数据。 |

边界处理要点：

- 越界判断一律用 `references.get(..)`（`get` / `get_mut`），**不用裸索引**，`from` / `to` 超出范围时先返回 `false`，`remove` / `insert` 只在已确认下标有效后调用，因此不会 panic。
- 空列表：`move_reference(0, 0)` 返回 `false`；`move_reference_up(0)` / `move_reference_down(0)` 返回 `false`（`0 + 1 >= 0` 成立）；列表保持为空。
- `from == to` 视为「没有移动」，返回 `false`，列表不变。
- `move_reference_up` 先判 `index == 0` 再委托 `move_reference`，避免 `index - 1` 在 `index == 0` 时下溢。
- `move_reference_down` 先判 `index >= references.len()`（越界直接返回 `false`），再判 `index + 1 >= references.len()`（已是最后一张）。顺序很重要：先判长度，`index + 1` 才不会在 `index` 极大时溢出。

## 与应用状态接上（`ai_image.rs`）

新增 4 个 `App` 方法，它们是「一切皆命令」的一环：状态在 `App.ai_image` 里，界面只发命令、不直接改数据。

```rust
pub fn ai_move_reference(&mut self, from: usize, to: usize) -> bool
pub fn ai_move_reference_up(&mut self, index: usize) -> bool
pub fn ai_move_reference_down(&mut self, index: usize) -> bool
pub fn ai_swap_reference(&mut self, a: usize, b: usize) -> bool
```

每个方法都先调用 `ai_reference_order` 里的纯逻辑，失败时直接返回 `false`（数据未动）；成功时同步 `source`。

### `source` 与 `references[0]` 的同步

`ImageSession.source` 是「当前参考图」：`references` 的第一张。现有代码在添加（`ai_source_from_bytes`、`ai_reference_from_selection`）和移除（`ai_remove_reference`）时都会重设 `source = references.first().cloned()`。

排序改变了第一张是谁，若不同步，`source` 会留着旧的第一张，界面（`ai_aspect` 用 `source.width/height` 算宽高比、`ai_remix` 用 `source` 做重绘、`build_reference` 取 `source.png`）就会用错图。因此四个方法在重排成功后都执行：

```rust
self.ai_image.source = self.ai_image.references.first().cloned();
```

**性能取舍**：`SourceImage` 里 `png: Vec<u8>` 是完整 PNG 字节，整项克隆会拷贝这些字节。这里选择「整项克隆新的第一张」而不是「按字段改 `source`」，理由与代价：

- 整项克隆每次重排拷贝**一张**图的 PNG（参考图上限 `MAX_REFERENCES = 4`，且 `source` 本来就是 `references[0]` 的一份完整副本），与既有 `ai_remove_reference` / `ai_reference_from_selection` 的做法一致，代码路径统一、不会出现 `source` 与 `references[0]` 字段不一致的隐患。
- 若改成按字段改 `source`，可以避免拷贝，但需要 `source` 与 `references[0]` 的 `png` 保持两份不同的 `Vec`（`source` 只能持有一份数据），仍需在某处克隆一次，实际省不下来，反而多出「哪些字段要同步」的维护点。
- 排序是低频操作（一次用户拖拽一次），拷贝一次参考图的 PNG 不构成帧级负担，不违反 AGENTS.md 的「每帧不变慢」要求（排序不在任何逐帧路径上；`ai_reference_order_ui` 的逐帧部分只读 `references.len()` 与纹理句柄）。

## 界面接入（本次**未**改动 `ai_generate_docker.rs`）

界面代码在 `apps/tracedraw/src/ui/ai_reference_order_ui.rs`（新增文件），提供：

- `reference_row(app: &mut App, ui: &mut Ui, pictures: &[SourceImage], textures: &[Option<egui::TextureHandle>])`
  画出参考素材行：每张图一个缩略图（`Sense::click_and_drag`，可拖动），图下方两个小按钮（上移 `▲` / 下移 `▼`，到头时置灰），拖动时目标图用 `Tokens::ACCENT` 描边高亮；松手时调用 `app.ai_move_reference(from, to)`。
- 按钮提示复用既有语言包键 `docker.move_up` / `docker.move_down`（24 个语言包均已有，含中文），**未新增任何语言包键**。

### 后续合并者要做的事（一处改动）

在 `apps/tracedraw/src/ui/ai_generate_docker.rs` 的 `reference_materials()` 里，把现在的缩略图循环：

```rust
let refs = app.ai_image.references.clone();
...
ui.horizontal_wrapped(|ui| {
    for (i, r) in refs.iter().enumerate() {
        if let Some(tex) = texture(ui.ctx(), &r.png) { ... }
    }
});
```

换成：

```rust
let refs = app.ai_image.references.clone();
let textures: Vec<Option<egui::TextureHandle>> =
    refs.iter().map(|r| texture(ui.ctx(), &r.png)).collect();
crate::ui::ai_reference_order_ui::reference_row(app, ui, &refs, &textures);
```

注意三点：

1. `texture(ui.ctx(), &r.png)` 会**克隆整张 PNG**（`texture` 内部按字节哈希缓存纹理）。原代码在循环里对每张图各调一次；新代码先收集成 `Vec`，同样只调一次每张，克隆次数不变。但 `reference_materials` 顶部已有一次 `app.ai_image.references.clone()`（整表克隆，含全部 PNG），这是既有代码的既有开销，本次未改动、也不在排序路径上。
2. 若希望避免该整表克隆，可改为只克隆绘制所需的数据；但那属于 `ai_generate_docker.rs` 的改动范围，本次不碰。
3. `reference_row` 已经把「× 移除」按钮也画在了每张图下面（调用 `app.ai_remove_reference(i)`，与原逻辑一致），所以原来的移除按钮循环要一起去掉，不能两处都画。合并者也可以选择保留原按钮、只用排序行的两个箭头；此时把 `reference_row` 里画 `×` 的那一小段去掉即可。

若不接拖拽、只想要「上移/下移」按钮，最小改动是直接调用 `app.ai_move_reference_up(i)` / `app.ai_move_reference_down(i)`（这两个方法已就绪）。

### 「完全不碰界面就无法交付可用功能」的说明

排序的**逻辑与状态部分**已完整可用并有测试；但**用户可见的拖拽入口**必须由 `ai_generate_docker.rs` 的一处调用触发。该文件被另外三队并行开发，本次按要求未改。因此本分支交付的是「排序能力 + 一行可接的界面行」，界面接入步骤见上。

## 测试

新增测试共 **26** 个（全部为离线单元测试，无网络、无窗口）。

`apps/tracedraw/src/ai_reference_order.rs`（17 个，`mod tests`）：

- `a_picture_takes_the_place_it_is_dropped_on`：0 → 2，其余相对顺序不变。
- `a_picture_moves_backwards_too`：3 → 0。
- `a_picture_moves_to_the_last_place`：0 → 3。
- `a_place_that_is_not_there_leaves_the_list_alone`：`from` / `to` 越界（4、9）时返回 `false` 且列表不变。
- `a_picture_moved_to_its_own_place_changes_nothing`：`from == to` 返回 `false`。
- `an_empty_list_cannot_be_reordered`：空列表四种操作全部 `false`，不 panic。
- `a_picture_goes_one_place_earlier` / `a_picture_goes_one_place_later`：上移 / 下移一位。
- `the_first_picture_cannot_go_earlier` / `the_last_picture_cannot_go_later`：边界时不动数据。
- `a_place_that_is_not_there_cannot_go_earlier_or_later`：越界下标（4、99）不动数据。
- `a_very_large_place_cannot_go_earlier_or_later`：`usize::MAX` 不溢出、不 panic。
- `two_pictures_trade_their_places` / `trading_a_place_that_is_not_there_leaves_the_list_alone`。
- `a_moved_picture_keeps_its_own_data`：移动后该项的 `png` / `width` 不变。
- `a_picture_comes_back_to_its_place`：0 → 3 → 0 回到原顺序。
- `every_place_of_a_list_can_be_moved_to_every_other`：4×4 全组合穷举，校验返回值与「目标位是被移动项」「无丢失无重复」。

`apps/tracedraw/src/ai_image.rs`（8 个，`mod tests`）：

- `a_reference_picture_moves_to_another_place`：`App::ai_move_reference` 生效。
- `the_reference_picture_follows_the_first_of_the_list`：**排序后 `source` 与 `references[0]` 一致**（核心回归点）。
- `a_place_that_is_not_there_leaves_the_list_and_the_picture_alone`：失败时列表与 `source` 都不变。
- `a_reference_picture_goes_one_place_earlier_or_later`：上移 / 下移。
- `the_first_picture_cannot_go_earlier_and_the_last_cannot_go_later`：边界不动数据，`source` 不变。
- `two_reference_pictures_trade_their_places`：`ai_swap_reference`。
- `an_empty_list_cannot_be_reordered`：空列表四种操作安全。

`apps/tracedraw/src/ui/ai_reference_order_ui.rs`（2 个，`mod tests`）：

- `a_drag_remembers_the_place_it_started_at`：拖拽状态记住起始下标。
- `the_drag_is_kept_under_one_name`：拖拽状态的 Id 稳定（跨帧能找到）。

既有测试未删除、未修改。

## 验证情况

**本机没有 Rust 工具链**（`cargo` / `rustc` 均不存在），因此**未本地编译、未本地运行测试**。编译与测试由 GitHub Actions 云端验证。以下为本地实际执行的静态检查：

- `git diff --check`：通过（无空白错误、无冲突标记）。
- 未改动任何语言包，故未运行 `python3 scripts/ci/check_lang_keys.py`（无新增键；改动语言包时才需跑）。
- 人工核对：新增的非测试代码没有 `unwrap` / `expect` / `panic!` / `todo!`；`ai_reference_order.rs` 与 `ai_image.rs` 新增代码没有裸的文件索引；没有新增磁盘文件读写。
- 对照 `vendor/egui/src/` 源码逐个核对了用到的 egui API：`Ui::horizontal_wrapped`、`Ui::vertical`、`Ui::add`、`Ui::add_enabled`、`Ui::input`、`Ui::ctx`、`Context::data` / `data_mut`、`IdTypeMap::get_temp` / `insert_temp` / `remove`、`egui::Image::new(...).sense(...)`、`egui::Button::new(...).min_size(...).sense(...)`、`Painter::rect_stroke`、`Response::clicked` / `drag_started` / `rect`、`PointerState::latest_pos` / `primary_down` / `primary_released`、`Key::Escape`。
- 语言包：复用既有键 `docker.move_up` / `docker.move_down`（24 个语言包全部已有，中文为中文、其余为英文），未新增键，故语言包零改动。

## 未验证项

- **Rust 编译**（含 `cargo test -p tracedraw --lib`、`cargo clippy`）：本机无工具链，待云端 CI。
- **单元测试是否通过**：本机未运行，待云端 CI。
- **界面实际效果**（拖拽手柄、高亮、上移/下移按钮的观感与可用性）：本分支未接入 `ai_generate_docker.rs`，无法出图；待合并方接入后补截图。
- **拖拽在触控屏上的手感**：`ai_reference_order_ui` 记录了指针最后一次出现的位置（`DRAG_POS`），但未在真机验证。

## 回退方法

本分支只新增文件与追加方法，回退不影响既有功能：

1. 撤销提交：`git revert <commit>`（推荐，保留历史）。
2. 或直接丢弃分支：`git branch -D feat/e04-reference-order`（远端未推送，删除无副作用）。
3. 若已合并并想彻底移除：删除 `apps/tracedraw/src/ai_reference_order.rs`、`apps/tracedraw/src/ui/ai_reference_order_ui.rs`、`docs/fangcun/e04-reference-order.md`，并从 `lib.rs` / `ui/mod.rs` 去掉 mod 声明、从 `ai_image.rs` 去掉 4 个 `ai_move_reference*` / `ai_swap_reference` 方法及其测试。既有功能（参考素材 0–4 张、添加、移除）不受影响。

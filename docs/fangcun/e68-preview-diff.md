# E68 预览差异对比卡（Issue #285）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e68-preview-diff`
- 实现：`apps/tracedraw/src/assistant/preview_diff.rs`（纯逻辑，不依赖界面、网络、时钟、文件系统、线程或进程）
- 规格来源：Issue #285「预览差异对比卡」与任务书

## 范围与边界

助手的指令预览、本地离线解析预览和精确移动预览共用一张对比卡。
卡片常驻「尚未修改原稿」提示，列出勾选的步骤数和将应用的对象数。选区原始框
与预览框同时显示位置、宽高。包含字号调整时还显示前后最大字号。可用宽度
不足 480 时上下排列，达到 480 后左右并排。

纯逻辑模型只管理行、勾选和范围，不持有文档。勾选变化时，宿主先核对原始
快照，再按原顺序把选中的指令重新模拟在文档副本上。去掉前一步后，余下步骤
从正确的位置和字号开始。全部取消勾选时，预览框恢复为原始框，应用按钮不可用，
可以重新勾选。取消或关闭不写入文档、历史或保存状态。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_ROWS` | 行数上限，等于 `batch::MAX_STEPS`（20），与 `sequence` / `batch` 的计划上限一致 |
| `MAX_LABEL_CHARS` | 每行标签字符上限，`48` |
| `STACK_BELOW_PX` | 纵向堆叠的最大宽度阈值（像素），`480.0` |
| `DiffRow` | 一行：`step: usize`（稳定 id，即步骤下标）、`label: String`（由步骤类型生成的有界标签）、`before: Option<Rect>`、`after: Option<Rect>`（容差的变换前后几何框）、`changed: bool`（是否改变几何）、`checked: bool`（默认 `true`） |
| `DiffRow::new(step, label, before, after)` | 由调用方字段构建一行：标签截断到 `MAX_LABEL_CHARS`，`changed` 由前后框比较（容差 `1e-6`）得出，`checked` 默认 `true` |
| `DiffNotice` | 提示状态：`NotYetChanged`、`Applied`、`Cancelled`；`code()`、`message()` |
| `DiffError` | 拒绝原因：`DuplicateStep(usize)`、`UnknownRow(usize)`；`code()`、英文 `Display`、`std::error::Error` |
| `DiffLayout` | 布局：`SideBySide`、`Stacked` |
| `layout(width_px)` | 由宽度选择布局：宽度 `< STACK_BELOW_PX` 为 `Stacked`，否则 `SideBySide` |
| `PreviewDiff` | 对比卡本体，见下方方法 |
| `PreviewDiff::from_preview(&SequencePreview)` | 从真实预览生成，一步一行，全部勾选 |
| `PreviewDiff::from_rows(rows, &SequencePreview)` | 用调用方提供的行加预览生成；超限截断并置标志，重复步骤 id 拒绝，预览中没有的步骤 id 拒绝 |
| `rows(&self) -> &[DiffRow]` | 全部行，按步骤顺序 |
| `checked_rows(&self) -> Vec<&DiffRow>` | 已勾选的行 |
| `unchecked_count(&self) -> usize` | 未勾选行数 |
| `changed_count(&self) -> usize` | 改变几何的行数 |
| `total(&self) -> usize` | 行数 |
| `is_empty(&self) -> bool` | 是否无行 |
| `truncated(&self) -> bool` | 传入行是否被截断 |
| `notice(&self) -> DiffNotice` | 当前提示状态 |
| `is_not_yet_changed(&self) -> bool` | 是否尚未改动原图 |
| `set_checked(index, bool) -> Result<(), DiffError>` | 按行下标勾选或取消；下标不存在返回 `UnknownRow` |
| `check_all(&mut self)` / `uncheck_all(&mut self)` | 全选 / 全不选 |
| `apply_scope(&self) -> Vec<usize>` | 宿主将应用的步骤下标，有序、去重；仅当尚未改动原图时返回勾选行，应用或取消后返回空 |
| `mark_applied(&mut self)` | 标记已应用到原图（执行器成功后由宿主调用） |
| `cancel(&mut self) -> Vec<usize>` | 取消或关闭：提示变为 `Cancelled`，返回空范围，从不改动文档 |

```rust
use crate::assistant::preview_diff::{layout, DiffLayout, DiffNotice, PreviewDiff};

// 从真实的多步预览生成对比卡，默认全部勾选。
let mut diff = PreviewDiff::from_preview(&preview);
assert_eq!(diff.notice(), DiffNotice::NotYetChanged);

// 取消某一行：该行不进入应用范围。
let _ = diff.set_checked(1, false);
let scope = diff.apply_scope(); // 有序、去重的步骤下标

// 宿主把 scope 交给现有的 sequence / batch 执行器：一次撤销恢复原图。
// 成功后标记已应用；此时应用范围为空。
diff.mark_applied();

// 取消或关闭：不改动文档，也不返回任何应用范围。
let _ = diff.cancel();
```

## 规则

### 行与勾选语义

- 一行对应预览的一个步骤，`step` 是稳定 id（步骤下标），同一张卡内唯一。
- `label` 只由步骤类型生成：移动为方向加距离（如 `move up 3.0 mm`），字号为
  比例（如 `font size x1.20`）。标签不拼接用户自由文本，并截断到
  `MAX_LABEL_CHARS` 个字符，因此有界。
- `before` / `after` 取自 `StepPreview` 的变换前后框，用 `1e-6` 容差比较，浮点
  噪声不误判为改变。
- 每行默认 `checked = true`。宿主只应用已勾选的行。

### 应用范围与一次撤销

`apply_scope()` 返回已勾选行的步骤下标，按顺序排列且去重。宿主把这个下标列表
交给现有的 `sequence` 或 `batch` 执行器，作为一个计划一次性执行，因此：

- 一次撤销即可恢复原图（整个计划是一个撤销步）；
- 未勾选的行不在应用范围内，因此不会被应用；
- 执行失败时执行器自身回滚，原图保持不变。

应用成功后宿主调用 `mark_applied()`，此后 `apply_scope()` 为空。

### 取消规则

`cancel()` 只把提示状态改为 `DiffNotice::Cancelled` 并返回空范围。模块不持有
文档，`cancel()` 不会改动任何对象、历史或保存状态。取消后 `apply_scope()`
一直为空，避免误应用。

### 提示状态

| 状态 | `code()` | `message()` | 含义 |
|---|---|---|---|
| `NotYetChanged` | `not_yet_changed` | `The original has not been changed yet.` | 正在预览，原图尚未改动（初始状态） |
| `Applied` | `applied` | `The changes have been applied to the original.` | 勾选变更已应用到原图 |
| `Cancelled` | `cancelled` | `The preview was cancelled. The original is unchanged.` | 预览被取消或关闭，原图未变 |

`code()` 与 `message()` 均为固定英文，稳定不变。

### 布局阈值

`layout(width_px)` 依宽度决定布局：宽度严格小于 `STACK_BELOW_PX`（480.0 像素）
为 `Stacked`（上下堆叠），否则为 `SideBySide`（左右并排）。边界确定：宽度恰好
等于阈值时为 `SideBySide`。

### 有界与拒绝

- 行数上限 `MAX_ROWS`，与 `sequence` / `batch` 的计划上限一致；`from_preview`
  与 `from_rows` 超过上限时截断尾部并置 `truncated()` 标志，不无界增长。
- `from_rows` 拒绝重复的步骤 id（`DuplicateStep`），拒绝预览中不存在的步骤 id
  （`UnknownRow`）。
- `set_checked` 对不存在的行下标返回 `UnknownRow`。
- 标签统一截断到 `MAX_LABEL_CHARS`，标签来源仅为步骤类型，不回声用户文本。

## 错误码

| 变体 | `code()` | `Display` 示例 |
|---|---|---|
| `DiffError::DuplicateStep(usize)` | `duplicate_step` | `duplicate step id at row 2` |
| `DiffError::UnknownRow(usize)` | `unknown_row` | `unknown row 7` |

两个短码唯一、稳定、snake_case；`DiffError` 实现英文 `Display` 与
`std::error::Error`。消息只带整数的行号，不回声任何无界字符串。

## 测试

`assistant::preview_diff::tests` 共 13 项，全部使用 `App::headless()` 创建的文字
或矩形，并通过真实的 `sequence::from_text` / `sequence::build` 得到真实的多步
预览；不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `rows_follow_the_preview_steps_and_carry_bounded_labels` | 行数与预览步骤一致、标签来自步骤类型且有界、前后框存在、改变计数、初始提示 |
| `every_row_starts_checked` | 默认全部勾选，未勾选为 0 |
| `toggling_and_bulk_checks_update_the_counts` | 单行勾选/取消与全选/全不选后的计数 |
| `unchecked_rows_are_excluded_from_the_apply_scope` | 未勾选行不进入应用范围，切换后范围随之改变 |
| `the_apply_scope_is_ordered_and_distinct` | 应用范围有序且去重 |
| `cancel_moves_to_the_cancelled_notice_with_no_scope` | 取消后提示为 `Cancelled`、返回空范围、应用范围持续为空 |
| `the_notice_starts_not_yet_changed_then_applied` | 初始为未改动原图、消息固定，标记已应用后应用范围为空 |
| `duplicate_and_unknown_rows_are_refused` | 重复步骤 id、预览中不存在的步骤 id、不存在的行下标均被拒绝 |
| `rows_beyond_the_limit_are_truncated` | 超过 `MAX_ROWS` 的行被截断并置标志 |
| `layout_threshold_boundaries` | 阈值、阈值减一、0、阈值加一的布局确定 |
| `error_and_notice_codes_are_unique_and_stable` | 错误码与提示码唯一且稳定 |
| `the_error_displays_and_is_an_error` | `Display` 文本正确，可作为 `std::error::Error` 使用 |
| `an_empty_preview_is_empty_without_panicking` | 空预览得到空对比卡，不 panic |

## 接入方式

- `ui/assistant_docker/comparison.rs` 负责共享卡片与按钮。指令入口和精确移动入口由
  `ui/assistant_docker.rs` 调用，离线解析入口由 `assistant/panel.rs` 调用，各自持有独立预览。
- `assistant/sequence.rs` 保存初始步骤和可恢复的勾选状态。
  `with_checked` 校验原始快照后，利用 `apply_scope()` 选择指令并重新构建实际执行计划。
  未勾选的步骤不进入批次，后续追加指令沿用当前生效的步骤。
- `assistant/panel_input.rs` 与 `assistant/preview.rs` 拦截空选应用。
  文档、页面或选区变化后原预览只允许取消。应用继续使用既有的目标校验和批次执行器，
  对象锁定或计划过期时拒绝修改。一次撤销可恢复整个已应用批次。
- 新增文案为 `assistant.diff_unchanged`、`assistant.diff_selected`、`assistant.diff_include`
  和 `assistant.diff_font`，使用项目的 24 个语言包。

## 验证方法

在仓库根目录执行以下离线测试。

```sh
cargo test -p tracedraw --lib preview_diff
cargo test -p tracedraw --lib ui_pr356_shots
cargo test -p tracedraw --lib assistant::panel
cargo test -p tracedraw --lib assistant::sequence
cargo test -p tracedraw --lib ui::assistant_docker
```

`ui_pr356_shots` 使用虚构矩形，模拟鼠标取消第一项，核对后两步的实际位置，
再点应用并撤销。测试还检查 180、320、479、480 和 560 宽度时前后文本的位置、
控件边界与原稿未改动提示。截图可在 320 宽度以 100% 和 150% 比例记录。
其余集成测试覆盖全不选、重新勾选、取消、选区过期、精确移动和混选文字的后续指令。

手工验收时，可在空白文档中画一个矩形，选中后提交「上移 3 毫米，右移 4 毫米，
下移 2 毫米」。取消勾选第一项后，预览应仅右移 4 毫米并下移 2 毫米。点击取消应保持
矩形位置与保存状态。再次提交并按同样方式勾选，点击应用后一次撤销应回到初始位置。

## 回退

按提交整体回退模型、助手预览入口、语言包及相关测试和文档。本功能不改动文件格式或用户配置。

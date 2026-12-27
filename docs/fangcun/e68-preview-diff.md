# E68 预览差异对比卡（Issue #285）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e68-preview-diff`
- 实现：`apps/tracedraw/src/assistant/preview_diff.rs`（纯逻辑，不依赖界面、网络、时钟、文件系统、线程或进程）
- 规格来源：Issue #285「预览差异对比卡」与任务书

## 范围与边界

本模块为助手的「预览 / 已应用变更对比卡」提供纯逻辑模型：把多步预览
（`sequence::SequencePreview`）的每一步渲染成一行，每行带一个勾选框，由勾选
决定宿主是否应用该步。模块只负责数据与少量操作：行的生成、勾选、计数、
应用范围、提示状态、窄宽度布局阈值与类型化错误；不做界面渲染，不含 24 种
语言包键，也不改动现有的助手面板。

模块本身不持有 `&mut App`，因此不会修改文档；真正的改动由宿主用
`apply_scope()` 返回的步骤下标交给现有的 `sequence` / `batch` 执行器完成。整段
预览在一个批次里执行，一次撤销即可恢复原图，未勾选的行不进入应用范围，因而
不会被应用。

本次不做界面，因此没有截图、没有语言包键，也未改 `docs/features.md`、
`DesignTasks-v1.1.csv` 或其他模块行为。对比卡界面、24 种语言键与截图在后续
PR 完成。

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

`apps/tracedraw/src/assistant/mod.rs` 在 `preview` 之后注册一行：

```rust
pub mod preview_diff;
```

后续 PR 在助手面板绘制对比卡：对每行显示标签、变换前后框与勾选框；用户取消
勾选时调用 `set_checked`；点「应用」时把 `apply_scope()` 的步骤下标交给现有
执行器，成功后调用 `mark_applied()`；点「取消 / 关闭」时调用 `cancel()`。宽度
变化时用 `layout(width)` 选择左右并排或上下堆叠。多语言键与截图在后续 PR 补齐。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib assistant::preview_diff
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照真实源码逐项复核 `sequence::SequencePreview`、`StepPreview`、
  `Intent`、`MoveDirection`、`Rect` 的字段与导入路径，以及 `batch::MAX_STEPS`
  的取值；按编译器视角检查所有权、借用、类型与全部测试断言；确认非测试代码
  没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，没有对用户或
  文件数据的裸索引，没有 `std::fs`、`std::env`、`std::process`、时钟、网络或
  线程调用，无 em dash，未改动其他模块，仅新增本文件、`mod.rs` 一行与本文档。
- 未验证：真实编译与 `cargo test` 运行结果、`cargo clippy --tests` 告警、
  `rustfmt` 格式检查、wasm32 构建；需要云端 CI 运行上面的命令确认。

## 可回退方法

删除 `apps/tracedraw/src/assistant/preview_diff.rs`、`docs/fangcun/e68-preview-diff.md`，
并移除 `apps/tracedraw/src/assistant/mod.rs` 中的 `pub mod preview_diff;` 一行即可。
该模块自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响预览、
批次执行或其他功能。

# E143 图层拖拽自动展开（Draw Layer Drag Auto-Expand）

对应 GitHub Issue #459「【开发任务】E143 图层拖拽自动展开」。本文件说明该功能的规则、接口与边界；纯逻辑实现见 `apps/tracedraw/src/layer_drag_expand.rs`。本次不含界面接入、语言包与截图（由后续 PR 负责）。

- 分支：`feat/e143-layer-drag-expand`（基于最新 `origin/main`）。
- 依赖：复用 `crate::layer_tree` 的 `RowId` 与 `RowKind` 作为行标识与行类型，保证插入位置与文档树一致；不复制 `layer_tree` 的任何扁平化逻辑。
- 改动：新增 `layer_drag_expand.rs` 与本文档；`apps/tracedraw/src/lib.rs` 新增一行 `mod layer_drag_expand;`（紧邻 `pub mod layer_tree;`）。不改动其他任何文件，不改 `crates/core`，不改界面与语言包。

## 目标与范围

实现「把图层行拖到折叠的组上时自动展开目标组并显示插入指示线，拖拽取消恢复原状态」的纯逻辑：

- 一个显式拖拽状态机：空闲（idle）、拖拽某行（dragging）、悬停目标行（hovering），以及终态：已提交（committed）与已取消（cancelled）。非法转移返回错误而不 panic。
- 无时钟的自动展开计时：用确定性的驻留计数器（对同一个折叠容器的连续悬停次数）配可配置阈值。悬停足够久才展开；未达阈值就离开不展开；悬停已展开的组或叶子不改变任何状态。
- 精确记录本次拖拽自动展开了哪些容器（受 `MAX_AUTO_EXPANDED` 限制），以便取消时精确恢复：取消后，本次拖拽展开的每个容器都重新折叠，其他容器保持不变。
- 由文档结构计算插入指示线：给定悬停行、指针在该行内的比例（0.0 到 1.0，非有限数拒绝）以及该行的深度与子节点信息，判定落点在行前、行后，还是容器内部，并按与文档树一致的形式报告父容器与插入下标。拒绝把行放进自身或其子孙内部。
- 拒绝把行放到被拖动行自身上；拒绝深于 `MAX_DEPTH` 的目标。
- 一切有界：为行数、深度、标识长度定义 `MAX_*` 常量；拒绝控制字符与超长文本；拒绝非有限比例与越界值。
- 一个实现 `std::error::Error` 与 `Display` 的类型化错误枚举，固定英文消息（不回显输入），`code(&self) -> &'static str` 返回唯一稳定的 snake_case 编码。

范围外（后续 PR）：界面绘制、语言包文案、截图、与真实面板拖拽手势的接线。

## 模块边界与分工

- 本模块只做纯逻辑，不含界面、语言包、时钟、文件访问、网络，桌面端与浏览器（wasm32）共用同一份代码。
- 宿主（后续接入）负责：从 `crate::layer_tree` 的扁平化结果里读出被悬停行的 `RowState`（id、类型、深度、父容器、同级下标、子节点数、祖先链、是否折叠、显示标签），驱动状态机，并按返回的 `Indicator` 画插入线；在取消时按返回值把相应容器折叠回去。
- 本模块不扁平化树、不持有 `App`、不持有文档引用，只接收宿主传入的单个 `RowState`。行标识与行类型来自 `layer_tree`，因此指示线报告的父容器与下标与文档树一致。
- 自动展开只记录「本次拖拽展开的容器」；不记得用户在此之前手动展开或折叠的状态，因此不会误折叠用户原本已展开的组。

## 公开接口

公开上限常量：

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_ROWS` | 200 | 悬停行可报告的子节点数上限，超出返回 `TooManyRows` |
| `MAX_DEPTH` | 32 | 落点最大层级，超过返回 `RowTooDeep` |
| `MAX_AUTO_EXPANDED` | 64 | 单次拖拽最多自动展开的容器数 |
| `MAX_ID_CHARS` | 128 | 行标签最大字符数，超出返回 `LabelTooLong` |
| `MIN_DWELL` / `MAX_DWELL` | 1 / 600 | 驻留阈值允许范围 |
| `DEFAULT_DWELL` | 6 | 默认驻留阈值 |
| `EDGE_BAND` | 0.25 | 行首 / 行尾的「行前 / 行后」判定带，中间为「内部」 |

主要类型与方法：

```rust
use crate::layer_drag_expand::{
    DragController, DragPhase, DragError, Indicator, Placement, RowState, HoverEvent,
};

// 行：宿主为每个被悬停行构造一个。
RowState {
    id: RowId, kind: RowKind, depth: usize, parent: Option<RowId>,
    index: usize, child_count: usize, ancestors: Vec<RowId>,
    collapsed: bool, label: String,
}

// 控制器：阈值必须在 MIN_DWELL 到 MAX_DWELL 之间。
let mut drag = DragController::new(6)?;      // 或 DragController::default()
drag.begin(row_id)?;                          // Idle -> Dragging
let event: HoverEvent = drag.hover(state)?;   // Dragging -> Hovering（可反复）
drag.leave()?;                                // Hovering -> Dragging
let line: Indicator = drag.indicator(0.5)?;   // 只看不算，计算插入线
let line: Indicator = drag.commit(0.5)?;      // Dragging/Hovering -> Committed
let restored: Vec<RowId> = drag.cancel()?;    // Dragging/Hovering -> Cancelled
```

- `DragPhase`：`Idle`、`Dragging`、`Hovering`、`Committed`、`Cancelled`；`code()` 给出稳定编码。
- `Placement`：`Before`、`After`、`Inside`；`code()` 给出 `before` / `after` / `inside`。
- `RowState::is_container()`：`Layer`、`Group`、`ClipFrame` 为容器。
- `HoverEvent { expanded, dwell }`：本次悬停是否触发展开，以及更新后的驻留计数。
- `Indicator { placement, parent, index, target, label }`：落点方式、父容器（`None` 表示页面图层列表层）、同级下标、所依据的悬停行、该行的有界标签。
- 只读访问器：`phase()`、`dragged()`、`hovered()`、`dwell()`、`threshold()`、`auto_expanded()`。
- `DragError` 变体与稳定编码：

| 变体 | code | 触发 |
|---|---|---|
| `IllegalTransition` | `illegal_transition` | 当前阶段不允许该动作 |
| `RowTooDeep` | `row_too_deep` | 落点深于 `MAX_DEPTH` |
| `TooManyRows` | `too_many_rows` | 子节点数超过 `MAX_ROWS` |
| `MalformedRow` | `malformed_row` | 深度与祖先链长度不一致 |
| `LabelTooLong` | `label_too_long` | 标签超过 `MAX_ID_CHARS` |
| `LabelControlChar` | `label_control_char` | 标签含控制字符 |
| `BadThreshold` | `bad_threshold` | 驻留阈值越界 |
| `NoDropTarget` | `no_drop_target` | 没有可计算的悬停目标 |
| `NonFiniteFraction` | `non_finite_fraction` | 比例非有限数 |
| `FractionOutOfRange` | `fraction_out_of_range` | 比例不在 0.0 到 1.0 之间 |
| `SelfDrop` | `self_drop` | 放到被拖动行自身上 |
| `DescendantDrop` | `descendant_drop` | 放进自身或子孙内部 |

## 架构说明

- 状态机（`DragController` 的 `phase` 字段）：
  - `Idle`：仅 `begin` 合法。
  - `Dragging`：`hover` 进入 `Hovering`；`leave` 幂等；`cancel` 进入 `Cancelled`；`commit` 因无悬停目标返回 `NoDropTarget`。
  - `Hovering`：`hover` 仍在 `Hovering`（切换目标行）；`leave` 回 `Dragging`；`commit(fraction)` 先算插入线，合法则 `Committed`，非法则报错且保持 `Hovering`；`cancel` 进入 `Cancelled`。
  - `Committed` / `Cancelled`：终态，任何动作返回 `IllegalTransition`。
- 无时钟自动展开（`hover` 内）：
  - 只有当悬停行是「容器、当前折叠、且不在本次已自动展开集合中」时才计数。
  - 同一个折叠行连续悬停：驻留计数加一；换到别的行或离开则计数清零。
  - 计数达到阈值且未超过 `MAX_AUTO_EXPANDED` 时，把该行记入自动展开集合并返回 `expanded = true`；达到上限后不再展开（不报错，只是不展开）。
  - 悬停已展开容器、叶子、或正在被拖动的行本身：不计不展开。
- 插入线（`indicator`）：先校验比例有限且在 0.0 到 1.0；再校验目标深度；再拒绝放到自身（`SelfDrop`）或放进自身 / 子孙内部（祖先链包含被拖动行时为 `DescendantDrop`）。随后：
  - 比例 `< EDGE_BAND`：`Before`，父为悬停行的父容器，下标为悬停行的同级下标。
  - 比例 `> 1 - EDGE_BAND`：`After`，下标为同级下标加一（饱和加法）。
  - 中间带且悬停行是容器：`Inside`，父为悬停行本身，下标为其子节点数（追加到末尾）；若 `depth >= MAX_DEPTH` 则返回 `RowTooDeep`。
  - 中间带且悬停行是叶子：比例 `< 0.5` 为 `Before`，否则 `After`。
- 取消（`cancel`）：用 `std::mem::take` 取出自动展开集合原样返回并清空，宿主据此把每个容器重新折叠；不返回用户原本就展开的容器，也不返回未改动的行，因此「只有本次拖拽展开的容器被折叠」。

## 数据说明

- 行标识 `RowId`：来自 `crate::layer_tree`，为 `Layer(LayerId)` 或 `Shape(ShapeId)`；接口中透传，不做任何切片或 `[]` 索引。
- `RowState.depth` 必须等于 `ancestors.len()`（图层行为 0，对象行为每层祖先加一）；不一致返回 `MalformedRow`。
- `child_count` 是悬停容器的子节点数；`Inside` 的下标即取该值。
- `index` 是悬停行在同类同级中的位置；`Before` 取其原值，`After` 取加一。
- 标签 `label` 只用于携带可显示名称，校验控制字符与长度上限；本模块不回显标签内容到错误消息中。
- 全部计数使用 `usize` / `u32` 与饱和加法；比例是 `f64`，只做有限性与区间判定，测试中不做浮点位级相等比较。

## 测试

`apps/tracedraw/src/layer_drag_expand.rs` 的 `#[cfg(test)] mod tests` 共 20 项确定性离线测试，使用虚构枚举 id，不访问时钟、文件或网络：

| 测试 | 覆盖点 |
|---|---|
| `legal_transitions_reach_each_phase` | 走遍所有合法转移，抵达 committed 与 cancelled |
| `illegal_transitions_are_refused` | 空闲 / 终态 / 重复 begin / 无目标 commit / 空闲 indicator 等非法转移 |
| `dwell_below_threshold_does_not_expand` | 阈值以下不展开，计数递增 |
| `dwell_at_threshold_expands` | 恰好阈值展开 |
| `dwell_above_threshold_expands_once` | 超过阈值只展开一次 |
| `leaving_before_threshold_does_not_expand` | 未达阈值离开不展开，返回后计数重来 |
| `hovering_expanded_group_or_leaf_changes_nothing` | 悬停已展开组与叶子不改变状态 |
| `switching_targets_resets_the_dwell` | 切换目标清零，回到原行需重新累计 |
| `auto_expanded_bookkeeping_is_bounded` | 自动展开集合受 `MAX_AUTO_EXPANDED` 限制 |
| `cancel_restores_the_exact_collapsed_state` | 取消精确恢复：只返回本次展开的容器 |
| `indicator_before_after_inside_container` | 容器行的前 / 后 / 内部三种落点 |
| `indicator_leaf_middle_falls_before_or_after` | 叶子行中间带的最近侧落点 |
| `dropping_onto_itself_is_refused` | 放到自身被拒且保持 Hovering |
| `dropping_into_a_descendant_is_refused` | 放进子孙被拒，外层同级允许 |
| `too_deep_target_and_inside_are_refused` | 深层目标与在深度上界容器内部被拒 |
| `non_finite_and_out_of_range_fractions_are_refused` | 非有限与越界比例被拒，边界值接受 |
| `label_control_and_length_are_refused` | 控制字符与超长标签被拒，边界长度接受 |
| `row_count_and_malformed_rows_are_refused` | 子节点超限与深度 / 祖先链不一致被拒 |
| `bad_threshold_is_refused` | 阈值越界被拒，边界与默认值正常 |
| `error_codes_and_display_are_stable` | 每个错误码唯一且 snake_case，Display 固定 ASCII，实现 std Error |

注册模块后在仓库根目录运行：

```sh
cargo test -p tracedraw --lib layer_drag_expand
cargo clippy --workspace --tests
```

本机没有 Rust 工具链（无 `cargo` / `rustfmt` / `clippy`），按任务约定未在本地编译或运行测试，结果由云端 CI 确认。

## 未接入界面的说明

- 本次只提交纯逻辑，不绘制插入线、不接拖拽手势、不改图层面板，也不新增任何语言包键。
- 后续接入时由宿主提供：被悬停行的 `RowState`、驱动 `begin` / `hover` / `leave` / `commit` / `cancel`，并按 `Indicator { placement, parent, index, target }` 画线；`cancel` 返回的 `Vec<RowId>` 用于把相应容器折叠回去。
- 插入线文案、拖拽提示等用户可见字符串在接入时经 i18n 表提供，不在本模块内写死。

## 回退步骤

本次仅新增一个纯逻辑模块、`lib.rs` 一行 `mod layer_drag_expand;` 注册与本文档，无数据迁移、无依赖或配置变化。

- 常规回退：`git revert <提交>`。
- 手工回退：删除 `apps/tracedraw/src/layer_drag_expand.rs` 与本文档，并删除 `apps/tracedraw/src/lib.rs` 中新增的一行 `mod layer_drag_expand;`，即可完全恢复到改动前，不影响任何已有功能与测试。

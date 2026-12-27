# E71 连接检查结果区（Issue #288）

- 日期：2026-12-27
- 基线：`origin/main` `606ae6e`
- 分支：`feat/e71-connection-result`
- 实现：`apps/tracedraw/src/connection_result.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统，wasm32 安全）
- 规格来源：Issue #288「连接检查结果区」与任务书

## 范围与边界

本模块把连接管理器对四项能力（`Capability`：文本、视觉、图像生成、放大）的检查结果，
整理成结果表用的行模型：每行一项能力，带状态、耗时、受限的失败原因与可选的受限详情文本，
支持按状态筛选、按状态计数、展开详情，以及重新检查后的刷新。

- 只新增一个纯逻辑模块、`lib.rs` 中一行 `mod connection_result;`，以及本中文文档。
- 不改 `ui/connections.rs`、`ui/theme.rs` 或任何既有模块，不做界面渲染，不加 24 个语言包键，不附截图。
  这些留到后续 PR（见「接入方式」）。因此本次 PR 保持 Draft。
- 复用真实能力类型：直接用 `crate::assistant::capability_check` 里的
  `Capability`、`Outcome`、`CapabilityChecks`、`Failure`（其 `key()`），不复制枚举、不重复错误文本。
- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程；
  非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。

## 状态表

`CheckStatus` 有四个状态，各带稳定的 snake_case `code()`，可由真实 `Outcome` 映射：

| 状态 | `code()` | 含义 | 由哪些 `Outcome` 映射 |
|---|---|---|---|
| `NotDeclared` | `not_declared` | 连接未声明该能力，未发送请求，显示为不可用 | `Outcome::Unsupported(_)` |
| `Pending` | `pending` | 已声明但尚未检查 | `Outcome::Unchecked` |
| `Success` | `success` | 检查通过 | `Outcome::Passed { .. }` |
| `Failure` | `failure` | 检查失败 | `Outcome::Failed(_)` |

## 行模型 `CheckRow`

一行由 `Capability`、`CheckStatus`、耗时、失败原因、可选详情组成。字段私有，只能经构造函数建立，
因此边界恒成立：

- 耗时 `elapsed_ms: Option<u64>`，超过 `MAX_ELAPSED_MS` 的取值被夹到上限。
- 失败原因 `reason: Option<String>`，超过 `MAX_REASON_CHARS` 的文本按字符边界截断。
- 详情 `detail: Option<String>`，超过 `MAX_DETAIL_CHARS` 的文本按字符边界截断。

构造函数：`pending(cap)`、`not_declared(cap)`、`success(cap, elapsed)`、`failure(cap, elapsed, reason)`，
以及 `with_detail(detail)` 追加详情。访问器：`capability()`、`status()`、`elapsed_ms()`、`reason()`、`detail()`。
从 `Outcome::Passed` 映射时把模型的 id 记为详情 `model=<id>`；从 `Outcome::Failed` 映射时原因取
该失败已有的 `Failure::key()`，不复述、不回显任何消息或密钥。

## 过滤与计数

`ResultFilter` 取值为 `All`、`Success`、`Failure`、`Undeclared`，各带稳定 `code()`：
`all`、`success`、`failure`、`undeclared`。

- `rows(filter)`：返回匹配该筛选的行，始终按 `Capability::ALL` 顺序。
- `counts()`：返回 `StatusCounts`，含 `not_declared()`、`pending()`、`success()`、`failure()`、`total()`、
  `get(status)`，统计所有行（不受当前筛选影响）。
- `is_empty(filter)`：该筛选下是否没有行。
- `has_failures()`：是否存在失败行。

## 展开与刷新规则

- 展开集合以能力为键，最多 `MAX_EXPANDED = Capability::ALL.len()` 项（每项能力至多一次）。
  `set_expanded(cap, bool)`、`toggle_expanded(cap)`、`is_expanded(cap)`、`expanded_count()`。
- 视图另存一个当前筛选 `filter()`，由 `set_filter()` 设置。
- `refresh(rows)` 原子替换状态、耗时、原因与详情，并明确：
  - 保留：当前筛选；所有仍然存在的能力的展开状态。
  - 丢弃：不再存在的能力的展开状态。
  - 行一律按 `Capability::ALL` 顺序存储。
- 刷新拒绝「同一能力出现多次」（`DuplicateCapability`）与「行数超过能力数」（`TooManyRows`）。
  任一拒绝都发生在改动之前，因此失败的刷新让视图保持原样，不残留半更新。

## 换行规则

`reason_lines(capability, width_chars) -> Vec<String>` 把某能力的失败原因切成多行，便于窄面板显示：

- 按字符边界切分，ASCII 与中文都不会把一个字符切成两半。
- 行数不超过 `MAX_REASON_LINES`；放不下时最后一行是省略号行 `ELLIPSIS`（`...`）。
- `width_chars` 为 0（放不下任何字符，确定性处理）返回空列表；没有原因的行同样返回空列表。

## 有界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_ELAPSED_MS` | `600_000` | 耗时上限（毫秒），超出被夹到此值 |
| `MAX_REASON_CHARS` | `400` | 失败原因字符上限 |
| `MAX_DETAIL_CHARS` | `400` | 详情文本字符上限 |
| `MAX_REASON_LINES` | `4` | `reason_lines` 最多返回的行数 |
| `MAX_EXPANDED` | `Capability::ALL.len()` | 同时展开的能力数上限 |
| `ELLIPSIS` | `...` | 原因被截断时的省略号行 |

## 接口

| 项 | 说明 |
|---|---|
| `CheckStatus` | `NotDeclared`、`Pending`、`Success`、`Failure`；`code()` |
| `CheckRow` | 行模型；`pending`、`not_declared`、`success`、`failure`、`with_detail` 与各访问器 |
| `ResultFilter` | `All`、`Success`、`Failure`、`Undeclared`；`code()`、`matches(status)` |
| `StatusCounts` | 各状态计数；`not_declared()`、`pending()`、`success()`、`failure()`、`total()`、`get(status)` |
| `ConnectionResultView` | 结果表本体；`new`、`from_checks`、`from_outcomes`、`from_rows`、`refresh`、`row_count`、`rows`、`row`、`counts`、`is_empty`、`has_failures`、`filter`、`set_filter`、`is_expanded`、`set_expanded`、`toggle_expanded`、`expanded_count`、`reason_lines` |
| `ConnectionResultError` | 刷新拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

`from_checks(&CapabilityChecks)` 直接读真实容器；`from_outcomes(&[(Capability, Outcome)])` 读一段真实结果切片，
缺失的能力补成 `NotDeclared` 行，保证结果表总按 `Capability::ALL` 列出全部能力；
`from_rows(Vec<CheckRow>)` 读调用方自备的行，同样校验重复与行数。

## 错误码

`ConnectionResultError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `TooManyRows` | `too_many_rows` | `too many rows for the capability set` |
| `DuplicateCapability` | `duplicate_capability` | `a capability appears more than once` |

## 测试

`connection_result::tests` 共 17 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `status_codes_and_row_defaults` | 四种状态 `code()`；行默认值；耗时夹上限；原因与详情的字符上限 |
| `counts_and_filters` | 各状态计数、`total`、`get`；各筛选行数；`has_failures`；空视图 |
| `filtering_keeps_capability_order` | 乱序输入后按 `Capability::ALL` 顺序存储；成功、失败、未声明各按能力顺序筛选 |
| `expansion_toggles_and_stays_bounded` | 展开切换；四项全展开达上限；不会超过上限；收起 |
| `expansion_survives_a_refresh` | 重新检查后展开状态保留，状态被新值替换 |
| `refresh_replaces_rows_and_drops_stale_expansions` | 刷新替换行并丢弃已不存在能力的展开；滤镜保留 |
| `duplicate_capability_is_refused` | 重复能力被拒，视图不变 |
| `too_many_rows_are_refused` | 行数超能力数被拒，视图不变 |
| `failed_refresh_preserves_state` | 刷新失败时行、展开、滤镜全部保持 |
| `reason_lines_wrap_ascii_without_splitting_chars` | ASCII 换行按宽度切分且能拼回原文 |
| `reason_lines_wrap_chinese_without_splitting_chars` | 中文换行按字符边界切分，绝不切半字，可拼回原文 |
| `reason_lines_width_zero_is_empty` | 宽度 0 返回空；无原因返回空 |
| `reason_lines_are_bounded_with_an_ellipsis` | 超长原因截到 `MAX_REASON_LINES` 行，末行为省略号 |
| `error_codes_are_unique_and_non_empty` | 错误短码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文本正确；可作为 `std::error::Error` |
| `from_outcomes_and_from_checks_map_real_outcomes` | 由真实 `Outcome` 切片构建：状态、`model=` 详情、失败键 `conn.cap_err_unauthorized`、缺失补 `NotDeclared` |
| `extreme_input_never_panics` | 空刷新、超长原因、`u64::MAX` 耗时、极大/宽度 1、空切片、空原因均不 panic |

## 接入方式（后续 PR）

下一个 PR 在连接面板（`ui/connections.rs` 一侧）渲染结果表：调用
`ConnectionResultView::from_checks(&panel.checks)` 或按筛选 `view.rows(filter)` 逐行绘制，
`view.reason_lines(cap, 宽度)` 画展开后的失败原因，`view.counts()` 画状态计数徽标，
`view.set_expanded`/`toggle_expanded` 绑定展开控件，重新检查后用 `view.refresh(rows)` 更新。
同一后续 PR 补 24 个语言包键（状态名与错误文本走 i18n 表）和界面截图。本次逻辑模块自带英文固定文本与稳定短码，
界面层据此映射，不改动本模块的纯逻辑边界。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照 `capability_check.rs` 逐项复核 `Capability`、`Capability::ALL`、`Outcome`、`CapabilityChecks`、
  `Failure::key()` 的真实签名；按编译器视角检查了所有权、借用、类型、`E0716` 临时值与结构体字面量是否漏字段；
  确认非测试代码无 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，无 `std::fs`、时钟、网络或线程，
  无对用户或文件数据的裸索引，字符串换行只在字符边界切分；无 em dash；未改动其他模块。
- 未验证：真实编译与 `cargo test` 结果、`cargo clippy --workspace` 告警、`rustfmt` 格式、wasm32 构建；
  以云端 CI 为权威，可用以下命令确认：

```sh
cargo test -p tracedraw --lib connection_result
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 可回退方法

删除 `apps/tracedraw/src/connection_result.rs` 与 `docs/fangcun/e71-connection-result.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod connection_result;` 一行即可。该模块自包含，
没有其他模块引用，也没有界面或语言包改动，回退不影响连接管理、主题或其他功能。

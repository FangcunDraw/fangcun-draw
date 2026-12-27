# E67 助手会话历史抽屉逻辑（Issue #284）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e67-history-drawer`
- 实现：`apps/tracedraw/src/assistant/history_drawer.rs`（纯逻辑，不依赖界面、网络、时钟、线程、环境、进程或文件系统，可在 wasm32 上编译）
- 规格来源：Issue #284「助手会话历史抽屉」与任务书

## 范围与边界

助手的会话历史抽屉已有一条纯逻辑的规则模块。本模块负责会话行模型、标题搜索、
置顶与最近的分组、两步删除（带待确认令牌）、单级撤销，以及有界列表与空状态。

模块是被动的：界面、会话存储和时间戳都归宿主所有。`SessionRow::new` 接受宿主
传入的 `updated_at_ms`，`HistoryDrawer` 只存储和排序交给它的行。模块内没有界面
渲染，不做网络请求，不读时钟，不访问环境、进程、线程或文件。所有集合与字符串
都有上限：抽屉最多保存 `MAX_SESSIONS` 行，标题最多 `MAX_TITLE_CHARS` 个字符，
搜索词按 `MAX_QUERY_CHARS` 个字符截断。

助手面板通过独立的本地记录模块和抽屉接入这些规则，新增文案由 24 个语言包提供。

## 行模型与边界

`SessionRow` 字段：

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | `String` | 宿主识别会话的稳定标识，去空白后非空、不含控制字符 |
| `title` | `String` | 抽屉显示的标题，去空白后非空、不超过 `MAX_TITLE_CHARS`、不含控制字符 |
| `updated_at_ms` | `u64` | 会话最后变更时刻（毫秒），由宿主提供 |
| `pinned` | `bool` | 是否置顶 |
| `message_count` | `u32` | 会话内的消息条数 |

`SessionRow::new(id, title, updated_at_ms, pinned, message_count)` 校验 id 与标题，
违例返回 `HistoryError`。不提供绕过校验的构造路径。

常量：

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_SESSIONS` | 256 | 抽屉保存的会话行数上限 |
| `MAX_TITLE_CHARS` | 120 | 标题字符上限 |
| `MAX_QUERY_CHARS` | 64 | 搜索词字符上限 |

## 排序、分组与搜索规则

稳定显示顺序：置顶行在前；同一置顶状态下按 `updated_at_ms` 降序；时间相同按
`id` 升序。该顺序由 `rows()`、`filtered()`、`search()` 共用。

筛选 `HistoryFilter`：

| 变体 | `code()` | 含义 |
|---|---|---|
| `All` | `all` | 全部会话 |
| `Pinned` | `pinned` | 仅置顶会话 |

搜索：对 `title` 做 ASCII 大小写不敏感的匹配，并对中文等其它文字按普通子串匹配。
实现先把标题和搜索词中的 ASCII 字母折叠为小写（非 ASCII 字符原样保留），再做
子串包含判断。空搜索词匹配全部会话。搜索词由 `SearchQuery::new` 构造：含控制字符
被拒绝；超长按 `MAX_QUERY_CHARS` 个字符截断。

分组 `grouped(filter, query)` 返回 `Vec<HistoryGroupSection>`，先 `Pinned` 组后
`Recent` 组；空组省略。组内顺序沿用上面的稳定顺序（置顶组按时间降序、最近组按时间
降序）。当筛选为 `Pinned` 时只有置顶组。

`HistoryGroup` 取值：`Pinned`（`code()` 为 `pinned`）、`Recent`（`code()` 为
`recent`）。

## 删除与撤销流程

删除是两步流程，避免误删：

1. `request_delete(id)` 校验会话存在后返回一个 `DeleteToken`（类型化的待确认令牌，
   携带 id 与自增序号），并把该令牌记为待确认。重复请求会以新序号覆盖旧请求，旧
   令牌随之作废。会话不存在返回 `NotFound`。
2. `confirm_delete(token)` 校验令牌与待确认请求的 id 和序号都一致后移除该行，返回
   被移除的行，并把它放入单级撤销槽 `last_deleted`。令牌不匹配返回 `StaleToken`；
   没有待确认请求返回 `NoPendingDeletion`。
3. `cancel_delete(token)` 以同样方式校验后丢弃待确认请求，不删除任何行。

单级撤销：`undo_delete()` 取出 `last_deleted` 中的行并放回抽屉，然后清空撤销槽，
因此一次删除只能撤销一次。没有可撤销的行返回 `NothingToUndo`；撤销前若同 id 的会话
已被重新加入返回 `UndoConflict`；抽屉已满返回 `SessionLimit`。撤销失败时该行仍保留
在撤销槽中，可再次尝试。

`last_deleted()` 返回当前仍可撤销的那一行（`Option<&SessionRow>`）。

`add` 校验唯一 id 与容量（`DuplicateId`、`SessionLimit`）；`remove` 直接按 id 移除，
不进入确认流程，也不触碰待确认请求或撤销槽。

## 接口

| 项 | 说明 |
|---|---|
| `SessionRow` | 行模型：`id`、`title`、`updated_at_ms`、`pinned`、`message_count` |
| `SessionRow::new(...)` | 校验 id 与标题并构造行 |
| `SearchQuery` | 有界、已校验的搜索词：`new`、`as_str`、`is_empty` |
| `HistoryFilter` | `All`、`Pinned`；`code()` 返回稳定 snake_case |
| `HistoryGroup` | `Pinned`、`Recent`；`code()` |
| `HistoryGroupSection` | 一个分组及其有序 `rows` |
| `DeleteToken` | 待确认删除的不透明令牌：`id()`、`serial()` |
| `HistoryDrawer` | 抽屉：`new`、`is_empty`、`len`、`get`、`add`、`remove`、`set_pinned`、`rows`、`search`、`filtered`、`grouped`、`request_delete`、`confirm_delete`、`cancel_delete`、`last_deleted`、`undo_delete` |
| `HistoryError` | 拒绝原因，带稳定 `code()` 与英文 `Display`，实现 `std::error::Error` |

## 错误码

| 变体 | `code()` | 含义 |
|---|---|---|
| `HistoryError::EmptyId` | `empty_id` | id 去空白后为空 |
| `HistoryError::EmptyTitle` | `empty_title` | 标题去空白后为空 |
| `HistoryError::TitleTooLong` | `title_too_long` | 标题超过 `MAX_TITLE_CHARS` |
| `HistoryError::ControlCharacter` | `control_character` | 某字段含控制字符 |
| `HistoryError::DuplicateId` | `duplicate_id` | 该 id 的会话已存在 |
| `HistoryError::SessionLimit` | `session_limit` | 抽屉达到 `MAX_SESSIONS` |
| `HistoryError::NotFound` | `not_found` | 没有该 id 的会话 |
| `HistoryError::NoPendingDeletion` | `no_pending_deletion` | 没有待确认的删除 |
| `HistoryError::StaleToken` | `stale_token` | 令牌与待确认删除不匹配 |
| `HistoryError::NothingToUndo` | `nothing_to_undo` | 没有可撤销的删除 |
| `HistoryError::UndoConflict` | `undo_conflict` | 撤销前该 id 已被重新加入 |

`Display` 使用固定英文文案，不回显被拒的原始输入。

## 测试

`assistant::history_drawer::tests` 共 21 项，全部为纯逻辑测试，不联网、不读时钟、
不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `add_and_remove_sessions` | 增加、移除、`get`、`len`、移除不存在项 |
| `duplicate_ids_and_the_session_limit_are_refused` | 重复 id 与超过 `MAX_SESSIONS` |
| `pin_toggle_moves_a_row_to_the_front` | 置顶切换改变顺序、置顶项领先、置顶不存在项报错 |
| `order_uses_updated_desc_then_id` | 时间降序、相同时间按 id 升序 |
| `search_is_ascii_case_insensitive` | ASCII 大小写不敏感搜索 |
| `search_matches_chinese_as_a_substring` | 中文子串、空搜索词返回全部 |
| `search_without_a_match_is_empty` | 无命中返回空 |
| `filters_keep_all_or_only_pinned` | `All` 与 `Pinned` 筛选、`code()` |
| `grouping_puts_pinned_before_recent` | 置顶组在前、最近组内按时间降序、组码 |
| `grouping_with_pinned_filter_omits_the_recent_section` | 仅置顶筛选时省略最近组 |
| `delete_is_confirmed_with_the_token` | 请求后确认才移除、`last_deleted` 记录 |
| `delete_can_be_cancelled` | 取消请求保留行 |
| `stale_or_missing_tokens_are_refused` | 缺会话请求、旧令牌作废、新令牌生效 |
| `undo_restores_the_last_deleted_row` | 撤销恢复行、撤销槽清空、二次撤销报错 |
| `undo_reports_conflicts_and_an_empty_slot` | 空撤销槽、id 冲突、失败保留撤销槽 |
| `query_is_bounded_and_validated` | 搜索词截断、控制字符拒绝 |
| `session_row_bounds_and_validation` | 标题空/超长、id 与标题控制字符、合法行字段 |
| `rows_are_bounded_after_a_bulk_load` | 批量装载后 `rows()` 保持有界且最新在前 |
| `error_codes_are_unique_and_snake_case` | 11 个错误码唯一、非空、snake_case |
| `error_display_and_error_trait_are_fixed_english` | `Display` 固定英文、实现 `Error`、`source` 为 `None` |
| `extreme_inputs_never_panic` | 超长标题与搜索词、空抽屉各操作均不 panic |

## 接入方式

`apps/tracedraw/src/assistant/mod.rs` 在 `history` 之后注册一行：

```rust
pub mod history_drawer;
```

### 助手面板接入

在助手的指令框下点开「会话历史」。抽屉内的列表单独滚动，按置顶、今天、昨天和
更早分组，日期使用本地时区。搜索框即时筛选摘要，上下键移动焦点，回车展开或收起
只读详情。长标题截断显示，悬停可读全名。置顶和删除按钮保留独立热区，支持 Tab
访问。置顶、取消置顶、删除及清空都需要确认，取消后保留原记录。

- `apps/tracedraw/src/assistant/sessions.rs` 将本地提交归为操作类型，连续追问随
  本次绘图的会话记录。每条最多 32 次提交，超过则另起一条。达到 256 条后提示清理，
  不自动淘汰较早的会话。暂停记录后保留已有摘要。
- `apps/tracedraw/src/ui/assistant_docker/sessions.rs` 使用 `SessionRow` 和
  `HistoryDrawer` 的排序、筛选、两步删除及取消。查看会话不会重放指令、改写草稿、
  切换当前预览或操作画布。
- `Settings.assistant_sessions` 随本机偏好保存操作类别、本地编号、更新时间、置顶和
  暂停状态。不会写入指令原文、模板展开值、对象、文档名、连接设置或脚本。
  旧设置默认空列表，重置偏好时保留本地会话。删除会话不删除图稿或撤销记录。

## CI 说明

本模块只用标准库，无新增依赖，`wasm32-unknown-unknown` 可编译。基线与分支已在文首
标注。合并前用固定工具链 1.97.0 保持 `cargo clippy --workspace` 无警告
（库 crate 以 `-D warnings` 运行），并跑 `cargo test -p tracedraw --lib
assistant::history_drawer`。

## 验证与回退

建议命令：

```sh
cargo test -p tracedraw --lib assistant::history_drawer
cargo test -p tracedraw --lib ui::assistant_docker::sessions::tests
```

`ui_pr395_shots` 覆盖 180、240、320、340 点宽的布局、键盘导航、过滤、置顶、
删除保护和偏好序列化。指定 `FANGCUN_SHOTS` 输出目录可生成 100% 与 150% 渲染样图。
其余测试覆盖本地日期分界、损坏条目隔离、暂停记录及只读详情与当前预览共存。

回退前备份设置文件。撤销本 PR 后旧版本将忽略新增的 `assistant_sessions` 字段，
旧版重写偏好时可能丢弃该字段，重新升级后可从备份恢复。无需转换图稿。

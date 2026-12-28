# E106 结果收藏与评级

对应 issue #422【开发任务】E106 结果收藏与评级。本页描述仓库中已经落地的纯逻辑模块
`apps/tracedraw/src/ai_result_favorites.rs`，只讲实际存在的接口与行为，不讲尚未实现的部分。

## 目标与范围

结果卡支持星标收藏与 1 到 5 级评级，并提供收藏过滤入口与收藏夹视图所需的数据。收藏与评级
随文档保存，不外发。验收要求拆解如下：

- 收藏与评级即时生效并持久化：由 `FavoriteStore` 的即时修改方法加 `export_json` /
  `import_json` 承担，调用方负责把导出的文本随文档一起保存。
- 收藏过滤可用：由 `FavoriteFilter` 与 `FavoriteStore::select` / `select_ids` 承担。
- 评级不改变结果数据本身：商店只保存“id + 收藏标志 + 评级”，不持有任何结果负载，因此改
  评级不可能改到图片、提示词或结果的任何其它部分。
- 逻辑与渲染测试覆盖：本模块自带 21 个单元测试，覆盖逻辑；渲染与界面不在本模块内。
- 语言包与界面由后续 PR 负责：本模块不含任何界面代码、字符串字面量或语言包条目。

## 模块边界与分工

本模块是纯逻辑，边界非常清楚：

- 不做任何 I/O：不碰 `std::fs`、`std::env`、`std::process`、`std::time::Instant`、
  `SystemTime::now`、线程和网络，因此可在 `wasm32-unknown-unknown` 下编译。持久化由调用方
  拿到 `export_json()` 的文本后自己完成，读回时把文本交给 `import_json()`。
- 不碰界面：不含 `egui`，不生成任何用户可见字符串，语言包与界面留给后续 PR。
- 不持有结果数据：只按 id 记录收藏标志和评级；评级不改动结果本身。
- 不依赖文档模型：不引用 `tracedraw_core` 的任何类型，只依赖标准库和 `serde_json`（读取用
  的 JSON 值类型 `serde_json::Value`，工程已在 `apps/tracedraw/Cargo.toml` 中声明
  `serde_json.workspace = true`）。
- 在 `apps/tracedraw/src/lib.rs` 中以 `mod ai_result_favorites;` 挂载，紧邻其它 `ai_*`
  模块。

## 公开接口

### 常量

均为 `pub`，用于约束各种上界：

- `FAVORITES_VERSION: u64 = 1`：本版本唯一收发的文档版本号。
- `MIN_RATING: u8 = 1`、`MAX_RATING: u8 = 5`：评级取值的闭区间。
- `MAX_ENTRIES: usize = 256`：商店最多保存的 id 数量。
- `MAX_ID_BYTES: usize = 64`：单个 id 的最大字节长度。
- `MAX_JSON_BYTES: usize = 65_536`：`import_json` 接受的最大文档字节数。
- `MAX_NESTING_DEPTH: usize = 8`：`import_json` 接受的最大嵌套层数。
- `MAX_FILTER_RESULTS: usize = 128`：单次过滤最多返回的 id 数量。

### `FavoriteEntry`

`pub struct FavoriteEntry { pub id: String, pub favorite: bool, pub rating: Option<u8> }`，
派生 `Debug, Clone, PartialEq, Eq, Hash`。它是商店对一个结果知道的全部内容。

### `FavoriteFilter`

`pub enum FavoriteFilter`，派生 `Debug, Clone, Copy, PartialEq, Eq, Hash`：

- `All`：全部条目。
- `FavoritesOnly`：仅收藏条目。
- `MinRating(u8)`：评级不低于给定值的条目（不限是否收藏）。
- `FavoritesWithMinRating(u8)`：收藏且评级不低于给定值的条目。

两个带评级的过滤在评级超出 `MIN_RATING..=MAX_RATING` 时返回
`FavoriteError::RatingOutOfRange`。

### `FavoriteError`

`pub enum FavoriteError`，派生 `Debug, Clone, Copy, PartialEq, Eq, Hash`，实现
`fmt::Display` 与 `std::error::Error`（`source()` 恒为 `None`）。共 15 个变体，每个变体有
唯一、稳定的 snake_case 代码 `code(&self) -> &'static str`，以及一段固定的英文
`Display` 消息，消息不重复输入内容。变体与代码对应如下：

- `RatingOutOfRange` -> `rating_out_of_range`
- `InvalidId` -> `invalid_id`
- `ForbiddenCharacter` -> `forbidden_character`
- `TooManyEntries` -> `too_many_entries`
- `UnknownId` -> `unknown_id`
- `DuplicateId` -> `duplicate_id`
- `EmptyEntry` -> `empty_entry`
- `MalformedDocument` -> `malformed_document`
- `DocumentTooLarge` -> `document_too_large`
- `DocumentTooDeep` -> `document_too_deep`
- `NotAnObject` -> `not_an_object`
- `UnknownField` -> `unknown_field`
- `MissingField` -> `missing_field`
- `WrongType` -> `wrong_type`
- `UnsupportedVersion` -> `unsupported_version`

另提供 `FavoriteError::ALL: [FavoriteError; 15]`，按声明顺序列出全部错误，供测试与文档使用。

### `FavoriteStore`

`pub struct FavoriteStore { marks: BTreeMap<String, Mark> }`，派生
`Debug, Clone, PartialEq, Eq, Default`。公开方法如下：

- `new() -> FavoriteStore`：空商店，等价于 `Default`。
- `len() -> usize`、`is_empty() -> bool`：条目数量与是否为空。
- `contains(&str) -> bool`：是否有该 id 的条目。
- `is_favorite(&str) -> bool`：是否被星标（不存在的 id 视为未星标）。
- `rating(&str) -> Option<u8>`：评级，未评级或不存在为 `None`。
- `entry(&str) -> Result<FavoriteEntry, FavoriteError>`：取条目；先校验 id 格式
  （空、超长、含控制字符会被拒），再在不存在时返回 `UnknownId`。
- `set_favorite(&str, bool) -> Result<bool, FavoriteError>`：设置收藏标志，返回设置后的
  标志；不改动评级；新 id 在商店已满时返回 `TooManyEntries`。
- `toggle_favorite(&str) -> Result<bool, FavoriteError>`：翻转收藏标志，返回翻转后的标志；
  不存在的 id 视为未收藏，因此会尝试收藏，商店已满时可能返回 `TooManyEntries`。
- `set_rating(&str, u8) -> Result<(), FavoriteError>`：设置评级，评级须在
  `MIN_RATING..=MAX_RATING`，否则 `RatingOutOfRange`；不改动收藏标志；新 id 受
  `MAX_ENTRIES` 约束。
- `clear_rating(&str) -> Result<(), FavoriteError>`：清除评级，保留收藏标志；只含评级的
  id 会被移除；不存在的 id 被接受且不改变任何内容（可重复调用）。
- `remove(&str) -> Result<(), FavoriteError>`：删除条目；不存在时 `UnknownId`。
- `clear()`：清空商店。
- `entries() -> Vec<FavoriteEntry>`：按规范顺序返回全部条目。
- `select(FavoriteFilter, usize) -> Result<Vec<FavoriteEntry>, FavoriteError>`：按过滤返回
  条目；`limit` 会被裁剪到 `MAX_FILTER_RESULTS`。
- `select_ids(FavoriteFilter, usize) -> Result<Vec<String>, FavoriteError>`：同上，但只返回
  id。
- `export_json() -> String`：导出为版本 1 的 JSON 文本（见“数据说明”）。
- `import_json(&mut self, &str) -> Result<(), FavoriteError>`：严格读入版本 1 文档；失败时
  商店保持原状，绝不部分应用。

规范顺序（所有列表一致）：收藏条目在前，其次评级更高者在前，最后 id 更小者在前；无评级按 0
计。

## 架构说明

- 商店内部是一个 `BTreeMap<String, Mark>`，`Mark` 为私有结构，含 `favorite: bool` 与
  `rating: Option<u8>`。用 `BTreeMap` 使同类键的遍历本身有序，最终顺序再由 `entry_order`
  按“收藏、评级、id”三级排序统一确定，保证任何列表的输出稳定可复现。
- 空条目不会驻留：`write_mark` 在标志为假且评级为 `None` 时删除该 id，因此商店不会积累空
  条目。
- 容量控制集中在 `room_for`：已存在的 id 永远允许修改；新 id 仅在未达 `MAX_ENTRIES` 时允许。
- 导入分两步：先把文档完整解析、校验进一个全新的 `BTreeMap`（`candidate`），全部通过后才
  `self.marks = candidate` 整体替换，任何一步返回错误都不会触碰现有商店。
- 防深递归：`import_json` 在真正解析前先用 `nesting_depth` 统计字符串之外的方括号/花括号
  层数，超过 `MAX_NESTING_DEPTH` 直接拒绝，避免恶意深嵌套把 JSON 解析器拖入过深递归。
- 导出用固定的字段顺序手写文本，浮点与多余空白都不产生，因此同一商店总写出同一段文本。

## 数据说明

文档格式（版本 1）：

```json
{"version":1,"entries":[{"id":"result-1","favorite":true,"rating":4}]}
```

- 顶层只允许 `version` 与 `entries` 两个字段，缺一或多一都会被拒（`MissingField` /
  `UnknownField`）。`version` 必须是数字且等于 `FAVORITES_VERSION`，否则
  `UnsupportedVersion`。`entries` 必须是数组，否则 `WrongType`。
- 每个条目只允许 `id`、`favorite`、`rating` 三个字段，三者都必填。`id` 为非空、长度不超过
  `MAX_ID_BYTES` 字节且不含控制字符的字符串（`check_id` 校验）；`favorite` 为布尔；
  `rating` 为 `null` 或 1 到 5 的整数，其它数字取 `RatingOutOfRange`，非数字类型取
  `WrongType`。
- 条目既未收藏又无评级（`favorite == false` 且 `rating == null`）会被拒为 `EmptyEntry`。
- 同一文档里重复的 id 被拒为 `DuplicateId`。
- 文档字节数超过 `MAX_JSON_BYTES` 被拒为 `DocumentTooLarge`；条目数超过 `MAX_ENTRIES` 被
  拒为 `TooManyEntries`；嵌套超过 `MAX_NESTING_DEPTH` 被拒为 `DocumentTooDeep`；非法 JSON
  被拒为 `MalformedDocument`；顶层不是对象被拒为 `NotAnObject`。
- 文本转义只处理 `"` 与 `\` 两个字符。控制字符在进入商店前就已被 `check_id` 拒绝，所以
  导出时无需也无法序列化控制字符。
- 上界自洽：`MAX_ENTRIES` 个 `MAX_ID_BYTES` 字节、且每个字符都需要转义的 id，导出的文档仍
  短于 `MAX_JSON_BYTES`（有专门测试验证），因此正常导出的文档一定能被本模块读回。

## 测试

模块内 `#[cfg(test)] mod tests` 共 21 个测试，全部为确定性测试，不依赖时间、随机数或外部
资源。覆盖范围：

- 空商店行为与空文档往返。
- 评级必须是 1 到 5 的整数，越界拒绝且不落库；评级可清除，清除只含评级的 id 会移除条目。
- 收藏标志的翻转与上报，重复设置幂等。
- 评级与收藏互不影响，条目只含 id、标志、评级三样。
- 未知 id 与非法 id 的区分；id 在任何写入前先校验（空、超长、控制字符）。
- 容量上限 `MAX_ENTRIES`：满时拒绝新 id，已有 id 仍可改，删一个腾出空间。
- 四种过滤的匹配结果与规范顺序（收藏优先、评级降序、id 升序）。
- 过滤结果被 `MAX_FILTER_RESULTS` 限幅，`limit` 小于上界时按 `limit` 截断，`limit` 为 0
  返回空。
- 带评级的过滤在评级越界时返回 `RatingOutOfRange`。
- 导出导入往返保留全部字段与顺序，含需要转义的 id。
- 满商店导出仍不超过 `MAX_JSON_BYTES`。
- 严格导入对每一类坏文档（非 JSON、非对象、未知字段、缺字段、错类型、错版本、越界评级、
  非法 id、空条目）逐一拒绝，且每次都保持商店不变。
- 重复 id 被拒且不部分应用。
- 超长文档、深嵌套文档被拒。
- 合法导入整体替换旧商店。
- 条目数超过 `MAX_ENTRIES` 被拒，少一条即可读入。
- 错误代码唯一、为 snake_case、消息为固定 ASCII 英文且不含输入回显，`Display` 与
  `std::error::Error` 一致。
- 大量极端与畸形输入不触发 panic。

## 未接入界面的说明

本模块目前只提供纯逻辑，尚未接入任何界面：没有结果卡的星标/评分控件，没有收藏过滤入口，
也没有独立的收藏夹视图。按 issue #422 的验收，语言包与界面由后续 PR 负责。届时界面层只需
调用 `FavoriteStore` 的公开方法，并把 `export_json()` 的文本随文档保存、从文档读回后交给
`import_json()` 即可；渲染与 i18n 都在那一层完成。

## 已知限制

- 存储只保存结果 id 与标记（收藏、评级），不保存任何结果数据；结果被删除后的清理由宿主调用 `remove` 负责。
- id 的长度上界 `MAX_ID_BYTES` 按字节计算；导出时只转义引号与反斜杠，控制字符在建库时已被拒绝。
- 导入是整体替换：文档里没有的 id 会从存储中消失，失败时原存储保持不变。
- 过滤结果最多 `MAX_FILTER_RESULTS` 条，超出部分按规范顺序截断，不做分页。
- 收藏随文档保存由宿主负责：模块只提供 `export_json` / `import_json` 的文本，不写任何文件。

## 回退步骤

本模块在 `lib.rs` 中只有一行 `mod ai_result_favorites;`，且没有任何其它模块引用它，因此回退
很轻量：

1. 删除 `apps/tracedraw/src/lib.rs` 中的 `mod ai_result_favorites;` 一行（保留其余 `mod`
   声明不变）。
2. 删除 `apps/tracedraw/src/ai_result_favorites.rs`。
3. 删除本文件 `docs/fangcun/e106-result-favorites.md`。

三步完成后即回到该功能未引入的状态，不影响文档读写、界面或其它模块。

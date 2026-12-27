# E181 主要面板触摸目标审计（#497）

本次交付静态检查、自测和分面板整改计划。保留桌面布局、Rust 代码和现有 CI 配置。
基线 `5489ca3` 的主要面板样本有 **29 处**点击尺寸请求低于 32 点，尚未清零。

## 复现

在仓库根目录运行，使用 Python 3 标准库，不启动应用。

```sh
python3 scripts/ci/test_check_touch_targets.py
python3 scripts/ci/check_touch_targets.py --report-only
python3 scripts/ci/check_touch_targets.py --report-only --show-review \
  apps/tracedraw/src/touch_bars.rs \
  apps/tracedraw/src/ui/ai_*.rs apps/tracedraw/src/ui/assistant_docker* \
  apps/tracedraw/src/ui/connection*.rs apps/tracedraw/src/ui/provider_cards.rs \
  apps/tracedraw/src/ui/objects_docker* apps/tracedraw/src/ui/properties_*.rs \
  apps/tracedraw/src/ui/panel_*.rs apps/tracedraw/src/ui/welcome.rs \
  apps/tracedraw/src/ui/settings_cards.rs apps/tracedraw/src/ui/options.rs
```

默认递归检查 `apps/tracedraw/src/ui` 和独立的 `touch_bars.rs`，也可传入多个 Rust 文件或目录。
输出包含文件、行号、分类、调用名和宽高。`--minimum 32` 设定两边各自的下限，等于下限即达标。
默认有 `small` 返回 1，无此项返回 0。`--report-only` 只列清单，参数或读取错误仍返回 2。
`--show-review` 追加需要复核的 `dynamic` 和 `layout` 行。

| 基线静态结果 | Rust 文件 | small | dynamic | layout | ok |
|---|---:|---:|---:|---:|---:|
| 默认范围 | 238 | 113 | 174 | 136 | 9 |
| 上述主要面板和触控条对照 | 39 | 29 | 24 | 28 | 2 |

## 怎么读结果

- 按 #497 的触摸场景取 32 个 egui 逻辑点，100% 且每点一像素时相当于 32 px。
  [E57](e57-panel-density.md) 的桌面行高有 18、24、30 点三档，不能直接当作触控下限。
  [Touch 工作区](../behavior/workspaces.md#touch) 通常放大到 1.4 倍，手机布局不放大。
  `touch_bars.rs:26,256` 已为画布触控条分配 36 点，内部 20 点图标不单独计数。
- `small` 表示至少一条已知边低于下限，另一边未知时显示 `?`。`ok` 表示两个已知值都达标。
  扫描含 `Sense::click()` 或 `click_and_drag()` 的 `allocate_exact_size`、`allocate_rect` 和
  `interact`，另识别 `objects_docker.rs` 的 `hot` 方形交互区。只追踪相邻的不可变矩形绑定、
  `allocate_space` 分配、数值和简单的文件级浮点常量加减。悬停、纯绘制、注释、字符串和
  常见测试块不参与判断。
- `dynamic` 表示可识别点击调用，但静态值不足以判定。`layout` 单列按钮的 `min_size`、
  `add_sized` 及 `allocate_at_least` 等布局约束。例如最小宽度 0 允许内容撑开，不代表按钮宽 0。
- 统计单位是源码调用点，同一个循环可能产生多个按钮。脚本不解析完整 Rust 语法，不展开宏，
  不追踪跨函数传参、变量形式的 Sense 或自动布局按钮。布局扩展、裁剪、嵌套响应及设备缩放
  都会影响最终命中范围。静态结果只用于定位，不能证明屏幕上的实际可点面积。

## 整改顺序

以下行号相对 `apps/tracedraw/src/ui/`。数字只计脚本的 `small`，另列手工追踪的候选位置，
覆盖 [E100](e100-panel-regression.md) 的主要场景及共用面板。优先在触摸布局为每项分配独立空间，
保持图标尺寸。空间不足时换行或移入更多菜单，避免扩大点击矩形后重叠。

| 顺序与面板 | small | 定位与计划 |
|---|---:|---|
| 1 共用标题与标签 | 2 | `panel_header.rs:59-60` 关闭、固定和折叠共用 22×22，`panel_tab_row.rs:159,210` 标签高 25，更多为 28×25。增加标题栏、标签行高度和按钮槽，按可用宽度重算溢出项。 |
| 2 图层树 | 15 | `objects_docker.rs:716-730,1195-1305,2348-2451,2673-2857` 展开、眼睛、打印、锁和效果为 14、18 或 20 点。一起调整行高、缩进和操作列间距，复核底栏 24 点按钮（2975 行）与拖拽行的边界。 |
| 3 属性 | 6 | `properties_classic.rs:131,196,443,509,548,599` 布局、色样、线宽、虚线选择及折叠区高 14 至 26 点。扩大整行及下拉箭头槽，另核对 `properties_cards.rs:132-144` 的 24 点宽重置区与标题区分界。 |
| 4 AI 四个模式 | 1 | `ai_generate_docker.rs:232-233` 清空为 24×24。先给它留足宽度，再分配提示词标题。手工追踪 `ai_mode_strip.rs:118-157` 的 26 点高分段及 `ai_result_cards.rs:130,184,199` 的最大 28 点操作和 22 点丢弃按钮，按 32 点重算列数和间距。 |
| 5 连接 | 2 | `connection_rows.rs:104-105` 展开详情 22 点，`connection_secret.rs:14-15,93-103` 显示、粘贴、清空共用 28 点。为三项预留独立位置，窄屏时换到输入框下方。 |
| 6 设置 | 3 | `options.rs:908,960,5799` 搜索结果、页面列表和命令行高 22、22、24 点。同步增加行距、滚动范围和拖拽槽。手工追踪 `settings_cards.rs:377,431` 的返回和重置为 26 点，需同步重排搜索框与卡片。 |
| 7 助手 | 0 | `assistant_docker/sessions.rs:205,289-309` 经辅助函数注册的固定、删除各 24 点。将右侧预留从 48 增到至少 64 点，避免抢占整行展开。复核 `assistant_docker.rs:762,770,1288,1296,1489` 的 28 至 30 点按钮布局。 |
| 8 欢迎页 | 0 | `welcome.rs:208` 主按钮请求 240×64。最近文件行和缩略图经 `956-979,1082-1086` 共用移除逻辑，使用 20 点矩形。触摸下预留可发现的 32 点入口，验证移除不会同时打开文件。 |

每组修改后重跑对应文件检查。对 `dynamic`、`layout` 和跨函数项，在手机宽度与普通宽度、
100% 和 150% 下读取实际交互矩形，检查裁剪、中心与边缘点击、相邻操作、滚动和拖拽。
桌面三档密度再做回归。以上是后续验收计划，本次只跑了脚本自测和仓库源码检查。

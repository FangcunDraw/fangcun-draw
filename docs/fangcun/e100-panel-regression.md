# E100 面板视觉回归（#317）

在仓库根目录运行 `python3 scripts/visual/panel_regression.py`。脚本只用 Python 3 标准库，
以 Cargo 离线模式运行 `cargo test -p tracedraw --lib panel_regression:: -- --test-threads=1`。
需提前备好项目工具链和依赖缓存。脚本等待 Cargo 构建与测试的上限为 30 分钟。
测试使用虚构样例、软件渲染，无需桌面窗口、真实密钥或在线服务。

默认输出为 `target/panel-regression/`，可用 `--output 目录` 或环境变量 `FANGCUN_PANEL_SHOTS`
指定。每次先在空临时目录渲染，核对 20 张 PNG 的完整性和像素尺寸后再替换旧图。
即使 Cargo 筛选到零项测试，旧截图也不能让本次运行通过。打开输出目录中的 `index.md`
可逐个查看两档截图，文件名为 `<场景>-100.png` 和 `<场景>-150.png`。

| 场景 | 100% | 150% |
|---|---|---|
| ai-create、ai-remix、ai-vector、ai-draw | 340×680 | 510×1020 |
| assistant、connections、layers、properties | 340×680 | 510×1020 |
| settings | 1024×780 | 1536×1170 |
| welcome | 1024×680 | 1536×1020 |

## 复核与更新

同平台复核运行 `python3 scripts/visual/panel_regression.py --compare`。缺图、损坏、尺寸错误或
基线不一致都返回非零状态并报告文件名。比较按操作系统和架构分开，基线保存在输出目录的
`baseline/` 下。PNG 字节不同会提示复核，字体或编码变化也可能触发差异。
首次建立或确认变动后更新本机基线，请先查看截图，再使用 `--update-baseline`。
基线与截图均无需提交。软件渲染不能代替原生窗口验收。

已有单独运行的渲染任务时，可按以下方式只校验新图，避免重复构建。时间戳文件须在该次渲染前创建。
首次检查后可在最后一行追加 `--update-baseline` 保存刚刚看过的这一组，或追加 `--compare` 比较基线。

```sh
export FANGCUN_PANEL_SHOTS="$PWD/target/panel-regression"
mkdir -p "$FANGCUN_PANEL_SHOTS"
touch "$FANGCUN_PANEL_SHOTS/before"
CARGO_NET_OFFLINE=true cargo test -p tracedraw --lib panel_regression:: -- --test-threads=1 &&
python3 scripts/visual/panel_regression.py --check-only --since "$FANGCUN_PANEL_SHOTS/before"
```

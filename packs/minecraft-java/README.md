# Minecraft Java 版声景

播放器通过 [声景接口第一版](https://github.com/Ann5t/IGMP/blob/main/docs/声景接口第一版.md) 发送事件。音乐、天气和局部声源的规则都在本目录。试听方法见[声景库首页](../../README.md)。游戏音频不随源码提供。

## 曲间改设置时会怎样

- 正在播的曲子继续播放。按「下一首」仍可立即切歌。
- 在留白中改为「5 秒」，从改动时起最多再等 5 秒。已有等待只剩 2 秒，就继续等这 2 秒。调回原版不会重新计时。
- 「较频繁」把普通场景的等待上限缩到 10 分钟。菜单原版间隔为 1 至 30 秒，选择「5 秒」后按 5 秒处理。首曲直接播放，旧版本也能选其他间隔。这两项是 IGMP 的使用约定。
- 改间隔不重建环境、不重发相同的资源清单。菜单只准备音乐，回到世界后按环境音开关恢复准备和播放。切换环境音不会改变同一种子、相同场景和曲长下的音乐抽选。

[历史版 MusicManager](https://github.com/mahtomedi/minecraft/blob/main/src/main/java/net/minecraft/client/sounds/MusicManager.java) 会用当前场景上限约束剩余等待。[历史场景定义](https://github.com/mahtomedi/minecraft/blob/main/src/main/java/net/minecraft/sounds/Musics.java) 给出普通游戏和菜单的间隔。不同版本的抽样差异见[版本核对记录](https://github.com/Ann5t/IGMP/blob/main/docs/Java版调研.md)。IGMP 在事件发生时更新截止时间，保留[按版本抽样](src/music.rs)的实现。不会为倒计时每秒唤醒 20 次。

## r5 验证

从声景库根目录运行以下命令。播放器路径可替换为本地配套工作树。没有原版音频时使用合成试听。

```sh
python -B tools/sdk.py --player ../IGMP
cargo test --locked -p igmp-world
python -B tools/verify.py --player ../IGMP --seconds 1500
```

[回归测试](src/tests.rs) 覆盖 12 个版本段、5 种地点设置与 3 档间隔的组合，以及设置切换、雨声续播、资源临时不可用和更早的天气事件。检查其他版本请保留已签署的历史修订，在独立目录构建预览。

本地用播放器 `90a053c` 验证 r5。8 小时模拟时间内，原生与 WebAssembly 的 3172 次事件决策一致。用本机已有音频加速渲染 25 分钟内容，23 次起声均使用已缓存的游戏音频，未出现削波或被拒绝的安排。Windows 另做了短时静音设备切换和 r4 → r5 → r4 离线回退检查。上述结果不代表在真机上连续运行了 8 小时，也不覆盖所有原版群系和特殊场景。

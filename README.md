<p align="center">
  <img src="docs/igmp.png" width="208" alt="">
</p>

<h1 align="center">IGMP 声景库</h1>

<p align="center">
  <strong>下一首，什么时候响起？</strong><br>
  用曲目表或模拟规则编排声音。
</p>

<p align="center">
  <a href="#贡献声景"><strong>做第一个声景</strong></a>　·　<a href="#在本机试听">本机试听</a>
</p>

<p align="center">
  <img src="docs/soundscapes.svg" width="820" alt="雨中的林间小屋与霓虹舞台，两边由三条像素音轨相连。">
</p>

这里维护 Minecraft Java 版和云顶之弈 S10 的模拟规则、风景和构建工具。一个声景包告诉 [IGMP](https://github.com/Ann5t/IGMP) 何时起曲、何时留白、哪些声音能一起响。

只想听？[下载播放器预览版](https://ann5t.github.io/igmp-site/#download)，两个声景都已随包提供。游戏录音需[另行获取](https://ann5t.github.io/igmp-site/#soundtracks)。

## 贡献声景

先在 `packs/` 下建一个目录。每个声景都有一份 `pack.json`，播放器统一处理界面、设备、缓存和后台播放。

- **只想排几首曲子**　复制[溪流示例](CONTRIBUTING.md#新增简单曲库)，放入一段自己的音频。`"gap_ms": 60000` 会在曲终后留白一分钟。只需要清单和音频。
- **想让音乐跟着事件走**　从[最小可运行算法](tests/probe/src/lib.rs)开始。模拟程序接收事件，返回播放安排、界面文字和下次唤醒时间。[如何编写模拟算法](CONTRIBUTING.md#新增模拟算法)
- **准备提交**　按[验证步骤](CONTRIBUTING.md#验证与交付)检查，写清素材来源、使用条件和听感变化。请勿提交第三方游戏录音、录像、个人数据或密钥。

## Minecraft Java 版

**玩家走进小屋，雨还在下。** [玩家行为](packs/minecraft-java/src/explorer.rs)决定何时回家，[环境模拟](packs/minecraft-java/src/ambient.rs)判断头顶是否有遮挡，[雨声规则](packs/minecraft-java/src/ambient/rain.rs)控制声音怎样淡出。[音乐调度](packs/minecraft-java/src/music.rs)依照版本、地点与曲间留白选曲。

r13 默认跟随一名模拟玩家。采木、搭屋、下矿都会改变周围的声音。在「设置 → 自动世界」选「仅漫游」可关掉玩家动作。首次使用须确认资源说明，随后按需获取官方音频。默认世界约 400 MiB，缺少原曲时可能先听到合成示例。

[世界规则](packs/minecraft-java/README.md) · [声景清单](packs/minecraft-java/pack.json) · [试听原创雨声小样](https://ann5t.github.io/igmp-site/?scene=rain)

## 云顶之弈 S10 · 强音争霸

**同一轮选秀，有人先入场，有人还在等。** 八名模拟玩家共用[卡池和商店规则](packs/tft-set10/src/sim/market.rs)。[对局模拟](packs/tft-set10/src/sim/lobby.rs)按存活玩家的血量安排入场批次，[编曲时间线](packs/tft-set10/src/score.rs)让音乐在等待时变轻、轮到你时恢复。

r13 在本机模拟一局，跟随其中一人的阵容组合旋律、和声与鼓点，无需连接游戏。默认在本机边播边合成原创分轨，离线也能听。可导入有权使用的立体声 WAV，保留原采样率。r10 分轨和旧版 PCM 也能继续用。

[对局规则](packs/tft-set10/README.md) · [导入分轨](packs/tft-set10/README.md#试听和导入) · [试听原创舞台小样](https://ann5t.github.io/igmp-site/?scene=remix)

## 在本机试听

按[播放器构建指南](https://github.com/Ann5t/IGMP#在源码工作区运行)准备同级的 `IGMP` 和 `IGMP-Soundscapes` 源码目录。需要 Rust stable、Python 3.11+ 和桌面构建依赖。构建会运行本地 Python 和 Rust 代码，请先审查。r13 需要支持 WebP 背景和本地合成的播放器，请配合 IGMP 0.1.24 预览版源码或对应的主分支使用。使用本机默认编译目标，从声景库根目录运行。

```sh
rustup target add wasm32-unknown-unknown
python -B tools/assemble.py --player ../IGMP --profile preview
cd ../IGMP
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first
```

在「本机声景库」找你刚改的声景，点「播放」。在最后一行末尾加 `--offline` 可阻止播放器联网获取音频。没有缓存时，Minecraft 可能只响一小段，强音争霸可连续播放原创分轨。

**请勿分享整个 `out/`。** 其中有本地开发密钥和试听索引。公开在线声景库尚未开放。[本机目录与旧版导入](docs/本机开发.md)

### 版本与兼容

当前接口为 [API 1](https://github.com/Ann5t/IGMP/blob/main/docs/声景接口第一版.md)。`pack.json` 中的 `revision` 只标记这一个包的修订，与播放器版本和游戏版本各自独立。修改已发布包的内容时需要递增修订号。[测试声景](tests/probe/pack.json)只用于验证发现、更新和回退。

## 权利与关联

自有代码按 [GPL-3.0-only](LICENSE) 授权。素材、音乐、数据和商标的使用条件要逐项记录。两个声景均为独立的近似模拟。仓库不含游戏录音。[原声获取指南](https://ann5t.github.io/igmp-site/#soundtracks) · [Minecraft EULA](https://www.minecraft.net/en-us/eula) · [Minecraft 使用指南](https://www.minecraft.net/en-us/usage-guidelines) · [Riot 开发者政策](https://developer.riotgames.com/policies/general)

本项目与 Mojang、Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

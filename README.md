<p align="center">
  <img src="docs/igmp.png" width="400" alt="耳机里的落日湖畔，两侧是橙紫色的声波">
</p>

<h1 align="center">IGMP · 声景库</h1>

<p align="center">
  <strong>同一个播放器，两种听法。</strong><br>
  声景决定何时起曲，何时留白。
</p>

<p align="center">
  <a href="packs/minecraft-java/README.md">Minecraft</a> · <a href="packs/tft-set10/README.md">云顶 S10</a> · <a href="#贡献声景">贡献声景</a>
</p>

<p align="center">
  <a href="https://ann5t.github.io/igmp-site/?scene=dawn"><img width="23%" src="docs/dawn.webp" alt="试听原创示例《清晨初光》"></a>
  <a href="https://ann5t.github.io/igmp-site/?scene=rain"><img width="23%" src="docs/rain.webp" alt="试听原创示例《山间细雨》"></a>
  <a href="https://ann5t.github.io/igmp-site/?scene=night"><img width="23%" src="docs/night.webp" alt="试听原创示例《松林月夜》"></a>
  <a href="https://ann5t.github.io/igmp-site/?scene=remix"><img width="23%" src="docs/remix.webp" alt="试听原创示例《霓虹舞台》"></a>
</p>

<p align="center">
  点图试听原创示例，非游戏原声。<br>
  <a href="https://ann5t.github.io/igmp-site/#soundtracks">原声指南</a> · <a href="#在本机试听">本机试听</a>
</p>

## Minecraft Java 版

雨停了，下一首曲子未必马上响起。r12 默认跟随一名玩家，听他采木、搭屋、下矿、回家。昼夜、天气、群系和附近的生物继续影响听感。想只听环境，在「设置 → 自动世界」选「仅漫游」。

首次使用请阅读资源说明，确认有权使用后再继续。同曲优先选用标称码率较高的官方录音，联网时按需补齐。默认世界的游戏音频约 400 MiB。缺少原曲时可先听合成示例。

[世界规则](packs/minecraft-java/README.md) · [声景清单](packs/minecraft-java/pack.json) · [细雨示例](https://ann5t.github.io/igmp-site/?scene=rain)

## 云顶之弈 S10 · 强音争霸

从序曲到选秀，阵容不同，旋律、和声与鼓点的组合也会不同。声景在本地模拟一局游戏，无需连接真实对局。

r12 的八名玩家共用卡池，各自买牌、升级和调整阵容。你跟随其中一人，选秀时按本局血量分批放行。等待时音乐变轻，轮到自己时恢复。主屏显示当前回合、活动和最终名次。伴奏淡出后，下一局从序曲开始。

没有本地分轨时可离线听原创合成示例。播放器优先使用自行导入的立体声 WAV，保留原采样率，兼容旧版 PCM。r10 分轨可以直接沿用。请只导入有权使用的文件。

[对局规则](packs/tft-set10/README.md) · [导入分轨](packs/tft-set10/README.md#试听和导入) · [舞台示例](https://ann5t.github.io/igmp-site/?scene=remix)

## 贡献声景

在 `packs/` 下创建自己的目录。界面、设备、后台播放和缓存由 [IGMP 播放器](https://github.com/Ann5t/IGMP) 负责。

- **安排曲目和留白**　从[简单曲库示例](CONTRIBUTING.md#新增简单曲库)开始，用一份清单描述曲目和间隔。
- **让声音跟随事件变化**　参考[最小可运行算法](tests/probe/src/lib.rs)，按[模拟算法指南](CONTRIBUTING.md#新增模拟算法)处理事件，返回播放安排。
- **准备提交**　先做[本地验证](CONTRIBUTING.md#验证与交付)，再发起 PR，写清素材来源、使用条件和听感变化。请勿提交第三方游戏录音、原始录像、个人数据或密钥。

当前使用 [API 1](https://github.com/Ann5t/IGMP/blob/main/docs/声景接口第一版.md)。[Minecraft](packs/minecraft-java/pack.json) 和 [S10](packs/tft-set10/pack.json) 各用 `pack.json` 中的 `revision` 标记修订，与播放器和游戏版本分别维护。[测试声景](tests/probe/pack.json) 仅用于检查发现、更新和回退。

## 在本机试听

用 [播放器构建指南](https://github.com/Ann5t/IGMP#在源码工作区运行) 准备同级的 `IGMP` 和 `IGMP-Soundscapes` 源码目录。需要 Rust stable、Python 3.11+ 和桌面构建依赖。使用本机默认编译目标，从声景库根目录运行。若要禁止播放器联网获取音频，在最后一行末尾加 `--offline`。

```sh
rustup target add wasm32-unknown-unknown
python -B tools/assemble.py --player ../IGMP --profile preview
cd ../IGMP
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first
```

看到「本机声景库」后，点声景旁的「播放」。选择 Minecraft 并确认资源说明后，才会按需联网获取音频。离线且没有缓存时，Minecraft 可能只响一小段，S10 可以持续播放合成分轨。公开在线声景库尚未开放。

**请勿分享整个 `out/`。** 构建工具会运行本地 Python 和 Rust 代码，请先审查。[构建目录和旧版导入](docs/本机开发.md)说明哪些文件只供个人测试。

## 权利与关联

自有代码按 [GPL-3.0-only](LICENSE) 授权。素材、音乐、数据和商标的使用条件要逐项记录。请阅读 [Minecraft EULA](https://www.minecraft.net/en-us/eula)、[Minecraft 使用指南](https://www.minecraft.net/en-us/usage-guidelines) 和 [Riot 开发者政策](https://developer.riotgames.com/policies/general)。

本项目与 Mojang、Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

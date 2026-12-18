# IGMP Soundscapes · 声景库

这里维护 [IGMP 播放器](https://github.com/Ann5t/IGMP) 在不同游戏中**何时播放、播放什么、怎样变化**的规则。播放器负责声音输出、界面、设备与后台运行。修改曲池、天气、声源行为、阵容或选曲算法，可以单独发布声景修订。

| 声景 | 如何决定声音 | 首次使用 |
| --- | --- | --- |
| [Minecraft Java 版](packs/minecraft-java/pack.json) | 时间、天气、群系、局部声源、版本段与曲间留白 | 先确认本包说明，再按需读取已有对象或请求清单列出的官方对象。离线缺资源时用合成试听。 |
| [云顶之弈 S10 · 强音争霸](packs/tft-set10/pack.json) | 近似模拟对局，旋律、和声与鼓组共同换拍 | 直接播放原创合成分轨。支持自行准备且有权使用的分轨。 |
| [测试声景](tests/probe/pack.json) | 在相同音频上切换两版选曲逻辑 | 仅测试目录包含，用于证明同一播放器可以发现新包、更新和回退。 |

当前开发基线为 [API 1](https://github.com/Ann5t/IGMP/blob/main/docs/声景接口第一版.md)。各声景的修订号见对应的 `pack.json`。修订号标记包的内容，与播放器版本和游戏版本段独立。日常改动只需在对应的 `packs/` 子目录完成。公开声景目录、发行公钥、游戏音源的公开使用条件仍待确认。代码与素材分开审查，不在此存放第三方游戏录音、原始研究视频、帐号或密钥。

## 在本机试听

把匹配的 IGMP 播放器和本仓库放在同一个父目录下，分别命名为 `IGMP` 与 `IGMP-Soundscapes`。需要 Rust stable、Python 3.11+、系统编译工具及播放器的本机依赖。下列命令从本仓库运行。

以下命令使用本机默认编译目标，试听数据单独保存在播放器的 `lab/first/`。若设置过 `CARGO_BUILD_TARGET` 或 Cargo 的 `build.target`，请在未指定这些选项的环境中运行，避免误用其他构建产物。

```sh
rustup target add wasm32-unknown-unknown
python -B tools/assemble.py --player ../IGMP --profile preview
cd ../IGMP
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first --offline
```

默认也会识别相邻的 `immersive-minecraft-music-player`。构建工具从播放器复制协议源码到忽略目录 `sdk/`。可单独运行 `python -B tools/sdk.py --player ../IGMP` 后执行 `cargo test --workspace --locked`。匹配的是具备 `crates/protocol` 和 `crates/player` 的开发分支。

初次运行只打开声景库。选择一个声景，若有说明则确认，然后开始播放。只想测试一个算法时，可以使用 [贡献指南](CONTRIBUTING.md) 中的隔离验证流程。

**请勿分享整个 `out/`。** 本地验证公钥位于 `out/preview/public.hex`，配套索引与可公开检查的文件位于 `out/preview/library/`。`development.pk8` 仅用于本地测试，不得提交或分发。打包工具会运行本地的 Python 和 Rust 构建代码，只在已审查的工作区中运行。客户端不会运行打包脚本。

## 可选的旧开发版导入工具

首次使用直接跳过这一节。只有想复用 0.1.16 开发版数据时才需要这个脚本。播放器不会自动修改旧目录。先停止旧版，保留数据备份，并按上面的步骤生成本地试听目录。下面的例子将一份桌面备份读到全新目录，先在副本上试听。`--source` 指向旧版的数据目录，`--output` 必须在它之外。

```sh
python -B tools/import_legacy.py --player ../IGMP --source ../old-copy --output ../new-profile
cd ../IGMP
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data ../new-profile --offline
```

Android 的导出副本需在导入命令中加 `--android-export`。保留 `shared_prefs/Main.xml`、`shared_prefs/scenes.xml`、`no_backup/` 下的 `world-v1.json`、`music/`、`assets/objects/`、`diagnostics/` 以及 `external/s10/` 下的本地分轨。没有的音频目录可以省略。工具只读已有导出，不能从 APK 恢复用户数据，也不会替换手机上的安装。

工具转换旧设置、保留世界进度、复制可识别的本地文件并回读校验。桌面实验曾分别把音频存到 `assets/objects/` 和 `listen-26.4/assets/objects/`。导入时按内容标识校验、去重，坏文件不妨碍从另一个位置恢复。再次指向已完成的目录会保留后续更改。单独的使用说明仍需首次选择时确认。请勿把导出的音乐、存档或诊断记录提交到仓库。

## 权利与关联

自有代码按 [GPL-3.0-only](LICENSE) 授权。素材、音乐、数据和商标的使用条件要逐项记录。请阅读 [Minecraft EULA](https://www.minecraft.net/en-us/eula)、[Minecraft 使用指南](https://www.minecraft.net/en-us/usage-guidelines) 和 [Riot 开发者政策](https://developer.riotgames.com/policies/general)。

本项目与 Mojang、Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

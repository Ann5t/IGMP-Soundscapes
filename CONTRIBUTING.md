# 贡献声景

日常更改限定在 `packs/<id>/`。Minecraft 维护 `packs/minecraft-java/`，S10 维护 `packs/tft-set10/`。各自使用独立工作树。共享工具和格式变更请单独提交。界面、媒体键、音频设备或新播放能力在 IGMP 仓库集中实现。

## 两个声景并行改动

从同一基线各建一份工作树，分别使用 `codex/minecraft` 和 `codex/tft-s10`。每份工作树独立生成 `sdk/`、`target/` 和 `out/`，不要把其中的密钥、缓存、试听索引或进度复制到另一份。用 `--player` 指向同一个已核验的 IGMP 源码目录。自定义 Cargo 构建位置时，给每份工作树分配独立目录。

```sh
python -B tools/assemble.py --player ../IGMP --profile preview
cargo run --manifest-path ../IGMP/Cargo.toml --locked --release -p igmp -- --library out/preview --data lab/listen --offline
```

以上命令从各自的声景库根目录运行，`--data` 只用于隔离本机测试。常规安装无需选择文件夹。每条开发线都验证两个声景和双向切换，提交前用 `git diff --stat` 核对范围。

## 新增简单曲库

在自己的工作树建立 `packs/river/pack.json`，将你有权使用的本地音频放到 `packs/river/audio/river.ogg`。文件名只用英文字母、数字、短横线和下划线。支持 OGG Vorbis、MP3、WAV、FLAC。音频默认被 Git 忽略，下面是本地验证用例。

```json
{
  "id": "river",
  "revision": 1,
  "title": {"zh": "溪流", "en": "River"},
  "notice": null,
  "playlist": {
    "tracks": [
      {"file": "river.ogg", "title": {"zh": "清晨", "en": "Morning"}}
    ],
    "gap_ms": 60000
  }
}
```

这种包只用数据。可复现提交应带有自制样本的生成方法或经审查的资源准备方案，不能只在作者电脑上有依赖文件。可选背景的宽、窄构图命名见 [构建工具](tools/assemble.py)。设置 `notice` 时提供版本、双语文本和可选的 HTTPS 说明链接。只需要展示署名时，填入双语 `attribution`，在 `required` 中加入 `attribution-1` 并保留其余必需能力。署名会出现在「关于」，不会要求用户额外确认。

## 新增模拟算法

参考 [最小算法](tests/probe/src/lib.rs)，在自己的模块实现协议中的 `Soundscape`。只根据输入事件、时间、随机种子、包内规则及存档计算下一步，返回播放安排、显示字段与下一次唤醒时间。避免逐帧轮询。不能要求任意网络、文件或设备权限。给关键分支写可重复的测试，包含资源缺失、暂停、曲终和版本迁移。

算法包有两个阶段。维护者审查后在构建机上运行 `prepare.py` 和 Cargo 构建脚本。用户设备只加载经校验的清单、资源和无系统导入的 Wasm 模块。沙箱不保护运行未审查构建脚本的开发者。

## 验证与交付

```sh
python -B tools/verify.py --player ../IGMP --seconds 180
python -B tools/verify.py --player ../IGMP --seconds 28800
```

第一条适合本地迭代。第二条加速渲染八小时的声音，不测真实耗电。可重复添加 `--objects <已有对象目录>`，只读使用本机缓存。验证包括脚本测试、Rust 测试与 Clippy、原生和 Wasm 输出比较、同一进程发现第三个包、只更新算法、回退，以及离线渲染。每次在 `out/tests/` 里创建新的临时测试目录和开发密钥。退出后自动清理，保留手动生成的测试目录和 `out/preview/` 试听目录不变。工具跟随 Cargo 的 `target_directory` 定位各工作区的输出。跨平台构建请分别使用对应操作系统的本地目录，尤其注意 WSL 下的素材和缓存。

- 兼容基线是 API 1。已有事件与播放操作遵循 IGMP 仓库的 `docs/声景接口第一版.md`。新增必需能力要保留旧客户端可选的修订。算法或 SDK 变化导致 Wasm 文件不同，也需给对应的声景分配新的 `revision`。同一修订的字节不可替换。目录序号、游戏版本段和存档格式分别维护。只有声明确实变化时更新声明。
- 在同一构建目录重建索引时，`tools/assemble.py` 保留仍有发布的声景的旧修订，供缺少新能力的客户端选择。相同修订号不能替换内容。移除整个声景会停止展示，已经安装的副本仍有本机凭据，主动撤回需要单独处理。
- 提交 PR 时写清影响范围、素材出处和使用条件、体验差异、故障回退和验证结果。包间不要读取彼此的设置或进度。
- 从审查后的源码重建并复核所有引用。发布前需保留已支持版本、撤回记录与兼容测试。当前工具只生成开发目录，尚不管理生产密钥或发布历史。

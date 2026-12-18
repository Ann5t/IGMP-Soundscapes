"""The release table describes official objects. No recordings are copied into the repository."""
def prepare(build):
    build.module("igmp-world")
    out = build.render("igmp-world", "ambience")
    rules = build.root / "rules"
    titles = dict(row.split(" ", 1) for row in (rules / "titles.tsv").read_text(encoding="utf8").splitlines())
    selected = set()
    for row in (rules / "pools.tsv").read_text(encoding="utf8").splitlines():
        group, _scene, digest, size, _weight, _gain = row.split()
        if group == "0":
            selected.add(digest)
        title = titles.get(digest, "")
        build.assets[digest] = {
            "format": "encoded", "title": {"en": title, "zh": title},
            "source": {"type": "object", "origin": "https://resources.download.minecraft.net",
                       "sha1": digest, "size": int(size)},
        }
    build.size += sum(build.assets[d]["source"]["size"] for d in selected)
    build.assets["personal"] = {"format": "encoded", "source": {"type": "folder"}}
    for n in [1, 2, *range(12, 29)]:
        key = f"preview-{n}"
        title = ("Quiet meadow", "静谧草地") if n == 1 else ("Evening light", "暮光")
        # Procedural previews have already been rendered at the intended pitch.
        build.audio(key, out / f"{key}.pcm", "prepared", title if n < 3 else ("", ""))
    for key in ["noon", "lake", "night", "dawn", "rain", "storm"]:
        build.art(key, key)
        build.artwork[key]["glyph"] = {"noon": "sun", "lake": "sunset", "night": "moon",
                                       "dawn": "sunrise", "rain": "rain", "storm": "lightning"}[key]

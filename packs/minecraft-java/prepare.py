"""The release table describes official objects. No recordings are copied into the repository."""
def prepare(build):
    build.module("igmp-world")
    out = build.render("igmp-world", "ambience")
    rules = build.root / "rules"
    titles = dict(row.split(" ", 1) for row in (rules / "titles.tsv").read_text(encoding="utf8").splitlines())
    credits = {title: artist for _, artist, title in (
        row.split("\t") for row in (rules / "credits.tsv").read_text(encoding="utf8").splitlines())}
    if set(credits) != set(titles.values()):
        raise ValueError("credit list and playable titles differ")
    selected = set()
    preferred = {}
    for row in (rules / "recordings.tsv").read_text(encoding="ascii").splitlines():
        primary, spare, _, _ = row.split()
        preferred[spare] = primary
    ambient = (rules / "pools.tsv").read_text(encoding="utf8").splitlines()
    special = (rules / "special.tsv").read_text(encoding="utf8").splitlines()
    layers = (rules / "layers.tsv").read_text(encoding="utf8").splitlines()
    # Extra music is opt-in. It does not count towards the default listening size.
    for index, row in enumerate(ambient + special + layers):
        group, scene, digest, size, *_ = row.split()
        if index < len(ambient) and group == "0":
            selected.add(preferred.get(digest, digest) if int(scene) < 12 else digest)
        name = titles.get(digest)
        title = f"{name} · {credits[name]}" if name else ""
        build.assets[digest] = {
            "format": "encoded", "title": {"en": title, "zh": title},
            "source": {"type": "object", "origin": "https://resources.download.minecraft.net",
                       "sha1": digest, "size": int(size)},
        }
    for row in (rules / "actions.tsv").read_text(encoding="ascii").splitlines():
        bank, _, digest, size, _ = row.split()
        if bank == "2":
            selected.add(digest)
        build.assets[digest] = {
            "format": "encoded",
            "source": {"type": "object", "origin": "https://resources.download.minecraft.net",
                       "sha1": digest, "size": int(size)},
        }
    # Missing optional action sounds stay quiet, including during cold start.
    silent = out / "quiet-action.pcm"
    silent.write_bytes(bytes(480))
    build.audio("quiet-action", silent, "prepared")
    build.preload.append("quiet-action")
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

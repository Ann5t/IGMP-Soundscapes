"""Original synthesized loops plus an optional import of user-owned stems."""
def prepare(build):
    build.module("igmp-stage")
    out = build.render("igmp-stage", "preview")
    for path in sorted(out.glob("demo-*.pcm")):
        key = path.stem
        build.audio(key, path, "pcm")
        build.preload.append(key)
        if not key.startswith("demo-bridge-"):
            stem = key.removeprefix("demo-")
            build.assets[f"local-{stem}"] = {
                "format": "pcm", "source": {"type": "import", "name": f"{stem}.pcm"}
            }
    build.art("stage", "remix")

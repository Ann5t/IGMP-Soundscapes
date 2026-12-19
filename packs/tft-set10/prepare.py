"""Original synthesized loops plus an optional import of user-owned stems."""

def add_import(build, name):
    build.assets[f"local-{name}"] = {
        "format": "pcm", "source": {"type": "import", "name": f"{name}.pcm"}
    }


def prepare(build):
    build.module("igmp-stage")
    out = build.render("igmp-stage", "preview")
    for path in sorted(out.glob("demo-*.pcm")):
        key = path.stem
        build.audio(key, path, "pcm")
        build.preload.append(key)
        stem = key.removeprefix("demo-")
        for suffix in ("", "-l", "-r"):
            add_import(build, f"{stem}{suffix}")
    # An optional one-shot must never reject the whole background mix.
    silent = out / "no-cue.pcm"
    silent.write_bytes(bytes(2))
    build.audio("no-cue", silent, "pcm")
    build.preload.append("no-cue")
    for suffix in ("", "-l", "-r"):
        add_import(build, f"elimination{suffix}")
    for side in ("l", "r"):
        add_import(build, f"opening-{side}")
    build.art("stage", "remix")

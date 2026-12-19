"""Original synthesized loops plus an optional import of user-owned stems."""
import wave


def add_wave(build, name):
    build.assets[f"local-{name}-wav"] = {
        "format": "wave", "source": {"type": "import", "name": f"{name}.wav"}
    }


def add_import(build, name):
    build.assets[f"local-{name}"] = {
        "format": "pcm", "source": {"type": "import", "name": f"{name}.pcm"}
    }


def prepare(build):
    build.module("igmp-stage")
    out = build.render("igmp-stage", "preview")
    for path in sorted(out.glob("demo-*.pcm")):
        key = path.stem
        audio = path.with_suffix(".wav")
        with wave.open(str(audio), "wb") as file:
            file.setparams((1, 2, 48000, 0, "NONE", ""))
            file.writeframes(path.read_bytes())
        build.audio(key, audio, "wave")
        build.preload.append(key)
        stem = key.removeprefix("demo-")
        add_wave(build, stem)
        for suffix in ("", "-l", "-r"):
            add_import(build, f"{stem}{suffix}")
    # An optional one-shot must never reject the whole background mix.
    silent = out / "no-cue.pcm"
    silent.write_bytes(bytes(2))
    build.audio("no-cue", silent, "pcm")
    build.preload.append("no-cue")
    add_wave(build, "elimination")
    add_wave(build, "opening")
    for suffix in ("", "-l", "-r"):
        add_import(build, f"elimination{suffix}")
    for side in ("l", "r"):
        add_import(build, f"opening-{side}")
    build.art("stage", "remix")

import math
import struct

def prepare(build):
    build.module("igmp-probe", alternate=build.info["revision"] == 2)
    for i in range(2):
        path = build.scratch / f"tone-{i}.pcm"
        with path.open("wb") as stream:
            for frame in range(24000):
                v = math.sin(math.tau * (220 + i * 110) * frame / 24000)
                stream.write(struct.pack("<h", int(4096 * v)))
        build.audio(f"tone-{i}", path, "pcm")
        build.preload.append(f"tone-{i}")

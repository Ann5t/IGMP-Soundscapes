"""Refresh special music metadata from verified, locally cached Java asset indexes.

The player checkout keeps the list of Mojang index URLs in tools/indexes.json.
Supply that file and the cache populated by tools/catalog.py. No audio is read. Optionally check the title/artist pairs against the same
release's verified local client JAR with --client. No JAR is bundled.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re

RULES = Path(__file__).resolve().parent / "rules"
# Order is chronological. IDs remain stable across upgrades. 1.21.6 has
# Lava Chicken in its shared asset index but no corresponding jukebox song.
VERSIONS = {
    "1.20": 11, "1.20.5": 8, "1.21": 7, "1.21.2": 6, "1.21.4": 10,
    "1.21.5": 5, "1.21.6": 12, "1.21.7": 4, "1.21.11": 9,
    "26.1": 3, "26.2": 2, "26.3": 1, "26.4": 0,
}
SPECIAL = [
    "music.creative", "music_disc.", "music.end", "music.dragon", "music.credits",
    "music.under_water", "music.overworld.deep_dark", "music.nether.nether_wastes",
    "music.nether.crimson_forest", "music.nether.soul_sand_valley", "music.nether.basalt_deltas",
]
LAYERS = [
    "ambient.underwater.loop", "ambient.underwater.loop.additions",
    "ambient.underwater.loop.additions.rare", "ambient.underwater.loop.additions.ultra_rare",
    *(f"ambient.{place}.{event}"
      for place in ["nether_wastes", "crimson_forest", "soul_sand_valley", "basalt_deltas"]
      for event in ["loop", "additions", "mood"]),
]


PLAYER_EVENTS = {
    "GRASS": "block.grass.step", "SAND": "block.sand.step", "SNOW": "block.snow.step",
    "MUD": "block.mud.step", "WOOD": "block.wood.step", "CHERRY": "block.cherry_wood.step",
    "STONE": "block.stone.step", "LOG": "block.wood.break", "BLOSSOM": "block.cherry_wood.break",
    "ROCK": "block.stone.break", "LEAVES": "block.grass.break",
    "PICKUP": "entity.item.pickup", "TOOL": "entity.item.break", "EAT": "entity.generic.eat",
    "BURP": "entity.player.burp", "OPEN": "block.wooden_door.open", "CLOSE": "block.wooden_door.close",
}


def player_events(objects, sounds, group):
    # 1.21.2 remapped the recordings. The leaf sound changed again in 1.21.5.
    epoch = 0 if group in (11, 8, 7) else 1 if group in (6, 10) else 2
    result = []
    for block in ("wood", "cherry_wood", "stone"):
        for left, right in (("hit", "step"), ("place", "break")):
            a, b = (sorted(entries(objects, sounds, f"block.{block}.{action}"))
                    for action in (left, right))
            if a != b:
                raise ValueError(f"Separate {block} {left} from {right}")
    for name, event in PLAYER_EVENTS.items():
        for _, digest, size, weight, volume, pitch in entries(objects, sounds, event):
            if weight != 1 or pitch != 1 or not 0 < volume <= 1:
                raise ValueError(f"Check action variation for {event}")
            result.append(f"{epoch} {name} {digest} {size} {volume:g}")
    return epoch, sorted(result)


def load(cache, key):
    if not re.fullmatch(r"[0-9a-f]{40}", key):
        raise ValueError("invalid metadata digest")
    raw = (cache / key).read_bytes()
    if hashlib.sha1(raw).hexdigest() != key:
        raise ValueError(f"invalid metadata for {key}")
    return json.loads(raw)


def credits(client):
    if client is None:
        lines = (RULES / "credits.tsv").read_text(encoding="utf-8").splitlines()
        return {stem: (artist, title) for stem, artist, title in (s.split("\t") for s in lines)}
    import zipfile
    with zipfile.ZipFile(client) as jar:
        language = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
    result = {}
    for key, value in language.items():
        if key.startswith(("music.", "jukebox_song.minecraft.")):
            stem = key.split(".")[-1]
            artist, title = value.split(" - ", 1)
            if (artist, title) != result.setdefault(stem, (artist, title)):
                raise ValueError(f"ambiguous title {key}")
    return result


def entries(objects, sounds, event):
    for raw in sounds[event]["sounds"]:
        item = raw if isinstance(raw, dict) else {"name": raw}
        if item.get("type") == "event":
            if event != "music.creative" or item["name"] != "music.game" or item.get("weight", 1) != 1:
                raise ValueError(item)
            # The ordinary game event is already included by the pack build.
            continue
        if item.get("type", "file") != "file":
            raise ValueError(item)
        path = item["name"]
        record = objects["minecraft/sounds/" + path + ".ogg"]
        digest, size = record["hash"], record["size"]
        if not re.fullmatch(r"[0-9a-f]{40}", digest) or not 0 < size <= 64 << 20:
            raise ValueError(record)
        yield (path.split("/")[-1], digest, size, int(item.get("weight", 1)),
               float(item.get("volume", 1)), float(item.get("pitch", 1)))


def tables(indexes, cache, client=None):
    names = credits(client)
    titles = {}
    versions, layers = {}, {}
    actions = {}
    group = None
    for version, url in indexes.items():
        group = VERSIONS.get(version, group)
        if group is None:
            raise ValueError("expected chronological Java releases, starting at 1.20")
        objects = load(cache, url.split("/")[-2])["objects"]
        sounds = load(cache, objects["minecraft/sounds.json"]["hash"])
        bank, rows = player_events(objects, sounds, group)
        if rows != actions.setdefault(bank, rows):
            raise ValueError(f"Separate player effects for {version}")
        music = {}
        for event in sounds:
            if not event.startswith(("music.", "music_disc.")):
                continue
            if event == "music_disc.lava_chicken" and group == 12:
                continue
            music[event] = list(entries(objects, sounds, event))
            # The 1.20.3 rename kept the object hashes. This also credits
            # older aliases like calm1, nether3 and creative6 by identity.
            for stem, digest, *_ in music[event]:
                if stem in names and names[stem][1] != titles.setdefault(digest, names[stem][1]):
                    raise ValueError(f"conflicting title for {digest}")
        rows = []
        for kind, key in enumerate(SPECIAL):
            events = sorted(k for k in music if k.startswith(key)) if key.endswith(".") else [key]
            for event in events:
                for _, digest, size, weight, volume, pitch in music[event]:
                    if pitch != 1:
                        raise ValueError(f"unexpected music pitch in {event}")
                    rows.append(f"{group} {kind} {digest} {size} {weight} {volume:g}")
        if sorted(rows) != versions.setdefault(group, sorted(rows)):
            raise ValueError(f"separate {version} before adding new tracks")
        epoch = int(group not in (11, 8, 7))  # 1.21.2 replaced the recordings.
        ambient = []
        for kind, event in enumerate(LAYERS):
            for _, digest, size, weight, volume, pitch in entries(objects, sounds, event):
                ambient.append(f"{epoch} {kind} {digest} {size} {weight} {volume:g} {pitch:g}")
        if sorted(ambient) != layers.setdefault(epoch, sorted(ambient)):
            raise ValueError(f"separate ambient effects for {version}")
    if set(versions) != set(VERSIONS.values()):
        raise ValueError("not all version groups were checked")
    files = [line for group in sorted(versions) for line in versions[group]]
    needed = {row.split()[2] for row in (RULES / "pools.tsv").read_text().splitlines()
              if int(row.split()[1]) < 12}
    needed.update(line.split()[2] for line in files)
    if needed - titles.keys():
        raise ValueError(f"unresolved title aliases: {needed - titles.keys()}")
    return {
        "actions.tsv": "".join(line + "\n" for epoch in sorted(actions) for line in actions[epoch]),
        "special.tsv": "".join(line + "\n" for line in files),
        "layers.tsv": "".join(line + "\n" for epoch in sorted(layers) for line in layers[epoch]),
        "titles.tsv": "".join(f"{key} {titles[key]}\n" for key in sorted(needed)),
        "credits.tsv": "".join(f"{k}\t{v[0]}\t{v[1]}\n" for k, v in sorted(names.items())),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("indexes", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--client", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    indexes = json.loads(args.indexes.read_bytes())
    for name, content in tables(indexes, args.cache, args.client).items():
        if args.write:
            (RULES / name).write_text(content, encoding="utf-8", newline="\n")
        elif (RULES / name).read_text(encoding="utf-8") != content:
            raise ValueError(f"{name} needs an update")
    print(f"{len(indexes)} Java releases, {len(VERSIONS)} version groups, {len(SPECIAL)} special pools")


if __name__ == "__main__":
    main()

# Packs what `winter-scene.py layers=<dir>` writes into one picture a mode, and
# the map of it that both modes share.
#   uv run --with pillow --with numpy winter-atlas.py <dark dir> <light dir> <out dir>
import json, sys
import numpy as np
from PIL import Image

dirs, out = sys.argv[1:3], sys.argv[3]
info = json.load(open(f"{dirs[0]}/scene.json"))
men, more = info["men"], info["more"]
PAD = 6
NEAR = min(m["head"][0] for m in men.values()) - 130   # where the snowmen's own pictures start
kept = {}
def shot(name):
    if name not in kept: kept[name] = [Image.open(f"{d}/{name}.png").convert("RGBA") for d in dirs]
    return kept[name]
K = shot("ground")[0].width / (2600 + 2 * more)        # picture px to a CSS px

def cut(label, name, box=None, trim=True):
    """The part `box` (left, bottom, right, top in CSS px) of a picture, in both modes."""
    full = shot(name); high = full[0].height; x0 = NEAR if name.startswith("men") else -more
    l, b, r, t = box or (x0, 0, x0 + full[0].width / K, high / K)
    px = [round((l - x0) * K), round(high - t * K), round((r - x0) * K), round(high - b * K)]
    if trim:
        px = [max(0, px[0]), max(0, px[1]), min(full[0].width, px[2]), min(high, px[3])]
        a = np.max([np.asarray(f.crop(px))[:, :, 3] for f in full], axis=0) > 5; ys, xs = np.where(a)
        px = [px[0] + xs.min(), px[1] + ys.min(), px[0] + xs.max() + 1, px[1] + ys.max() + 1]
    px = [int(v) for v in px]
    return dict(name=label, px=px, x=px[0] / K + x0, y=(high - px[3]) / K, pics=[f.crop(px) for f in full])

cuts = []
g = cut("ground", "ground")
for name, l, r in (("ground.left", -more, 1360), ("ground.right", 1240, 2600 + more)):
    c = cut(name, "ground", [l, 0, r, g["pics"][0].height / K + 1], trim=False); c["px"][3] = shot("ground")[0].height; cuts.append(c)
for n, some in enumerate(info["shots"]):
    for i in some:
        c = cut(f"pine{i}", f"pines.{n}", info["pines"][i]["box"]); cuts.append(c)
        # The same cut unlit, so the two lie exactly over each other.
        if any(l[3] == i for l in info["lit"]): cuts.append({**c, "name": f"off{i}", "pics": [f.crop(c["px"]) for f in shot("unlit")]})
split = (men["big"]["head"][0] + men["small"]["head"][0]) / 2
for who, m in men.items():
    side = [split, 0, 9999, 300] if who == "big" else [NEAR, 0, split, 300]
    cuts.append(cut(f"{who}.body", "men.body", side)); cuts.append(cut(f"{who}.scarf", "men.scarf", side))
    for q in "LR":
        s = m["shoulder" + q][0]; cuts.append(cut(f"{who}.arm{q}", f"men.arm{q}", [s - 90, 0, s + 8, 300] if q == "L" else [s - 8, 0, s + 90, 300]))
    # Every turn of the head in one box about its middle.
    r, (x, y) = m["r"][2], m["head"]
    for yi in range(len(info["yaw"])):
        for pi in range(len(info["pitch"])): cuts.append(cut(f"{who}.head.{yi}.{pi}", f"men.head.{yi}.{pi}", [x - r * 2.3, y - r * 1.32, x + r * 2.3, y + r * 1.32], trim=False))
cuts.append(cut("big.hat", "men.hat"))

wide = max(c["pics"][0].width for c in cuts) + PAD * 2
x = y = PAD; shelf = 0; place = {}
for c in sorted(cuts, key=lambda c: (not c["name"].startswith("ground"), -c["pics"][0].height)):
    w, h = c["pics"][0].size
    if x + w + PAD > wide: x = PAD; y += shelf + PAD; shelf = 0
    place[c["name"]] = (x, y); x += w + PAD; shelf = max(shelf, h)
high = y + shelf + PAD
for d, mode in enumerate(("dark", "light")):
    sheet = Image.new("RGBA", (wide, high))
    for c in cuts: sheet.paste(c["pics"][d], place[c["name"]])
    sheet.save(f"{out}/atlas-{mode}.png")
def short(v): return round(v, 3) if isinstance(v, float) else [short(q) for q in v] if isinstance(v, list) else {k: short(q) for k, q in v.items()} if isinstance(v, dict) else v
json.dump(short(dict(
    yaw=info["yaw"], pitch=info["pitch"], px=K, crest=[round(v, 1) for v in info["crest"]], lamps=info["lit"],
    pines=[{k: p[k] for k in ("i", "y", "tall", "foot")} for p in info["pines"]], men=men,
    # x, y, w, h in the picture, and where its bottom left stands in the scene, in CSS px.
    parts={c["name"]: [*place[c["name"]], *c["pics"][0].size, c["x"], c["y"]] for c in cuts})), open(f"{out}/atlas.json", "w"), separators=(",", ":"))
print(wide, high, len(cuts), K)

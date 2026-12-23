# The winter scene at the foot of the page. 1 unit is 100 CSS px. An
# orthographic camera, so the left and right halves can be pinned to the two
# sides of a window of any width.
import bpy, sys, math, random, json
import numpy as np
from mathutils import Vector, Matrix, noise as mn
from bpy_extras.object_utils import world_to_camera_view

A = dict(a.split("=") for a in sys.argv[sys.argv.index("--") + 1:])
MODE = A.get("mode", "dark"); OUT = A.get("out", ""); SAMPLES = int(A.get("samples", 48)); PCT = int(A.get("pct", 100))
W, H = 26.0, 3.2
X0, X1 = float(A.get("x0", 0)), float(A.get("x1", 1))
TILT = math.radians(11)
DARK = MODE == "dark"
bpy.ops.wm.read_factory_settings(use_empty=True)
S = bpy.context.scene
rnd = random.Random(7)

def fbm(x, y, z=0.0, o=5, l=2.1, g=0.5):
    a, s, t = 1.0, 0.0, 0.0
    for i in range(o):
        s += a * mn.noise(Vector((x, y, z + i * 7.3))); t += a; a *= g; x *= l; y *= l
    return s / t

# ---- materials
def mat(name): 
    m = bpy.data.materials.new(name); m.use_nodes = True
    n = m.node_tree.nodes; b = next(q for q in n if q.type == "BSDF_PRINCIPLED"); return m, n, m.node_tree.links, b

def haze(m, n, l, b):
    # Further things thin out into the page behind them.
    o = next(q for q in n if q.type == "OUTPUT_MATERIAL")
    info = n.new("ShaderNodeObjectInfo"); t = n.new("ShaderNodeBsdfTransparent"); mx = n.new("ShaderNodeMixShader")
    l.new(info.outputs["Alpha"], mx.inputs[0]); l.new(t.outputs[0], mx.inputs[1]); l.new(b.outputs[0], mx.inputs[2]); l.new(mx.outputs[0], o.inputs["Surface"])

def snow(name="snow", grain=1.0):
    m, n, l, b = mat(name)
    b.inputs["Base Color"].default_value = (0.86, 0.90, 0.96, 1)
    b.inputs["Roughness"].default_value = 0.62
    b.inputs["Subsurface Weight"].default_value = 0.35
    b.inputs["Subsurface Radius"].default_value = (0.05, 0.07, 0.10)
    b.inputs["Subsurface Scale"].default_value = 0.6
    b.inputs["Specular IOR Level"].default_value = 0.35
    geo = n.new("ShaderNodeNewGeometry")
    def nz(scale, detail, rough):
        q = n.new("ShaderNodeTexNoise"); q.inputs["Scale"].default_value = scale; q.inputs["Detail"].default_value = detail; q.inputs["Roughness"].default_value = rough
        l.new(geo.outputs["Position"], q.inputs["Vector"]); return q
    last = None
    for scale, detail, rough, dist, st in ((7.3, 3, .5, .03, .35), (26, 6, .82, .042, 1.0 * grain), (90, 3, .75, .016, 1.0 * grain)):
        q = nz(scale, detail, rough); bp = n.new("ShaderNodeBump"); bp.inputs["Strength"].default_value = st; bp.inputs["Distance"].default_value = dist
        l.new(q.outputs[0], bp.inputs["Height"])
        if last: l.new(last.outputs[0], bp.inputs["Normal"])
        last = bp
    l.new(last.outputs[0], b.inputs["Normal"])
    # A few crystals face the light.
    v = n.new("ShaderNodeTexVoronoi"); v.inputs["Scale"].default_value = 85; l.new(geo.outputs["Position"], v.inputs["Vector"])
    sep = n.new("ShaderNodeSeparateColor"); l.new(v.outputs["Color"], sep.inputs[0])
    r = n.new("ShaderNodeValToRGB"); r.color_ramp.elements[0].position = .965; r.color_ramp.elements[1].position = .985; l.new(sep.outputs[0], r.inputs[0])
    mu = n.new("ShaderNodeMath"); mu.operation = "MULTIPLY"; mu.inputs[1].default_value = .10 if DARK else .25; l.new(r.outputs[0], mu.inputs[0])
    d = n.new("ShaderNodeValToRGB"); d.color_ramp.elements[0].position = .10; d.color_ramp.elements[0].color = (1,1,1,1); d.color_ramp.elements[1].position = .22; d.color_ramp.elements[1].color = (0,0,0,1); l.new(v.outputs["Distance"], d.inputs[0])
    m2 = n.new("ShaderNodeMath"); m2.operation = "MULTIPLY"; l.new(mu.outputs[0], m2.inputs[0]); l.new(d.outputs[0], m2.inputs[1])
    b.inputs["Emission Color"].default_value = (.85, .93, 1, 1); l.new(m2.outputs[0], b.inputs["Emission Strength"])
    haze(m, n, l, b); return m

def plain(name, col, rough=.6, bump=None, **kw):
    m, n, l, b = mat(name); b.inputs["Base Color"].default_value = (*col, 1); b.inputs["Roughness"].default_value = rough
    for k, v in kw.items(): b.inputs[k.replace("_", " ")].default_value = v
    if bump:
        q = n.new("ShaderNodeTexNoise"); q.inputs["Scale"].default_value = bump[0]; q.inputs["Detail"].default_value = 5
        geo = n.new("ShaderNodeNewGeometry"); l.new(geo.outputs["Position"], q.inputs["Vector"])
        bp = n.new("ShaderNodeBump"); bp.inputs["Strength"].default_value = bump[1]; bp.inputs["Distance"].default_value = bump[2]; l.new(q.outputs[0], bp.inputs["Height"]); l.new(bp.outputs[0], b.inputs["Normal"])
    haze(m, n, l, b); return m

SNOW = snow()
BOUGH = snow("bough", .5)
def needles():
    m, n, l, b = mat("needle"); b.inputs["Roughness"].default_value = .55
    info = n.new("ShaderNodeObjectInfo"); r = n.new("ShaderNodeValToRGB"); l.new(info.outputs["Random"], r.inputs[0])
    r.color_ramp.elements[0].color = (.018, .062, .040, 1); r.color_ramp.elements[1].color = (.050, .115, .058, 1)
    l.new(r.outputs[0], b.inputs["Base Color"]); b.inputs["Subsurface Weight"].default_value = 0
    haze(m, n, l, b); return m
NEEDLE = needles()
BARK = plain("bark", (.10, .062, .04), .9, (30, .9, .02))
TWIG = plain("twig", (.27, .165, .10), .85, (30, .9, .02))   # their arms, seen against dark trees
COAL = plain("coal", (.012, .012, .014), .45, (60, .8, .01))
CARROT = plain("carrot", (.85, .24, .035), .5, (40, .5, .006))

def obj(name, verts, faces, mats, idx=None, smooth=True):
    me = bpy.data.meshes.new(name); me.from_pydata(verts, [], faces)
    for m in mats: me.materials.append(m)
    if idx is not None: me.polygons.foreach_set("material_index", idx)
    if smooth: me.polygons.foreach_set("use_smooth", [True] * len(me.polygons))
    me.update(); return me
# What each object is a part of, for `layers`, which draws every part alone.
PART = "ground"; PARTS = {}; ABOUT = {}
def put(me, M, alpha=1.0):
    o = bpy.data.objects.new(me.name, me); PARTS.setdefault(PART, []).append(o); o.matrix_world = M; o.color = (1, 1, 1, alpha); S.collection.objects.link(o); return o

# ---- a bough: a limb, side twigs, needles, and the snow lying on it
def bough(seed):
    R = random.Random(seed); V, F, I = [], [], []
    def tri(a, b, c, m): 
        k = len(V); V.extend((a, b, c)); F.append((k, k+1, k+2)); I.append(m)
    def needle(p, d, ln):
        d = d.normalized(); s = d.cross(Vector((R.random()-.5, R.random()-.5, R.random()-.5))).normalized() * .0085
        tri(p - s, p + s, p + d * ln, 0)
    def limb(p0, p1, r0, r1):
        d = (p1 - p0).normalized(); a = d.orthogonal().normalized(); b = d.cross(a); k = len(V)
        for q, r in ((p0, r0), (p1, r1)):
            for i in range(5):
                t = i / 5 * math.tau; V.append(q + (a * math.cos(t) + b * math.sin(t)) * r)
        for i in range(5): F.append((k+i, k+(i+1) % 5, k+5+(i+1) % 5, k+5+i)); I.append(1)
    def spine(t): # droops, then lifts at the tip
        return Vector((t, 0, -.20 * t + .02 - .13 * math.sin(t * math.pi) + .10 * t ** 3))
    n = 13; prev = spine(0); pads = []
    for i in range(1, n + 1):
        t = i / n; p = spine(t); limb(prev, p, .018 * (1.1 - t), .018 * (1.05 - t)); ax = (p - prev).normalized()
        for k in range(12):
            q = prev.lerp(p, R.random()); a = R.random() * math.tau
            out = Vector((0, math.cos(a), math.sin(a))); needle(q, ax * .8 + out, .075 + R.random() * .03)
        if t > .12:
            for side in (-1, 1):
                ln = (.42 * math.sin(min(1, 1.15 * (1 - t) + .16) * math.pi * .5)) * (.75 + R.random() * .45)
                d = Vector((.72, side * (.8 + R.random() * .2), -.12 - R.random() * .16)).normalized(); a0 = p; m = max(3, int(ln / .045))
                for j in range(m):
                    u = (j + 1) / m; b1 = p + d * ln * u + Vector((0, 0, -.05 * u * u)); limb(a0, b1, .006, .005)
                    for k in range(9):
                        q = a0.lerp(b1, R.random()); a = R.random() * math.tau; o = d.orthogonal().normalized(); o2 = d.cross(o)
                        needle(q, d * .85 + o * math.cos(a) + o2 * math.sin(a), .062 + R.random() * .03)
                    a0 = b1
                if R.random() < .9: pads.append((p + d * ln * .45, d, ln * .52, .055 + R.random() * .03))
        if i % 2: pads.append((p, ax, .13, .075 + R.random() * .02))
        prev = p
    # Snow in pads along the tops, lumpy and never a clean edge.
    for c, d, ln, wd in pads:
        k = len(V); y = Vector((0, 0, 1)).cross(d).normalized(); U, N = 10, 7; off = R.random() * 90
        for a in range(U + 1):
            for b in range(N):
                u = a / U * 2 - 1; s = math.sqrt(max(0, 1 - abs(u) ** 2.4)); w = b / (N - 1) * math.pi
                j = 1 + .55 * mn.noise(Vector((u * 2.6 + off, b * .8, off)))
                V.append(c + d * u * ln * (1 + .1 * j) + y * math.cos(w) * wd * s * j + Vector((0, 0, 1)) * (math.sin(w) * wd * .72 * s * j + .012 - .03 * u * u))
        for a in range(U):
            for b in range(N - 1): q = k + a * N + b; F.append((q, q + 1, q + N + 1, q + N)); I.append(2)
    return obj(f"bough{seed}", V, F, [NEEDLE, BARK, BOUGH], I)
BOUGHS = [bough(i) for i in range(5)]
CONE = None

def pine(x, y, tall, seed, alpha=1.0, full=.36, sink=.05):
    R = random.Random(seed); z0 = ground(x, y) - sink; lean = (R.random() - .5) * .04
    r = .035 * tall; me = []; 
    V = []; 
    for i in range(9):
        t = i / 8
        for k in range(8): a = k / 8 * math.tau; V.append((math.cos(a) * r * (1.05 - t) + lean * t * tall, math.sin(a) * r * (1.05 - t), t * tall * .985))
    F = [(i*8+k, i*8+(k+1) % 8, i*8+8+(k+1) % 8, i*8+8+k) for i in range(8) for k in range(8)]
    put(obj("trunk", V, F, [BARK]), Matrix.Translation((x, y, z0)), alpha)
    rows = int(13 + tall * 4.5); ang = R.random() * 6
    for i in range(rows):
        t = (i / rows) ** .92; h = tall * (.07 + .90 * t); ln = tall * full * ((1 - t) ** .86) * (.86 + R.random() * .26) + .035 * tall
        c = max(5, int(12 - 6 * t)); 
        for k in range(c):
            ang += math.tau / c + (R.random() - .5) * .5; s = ln * (.82 + R.random() * .34)
            pitch = .10 + .62 * t ** 2 - .10 * (1 - t) + (R.random() - .5) * .16
            M = Matrix.Translation((x + lean * (h / tall) * tall, y, z0 + h + (R.random() - .5) * .04 * tall)) @ Matrix.Rotation(ang, 4, "Z") @ Matrix.Rotation(-pitch, 4, "Y") @ Matrix.Rotation((R.random() - .5) * .5, 4, "X") @ Matrix.Scale(s, 4)
            put(R.choice(BOUGHS), M, alpha)
        ang += 1.1
    for k in range(4):
        M = Matrix.Translation((x + lean * tall, y, z0 + tall * .93)) @ Matrix.Rotation(k * 1.6, 4, "Z") @ Matrix.Rotation(-1.25, 4, "Y") @ Matrix.Scale(tall * .10, 4); put(BOUGHS[k], M, alpha)
    return z0

# ---- the lie of the snow. The slow shape mirrors about the middle, so the two
# halves meet at any width.
MOUNDS = []
def ground(x, y):
    m = min(x, W - x)
    base = .16 + .20 * math.exp(-((m - .6) / 1.7) ** 2) + .10 * math.exp(-((m - 3.6) / 1.1) ** 2) + .05 * math.sin(m * 1.3 + .6) * min(1, m)
    q = fbm(x * .62 + 3, y * .8, 1.7, 3, 2.0, .42) * .42 + fbm(x * 1.9, y * 2.1, 8.1, 2) * .045
    z = base * (.55 + .45 * math.tanh((y + 1.4) * .9)) + q + .05 * max(0, y)
    # Wind-cut crests: folded noise is sharp along its ridge and soft either side.
    z += .05 * (1 - abs(fbm(x * .5 + y * .4, y * .9, 4.4, 2)) * 3)
    for mx, my, r, h in MOUNDS:
        d = math.hypot(x - mx, (y - my) * 1.1) / r
        z += h * math.exp(-d * d * 1.6) * (1 + .5 * mn.noise(Vector((x * 4, y * 4, 2))))
    return z

def ground_mesh():
    nx, ny = 1700, 220; ys = np.linspace(-3.4, 3.2, ny); xs = np.linspace(-.3, W + .3, nx); V = []
    for y in ys:
        for x in xs: V.append((x, y, ground(x, y) + .006 * mn.noise(Vector((x * 9.3, y * 9.3, 0.4))) + .005 * mn.noise(Vector((x * 23.7, y * 23.7, 5.3)))))
    F = [(j*nx+i, j*nx+i+1, (j+1)*nx+i+1, (j+1)*nx+i) for j in range(ny - 1) for i in range(nx - 1)]
    return obj("ground", V, F, [SNOW])

def blob(c, r, sq=1.0, seed=0, m=None, rough=.05, seg=64, alpha=1.0):
    V, F = [], []; n = seg // 2
    for j in range(n + 1):
        p = j / n * math.pi
        for i in range(seg):
            t = i / seg * math.tau; d = Vector((math.sin(p) * math.cos(t), math.sin(p) * math.sin(t), math.cos(p)))
            e = d + Vector((seed * 1.37 + .31, .47, .83)); k = r * (1 + rough * (.62 * mn.noise(e * .9) + .34 * mn.noise(e * 2.3) + .16 * mn.noise(e * 5.1) + .10 * mn.noise(e * 11.7)))
            V.append((d.x * k, d.y * k, d.z * k * sq))
    for j in range(n):
        for i in range(seg): F.append((j*seg+i, (j+1)*seg+i, (j+1)*seg+(i+1) % seg, j*seg+(i+1) % seg))
    return put(obj("blob", V, F, [m or SNOW]), Matrix.Translation(c), alpha)

def tube(pts, radii, m, seg=12, flat=1.0, wob=0):
    V, F = [], []; n = len(pts)
    for i, p in enumerate(pts):
        d = (pts[min(n-1, i+1)] - pts[max(0, i-1)]).normalized(); a = d.cross(Vector((0, 0, 1))); a = a.normalized() if a.length > .01 else Vector((1, 0, 0)); b = d.cross(a)
        for k in range(seg):
            t = k / seg * math.tau; r = radii[i] * (1 + wob * mn.noise(Vector((i * .7, k * .9, 3)))); V.append(p + a * math.cos(t) * r * flat + b * math.sin(t) * r)
    for i in range(n - 1):
        for k in range(seg): F.append((i*seg+k, i*seg+(k+1) % seg, (i+1)*seg+(k+1) % seg, (i+1)*seg+k))
    F.append(tuple(range(seg))); F.append(tuple(range((n-1)*seg, n*seg))); return put(obj("tube", V, F, [m]), Matrix())

def wool(name, col, stripe=None):
    m, n, l, b = mat(name); b.inputs["Roughness"].default_value = .95; b.inputs["Sheen Weight"].default_value = .5
    tc = n.new("ShaderNodeNewGeometry"); wv = n.new("ShaderNodeTexWave"); wv.inputs["Scale"].default_value = 34; wv.inputs["Distortion"].default_value = 1.2; wv.inputs["Detail"].default_value = 2; l.new(tc.outputs["Position"], wv.inputs["Vector"])
    bp = n.new("ShaderNodeBump"); bp.inputs["Strength"].default_value = .8; bp.inputs["Distance"].default_value = .012; l.new(wv.outputs[1], bp.inputs["Height"]); l.new(bp.outputs[0], b.inputs["Normal"])
    b.inputs["Base Color"].default_value = (*col, 1); haze(m, n, l, b); return m
RED, GREEN, CREAM = wool("red", (.50, .022, .022)), wool("green", (.025, .17, .075)), wool("cream", (.80, .72, .58))

def snowman(x, y, s, turn, seed, hat, scarf):
    """`turn` is where it looks, in radians off the camera."""
    global PART
    man = "big" if hat else "small"; PART = man + ".body"
    z = ground(x, y) - .05 * s; f = Vector((math.sin(turn), -math.cos(turn), 0)); side = Vector((math.cos(turn), math.sin(turn), 0)); up = Vector((0, 0, 1)); o = Vector((x, y, z))
    r1, r2, r3 = .43 * s, .315 * s, .235 * s; c1 = o + up * r1 * .80; c2 = c1 + up * (r1 * .70 + r2 * .62) + side * .015 * s; c3 = c2 + up * (r2 * .72 + r3 * .74) - side * .012 * s
    blob(c1, r1, .90, seed, rough=.075); blob(c2, r2, .93, seed + 3, rough=.07)
    ABOUT[man] = dict(c1=c1, c2=c2, c3=c3, r=(r1, r2, r3), turn=turn, s=s, eyes=[], base=Vector((x, y, z)))
    def on(c, r, a, e, d=1.0): return c + (f * math.cos(a) * math.cos(e) + side * math.sin(a) * math.cos(e) + up * math.sin(e)) * r * d
    PART = man + ".head"; blob(c3, r3, .96, seed + 6, rough=.055)
    for a in (-.36, .36): ABOUT[man]["eyes"].append(on(c3, r3, a, .20, 1)); blob(on(c3, r3, a, .20, .97), .029 * s, 1.1, seed + a * 9, COAL, .25, 16)
    for i in range(6): a = (i - 2.5) * .15; blob(on(c3, r3, a, -.44 + 1.05 * a * a, .985), .0155 * s, 1, i, COAL, .3, 12)
    PART = man + ".body"
    for i, e in enumerate((.42, .08, -.26)): blob(on(c2, r2, .02 * i, e, .985), .025 * s, 1, i + 20, COAL, .3, 14)
    PART = man + ".head"
    p = on(c3, r3, 0, -.05, .9); tube([p + f * .27 * s * t + up * (-.02 * s * t * t) + side * .02 * s * math.sin(t * 2.5) for t in np.linspace(0, 1, 9)], [.036 * s * (1 - t) ** .8 + .003 for t in np.linspace(0, 1, 9)], CARROT, 14, 1, .3)
    for q in (-1, 1): # stick arms
        PART = man + (".armR" if q > 0 else ".armL")
        a = c2 + side * q * r2 * .86 + up * .05 * s; ABOUT[man]["shoulder" + ("R" if q > 0 else "L")] = a - side * q * r2 * .2; e = a + side * q * .46 * s + up * (.30 if q > 0 else .12) * s + f * .06 * s
        pts = [a.lerp(e, t) + up * .05 * s * math.sin(t * 3.1) + f * .015 * s * math.sin(t * 7) for t in np.linspace(0, 1, 9)]; tube(pts, [.024 * s * (1.1 - .55 * t) for t in np.linspace(0, 1, 9)], TWIG, 8, 1, .5)
        for t, dx, dz in ((.68, .10, .12), (.82, .14, -.02), (.9, .05, .13)):
            b = pts[int(t * 8)]; tube([b, b + side * q * dx * .6 * s + up * dz * .7 * s, b + side * q * dx * s + up * dz * 1.15 * s], [.014 * s, .011 * s, .007 * s], TWIG, 6)
    PART = man + ".scarf"
    n = c3 - up * r3 * .80; pts = [] # scarf
    for i in range(41): t = i / 40 * math.tau; pts.append(n + (f * math.cos(t) + side * math.sin(t)) * (r3 * .93 + .012 * s * math.sin(t * 5)) + up * (.016 * s * math.sin(t * 3 + 1) - .02 * s * math.cos(t)))
    tube(pts, [.066 * s] * 41, scarf, 14, .72, .12)
    k = n + f * r3 * .98 + side * .11 * s; blob(k, .062 * s, .9, seed, scarf, .12, 24)
    for dx, ln in ((.02, .36), (.075, .27)):
        pp = [k + side * dx * t * s + f * (.035 + .09 * math.sin(t * 1.5)) * s - up * ln * t * s for t in np.linspace(0, 1, 9)]; tube(pp, [.050 * s] * 9, scarf, 10, .95, .1)
    if hat: # knitted, its brim turned up
        PART = man + ".hat"
        ax = (up + side * .16 - f * .10).normalized(); base = c3 + ax * r3 * .52; sx = ax.orthogonal().normalized(); sy = ax.cross(sx); V, F = [], []; N = 40
        prof = [(1.0, 0), (1.03, .06), (1.0, .16), (.90, .34), (.72, .52), (.45, .66), (.14, .73), (0.01, .735)]
        for r, h in prof:
            for i in range(N): t = i / N * math.tau; w = 1 + .018 * math.cos(t * 20); V.append(base + (sx * math.cos(t) + sy * math.sin(t)) * r * r3 * .93 * w + ax * h * r3 * 1.55 )
        for j in range(len(prof) - 1):
            for i in range(N): F.append((j*N+i, j*N+(i+1) % N, (j+1)*N+(i+1) % N, (j+1)*N+i))
        put(obj("hat", V, F, [hat]), Matrix())
        tube([base + (sx * math.cos(t) + sy * math.sin(t)) * r3 * .95 + ax * .02 * s for t in np.linspace(0, math.tau, 41)], [.046 * s] * 41, CREAM, 12, .8, .14)
        blob(base + ax * r3 * 1.24, .068 * s, 1, seed, CREAM, .22, 32)

# ---- what stands where
L, Rr = 0.0, W
PINES = [ # x, y, tall, haze
 (.35, .35, 2.12, 1), (1.18, 1.25, 1.75, .92), (1.72, .15, .98, 1), (2.45, 2.1, 1.35, .62), (-.25, 1.6, 2.05, .7), (3.35, 2.5, .95, .42), (4.3, 2.7, 1.15, .34),
 (W-.42, 1.1, 2.02, .95), (W-3.35, 1.0, 1.55, .9), (W-1.95, 2.3, 1.7, .60), (W-4.15, 2.3, 1.10, .5), (W-5.1, 2.7, .85, .36), (W+.2, 2.4, 1.6, .55)]
for i in range(16): PINES.append((5.6 + i * .98 + rnd.random() * .5, 2.2 + rnd.random() * .7, .6 + rnd.random() * .75, .28 + rnd.random() * .18))
MEN = [(W-1.62, -.15, 1.18, -.28, 3, RED, GREEN), (W-2.62, -.62, .72, .42, 11, None, RED)]
for x, y, t, a in PINES: MOUNDS.append((x, y, .16 * t + .16,   .15 + .05 * t))
for x, y, s, *_ in MEN: MOUNDS.append((x, y, .52 * s, .17 * s))
put(ground_mesh(), Matrix())
for i, (x, y, t, a) in enumerate(PINES): PART = f"pine{i}"; pine(x, y, t, 100 + i, a)
for m in MEN: snowman(*m)
PART = "ground"
# Loose lumps, where it has dropped off a branch or been rolled up.
for i in range(900):
    near = rnd.choice(MOUNDS) if rnd.random() < .75 else (rnd.random() * W, rnd.random() * 2 - 1, .8, 0); x = near[0] + rnd.gauss(0, near[2] * 1.5); y = near[1] - abs(rnd.gauss(0, near[2] * 1.4)); r = .006 + .032 * rnd.random() ** 4
    blob(Vector((x, y, ground(x, y) + r * .3)), r, .8, i, SNOW, .3, 10)

# ---- lights on the tree behind the snowmen, and the warm light they throw
BULB = [(1, .09, .06), (1, .62, .16), (.10, .85, .25), (.14, .38, 1), (1, .25, .55)]
spots = []
def glowing(c, s):
    m = bpy.data.materials.new("glow"); m.use_nodes = True; n = m.node_tree.nodes; n.clear(); e = n.new("ShaderNodeEmission"); e.inputs[0].default_value = (*c, 1); e.inputs[1].default_value = s; o = n.new("ShaderNodeOutputMaterial"); m.node_tree.links.new(e.outputs[0], o.inputs[0]); return m
GLOW = [glowing(c, 14 if DARK else 7) for c in BULB]
def lamp(p, c, watts, r=.05):
    d = bpy.data.lights.new("p", "POINT"); d.energy = watts; d.color = c; d.shadow_soft_size = r; o = bpy.data.objects.new("p", d); o.location = p; S.collection.objects.link(o); return o
def dress(ix, turns, count, star=True):
    global PART
    PART = f"pine{ix}"; glows = ABOUT.setdefault("lit", {}).setdefault(ix, [])
    x, y, t, a = PINES[ix]; z0 = ground(x, y) - .05
    for i in range(count):
        u = (i + .5) / count; h = .13 + .80 * u ** .9; ang = u ** .85 * turns * math.tau; r = t * .36 * (1 - h) ** .86 * .93 + .03
        p = Vector((x + math.cos(ang) * r, y + math.sin(ang) * r, z0 + t * h - .16 * r))
        if math.sin(ang) > .35: continue
        k = i % 5; blob(p, .021, 1.25, 0, GLOW[k], 0, 12); spots.append((p, k, ix))
        if i % 2 == 0: glows.append(lamp(p - Vector((0, .05, 0)), BULB[k], .7 if DARK else .12))
    if not star: return
    s = Vector((x + .0, y, z0 + t * 1.03)); V = []; F = [] # star
    for q in (-1, 1): V.append(s + Vector((0, q * .035, 0)))
    for i in range(10): a_ = i / 10 * math.tau + math.pi / 2; r = .135 if i % 2 == 0 else .056; V.append(s + Vector((math.cos(a_) * r, 0, math.sin(a_) * r)))
    for i in range(10): F += [(0, 2 + i, 2 + (i + 1) % 10), (1, 2 + (i + 1) % 10, 2 + i)]
    put(obj("star", V, F, [glowing((1, .50, .10), 2.6 if DARK else 1.6)], smooth=False), Matrix()); glows.append(lamp(s - Vector((0, .2, 0)), (1, .62, .25), 6 if DARK else .5)); spots.append((s, 5, ix))
dress(8, 5.5, 46); dress(2, 4.2, 30, False)

# ---- sky and moon, or a pale day
wd = bpy.data.worlds.new("w"); S.world = wd; wd.use_nodes = True; bg = wd.node_tree.nodes["Background"]
bg.inputs[0].default_value = (.36, .50, .80, 1) if DARK else (.80, .88, 1, 1); bg.inputs[1].default_value = .13 if DARK else .62
def sun(rot, col, e, ang):
    d = bpy.data.lights.new("s", "SUN"); d.energy = e; d.color = col; d.angle = math.radians(ang); o = bpy.data.objects.new("s", d); o.rotation_euler = [math.radians(v) for v in rot]; S.collection.objects.link(o)
if DARK:
    sun((58, 0, -52), (.60, .74, 1), 1.15, 4)      # moon, low from the left, so every drift has a dark side
    lamp(Vector((.7, -1.5, 1.0)), (1, .60, .30), 17, .45)   # the string of lights on the page's edge
    lamp(Vector((W - 2.9, -2.3, 1.7)), (1, .58, .28), 42, .35); lamp(Vector((W - .6, -1.6, 1.1)), (1, .58, .28), 14, .3)
else:
    sun((55, 0, -50), (1, .95, .86), 2.1, 5)

cam = bpy.data.cameras.new("c"); cam.type = "ORTHO"; cam.ortho_scale = W; co = bpy.data.objects.new("c", cam); S.collection.objects.link(co); S.camera = co
co.rotation_euler = (math.pi / 2 - TILT, 0, 0); back = Vector((0, -math.cos(TILT), math.sin(TILT))); upv = Vector((0, math.sin(TILT), math.cos(TILT)))
foot = Vector((W / 2, -1.55, 0)); co.location = foot + upv * (H / 2) + back * 20; cam.clip_end = 60
R = S.render; R.engine = "CYCLES"; R.resolution_x = int(W * 200); R.resolution_y = int(H * 200); R.resolution_percentage = PCT; R.film_transparent = True
if X0 > 0 or X1 < 1: R.use_border = True; R.use_crop_to_border = True; R.border_min_x = X0; R.border_max_x = X1; R.border_min_y = 0; R.border_max_y = 1
pr = bpy.context.preferences.addons["cycles"].preferences; pr.compute_device_type = "METAL"; pr.get_devices()
for d in pr.devices: d.use = True
S.cycles.device = "GPU"; S.cycles.samples = SAMPLES; S.cycles.use_denoising = True; S.cycles.denoising_prefilter = 'ACCURATE'; S.cycles.max_bounces = 6; S.cycles.transparent_max_bounces = 24
S.view_settings.view_transform = "AgX"; S.view_settings.look = "AgX - Medium High Contrast"; S.view_settings.exposure = float(A.get("ev", .5 if DARK else .95))
R.image_settings.file_format = "PNG"; R.image_settings.color_mode = "RGBA"; R.filepath = OUT
bpy.context.view_layer.update(); dg = bpy.context.evaluated_depsgraph_get(); lit = []
for p, k, ix in spots:
    v = world_to_camera_view(S, co, p); hit = S.ray_cast(dg, p + back * .06, back)[0]
    if not hit: lit.append([round(v.x * W * 100, 1), round(v.y * H * 100, 1), k, ix])

def layers(out):
    """Every part alone, lit and shadowed as in the whole, for the scene that
    moves: `winter-atlas.py` packs what this writes to the folder `out`."""
    import os
    # Room past both edges, for the ground to slide.
    MORE = .3; WW = W + MORE * 2; cam.ortho_scale = WW; R.resolution_x = round(WW * 200)
    bpy.context.view_layer.update(); R.use_persistent_data = True; os.makedirs(out, exist_ok=True)
    def at(p): v = world_to_camera_view(S, co, p); return [round((v.x * WW - MORE) * 100, 2), round(v.y * H * 100, 2)]
    everything = [o for part in PARTS.values() for o in part]
    def shoot(name, show, hold=(), box=None):
        if only and not any(name.startswith(o) for o in only): return
        for o in everything: o.visible_camera = False; o.is_holdout = False
        for part in (*show, *hold):
            for o in PARTS[part]: o.visible_camera = True
        for part in hold:
            for o in PARTS[part]: o.is_holdout = True
        R.use_border = R.use_crop_to_border = box is not None
        if box: # left, bottom, right, top in CSS px
            R.border_min_x, R.border_min_y, R.border_max_x, R.border_max_y = (box[0] / 100 + MORE) / WW, max(0, box[1] / 100 / H), (box[2] / 100 + MORE) / WW, min(1, box[3] / 100 / H)
        R.filepath = f"{out}/{name}.png"; bpy.ops.render.render(write_still=True)
    only = A.get("only", "").split("+") if A.get("only") else None
    pines = []
    for i, (x, y, t, a) in enumerate(PINES):
        # Its own box, off its own vertices.
        xs, ys = [], []
        for o in PARTS[f"pine{i}"]:
            for c in o.bound_box: p = at(o.matrix_world @ Vector(c)); xs.append(p[0]); ys.append(p[1])
        pines.append(dict(i=i, y=round(y, 3), tall=round(t * 100, 1), a=a, foot=at(Vector((x, y, ground(x, y)))), top=at(Vector((x, y, ground(x, y) + t)))[1], box=[min(xs) - 3, max(0, min(ys) - 3), max(xs) + 3, min(H * 100, max(ys) + 3)]))
    # Trees that stand clear of one another share a picture.
    shots = []
    for p in pines:
        for shot in shots:
            if all(p["box"][0] > q["box"][2] + 4 or p["box"][2] < q["box"][0] - 4 for q in shot): shot.append(p); break
        else: shots.append([p])
    men = {}
    for man, m in ABOUT.items():
        if man == "lit": continue
        men[man] = dict(foot=at(m["base"]), y=m["base"].y, head=at(m["c3"]), chest=at(m["c2"]), r=[round(v * 100, 2) for v in m["r"]], turn=m["turn"], shoulderL=at(m["shoulderL"]), shoulderR=at(m["shoulderR"]), eyes=[[round(v * 100, 2) for v in (e - m["c3"])] for e in m["eyes"]])
    crest = []
    for i in range(int(WW * 10) + 1):
        x = i / 10 - MORE; crest.append(max(at(Vector((x, y, ground(x, y))))[1] for y in np.linspace(-3, 3.2, 60)))
    YAW, PITCH = [-55, -38, -21, -4, 13, 30, 47], [-8, 6, 20]
    json.dump(dict(more=MORE * 100, shots=[[p["i"] for p in s] for s in shots], pines=pines, men=men, crest=crest, lit=lit, yaw=YAW, pitch=PITCH), open(f"{out}/scene.json", "w"))
    if A.get("dry"): return
    if "ground" in A.get("skip", ""): pass
    else: shoot("ground", ["ground"], (), [-MORE * 100, 0, (W + MORE) * 100, max(crest) + 8])
    for n, shot in enumerate(shots): shoot(f"pines.{n}", [f"pine{p['i']}" for p in shot], ["ground"])
    # The two dressed trees again with their lights off.
    off = bpy.data.materials.new("off"); off.use_nodes = True; b = next(q for q in off.node_tree.nodes if q.type == "BSDF_PRINCIPLED"); b.inputs["Base Color"].default_value = (.10, .07, .05, 1); b.inputs["Roughness"].default_value = .25
    kept = []
    for ix, lights in ABOUT["lit"].items():
        for o in lights: o.hide_render = True
        for o in PARTS[f"pine{ix}"]:
            if o.data.materials[0].name.startswith("glow"): kept.append((o, o.data.materials[0])); o.data.materials[0] = off
    shoot("unlit", [f"pine{ix}" for ix in ABOUT["lit"]], ["ground"])
    for ix, lights in ABOUT["lit"].items():
        for o in lights: o.hide_render = False
    for o, m in kept: o.data.materials[0] = m
    # What stands too far off to light or shade them is left out: it is most of
    # what each picture waits for.
    for i, (x, *_) in enumerate(PINES):
        if x < W - 5:
            for o in PARTS[f"pine{i}"]: o.hide_render = True
    # The hat comes off, and the head turns under it.
    for o in PARTS["big.hat"]: o.visible_shadow = o.visible_diffuse = o.visible_glossy = o.visible_transmission = False
    x0, x1 = min(m["head"][0] for m in men.values()) - 130, max(m["head"][0] for m in men.values()) + 130; near = [x0, 0, x1, 300]
    shoot("men.body", ["big.body", "small.body"], ["ground"], near)
    for q in "LR": shoot(f"men.arm{q}", ["big.arm" + q, "small.arm" + q], [], near)
    shoot("men.hat", ["big.hat"], [], near)
    shoot("men.scarf", ["big.scarf", "small.scarf"], ["big.body", "small.body", "big.head", "small.head"], near)
    rest = {o: o.matrix_world.copy() for man in men for o in PARTS[man + ".head"]}
    for yi, yaw in enumerate(YAW):
        for pi, pitch in enumerate(PITCH):
            for man in men:
                m = ABOUT[man]; t = math.radians(yaw); side = Vector((math.cos(t), math.sin(t), 0))
                turn = Matrix.Translation(m["c3"]) @ Matrix.Rotation(-math.radians(pitch), 4, side) @ Matrix.Rotation(t - m["turn"], 4, "Z") @ Matrix.Translation(-m["c3"])
                for o in PARTS[man + ".head"]: o.matrix_world = turn @ rest[o]
            shoot(f"men.head.{yi}.{pi}", ["big.head", "small.head"], [], near)

if "layers" in A: layers(A["layers"])
else:
    json.dump([l[:3] for l in lit], open(OUT.rsplit(".", 1)[0] + ".json", "w"))
    bpy.ops.render.render(write_still=True)

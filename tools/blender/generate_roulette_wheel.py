"""Headless Blender 5.3.1 generator for OLauncher's layered 3D Roulette wheel assets.

Exports:
  - assets/models/roulette_wheel.blend
  - assets/models/roulette_wheel.glb
  - assets/roulette/wheel_bezel.webp      (512x512 RGBA, static outer bezel)
  - assets/roulette/wheel_rotor_ring.webp (512x512 RGBA, rotating pegs + rim)
  - assets/roulette/wheel_hub.webp        (256x256 RGBA, center cap)
  - assets/roulette/wheel_pointer.webp    (128x192 RGBA, top flipper clapper)
  - assets/roulette/wheel_sheen.webp      (512x512 RGBA, subtle glass rim sheen)

Run:
  blender.exe --background --python tools/blender/generate_roulette_wheel.py
"""

import math
import os
import sys
import bpy
import bmesh
from mathutils import Vector

# ---------------- PARAMS ----------------
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(SCRIPT_DIR, "..", ".."))
OUT_MODELS = os.path.join(REPO_ROOT, "assets", "models")
OUT_SPRITES = os.path.join(REPO_ROOT, "assets", "roulette")

BEZEL_OUTER_R = 1.00
BEZEL_INNER_R = 0.87
ROTOR_OUTER_R = 0.885
ROTOR_INNER_R = 0.825
PEG_COUNT = 12
PEG_RING_R = 0.855
PEG_RADIUS = 0.028
HUB_OUTER_R = 0.21
CYCLES_SAMPLES = 48
WEBP_QUALITY = 84

os.makedirs(OUT_MODELS, exist_ok=True)
os.makedirs(OUT_SPRITES, exist_ok=True)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def make_pbr_mat(name, base_color, metallic=0.85, roughness=0.25, emission=None, emission_strength=0.0):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    bsdf = nt.nodes.get("Principled BSDF")
    if bsdf is None:
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    if emission is not None and emission_strength > 0.0:
        if "Emission Color" in bsdf.inputs:
            bsdf.inputs["Emission Color"].default_value = (*emission, 1.0)
        if "Emission Strength" in bsdf.inputs:
            bsdf.inputs["Emission Strength"].default_value = emission_strength
    return mat


def make_annulus_mesh(name, outer_r, inner_r, height, segments=96, bevel_w=0.015, mat=None):
    bm = bmesh.new()
    top_outer = []
    top_inner = []
    bot_outer = []
    bot_inner = []
    hz = height * 0.5
    for i in range(segments):
        a = (2.0 * math.pi * i) / segments
        ca, sa = math.cos(a), math.sin(a)
        top_outer.append(bm.verts.new((outer_r * ca, outer_r * sa, hz)))
        top_inner.append(bm.verts.new((inner_r * ca, inner_r * sa, hz)))
        bot_outer.append(bm.verts.new((outer_r * ca, outer_r * sa, -hz)))
        bot_inner.append(bm.verts.new((inner_r * ca, inner_r * sa, -hz)))
    for i in range(segments):
        j = (i + 1) % segments
        bm.faces.new((top_outer[i], top_outer[j], top_inner[j], top_inner[i]))
        bm.faces.new((bot_inner[i], bot_inner[j], bot_outer[j], bot_outer[i]))
        bm.faces.new((top_outer[j], top_outer[i], bot_outer[i], bot_outer[j]))
        bm.faces.new((top_inner[i], top_inner[j], bot_inner[j], bot_inner[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    for p in obj.data.polygons:
        p.use_smooth = True
    if bevel_w > 0.0:
        mod = obj.modifiers.new("Bevel", type="BEVEL")
        mod.width = bevel_w
        mod.segments = 3
        mod.limit_method = "ANGLE"
    if mat is not None:
        obj.data.materials.append(mat)
    return obj


def setup_render(res_x, res_y):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = CYCLES_SAMPLES
    try:
        scene.cycles.use_denoising = True
    except Exception:
        pass
    scene.render.resolution_x = res_x
    scene.render.resolution_y = res_y
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "WEBP"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.quality = WEBP_QUALITY
    scene.view_settings.view_transform = "Standard"
    scene.world = bpy.data.worlds.new("StudioWorld")
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs["Color"].default_value = (0.04, 0.05, 0.07, 1.0)
        bg.inputs["Strength"].default_value = 0.55


def setup_lights():
    # Key light from top-left for crisp studio metal sheen
    def add_area(name, loc, target, energy, color, size):
        data = bpy.data.lights.new(name=name, type="AREA")
        data.energy = energy
        data.color = color
        data.size = size
        obj = bpy.data.objects.new(name, data)
        bpy.context.collection.objects.link(obj)
        obj.location = Vector(loc)
        direction = Vector(target) - obj.location
        obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
        return obj

    add_area("KeyLight", (-1.8, 1.9, 2.8), (0, 0, 0), 38.0, (0.96, 0.98, 1.0), 1.8)
    add_area("FillLight", (2.1, -1.6, 2.2), (0, 0, 0), 20.0, (0.62, 0.86, 1.0), 2.2)
    add_area("RimLight", (0.2, 2.4, 1.2), (0, 0, 0), 26.0, (1.0, 0.82, 0.62), 1.4)


def setup_ortho_camera(ortho_scale, loc=(0.0, 0.0, 3.0)):
    cam_data = bpy.data.cameras.new("OrthoCam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = ortho_scale
    cam_data.clip_start = 0.1
    cam_data.clip_end = 20.0
    cam_obj = bpy.data.objects.new("OrthoCam", cam_data)
    bpy.context.collection.objects.link(cam_obj)
    cam_obj.location = Vector(loc)
    cam_obj.rotation_euler = (0.0, 0.0, 0.0)
    bpy.context.scene.camera = cam_obj
    bpy.context.view_layer.update()
    return cam_obj


def set_visible(groups, active_names):
    for gname, objs in groups.items():
        hide = gname not in active_names
        for o in objs:
            o.hide_render = hide
            o.hide_viewport = hide


def build_bezel(mat_titanium, mat_gold, mat_cyan):
    objs = []
    # Main sculpted outer housing ring
    outer = make_annulus_mesh(
        "BezelOuter", BEZEL_OUTER_R, BEZEL_INNER_R, 0.14, segments=128, bevel_w=0.024, mat=mat_titanium
    )
    objs.append(outer)

    # Raised lip near outer edge
    lip = make_annulus_mesh(
        "BezelLip", BEZEL_OUTER_R - 0.015, BEZEL_OUTER_R - 0.055, 0.175, segments=128, bevel_w=0.012, mat=mat_titanium
    )
    objs.append(lip)

    # Subtle glowing inner accent ring
    accent = make_annulus_mesh(
        "BezelAccent", BEZEL_INNER_R + 0.018, BEZEL_INNER_R + 0.004, 0.16, segments=128, bevel_w=0.003, mat=mat_cyan
    )
    objs.append(accent)

    # 24 machined brass rivets/notches around the bezel
    for i in range(24):
        a = (2.0 * math.pi * i) / 24.0
        r = 0.935
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=16,
            radius=0.014 if i % 2 == 0 else 0.009,
            depth=0.04,
            location=(r * math.cos(a), r * math.sin(a), 0.075),
        )
        riv = bpy.context.active_object
        riv.name = f"BezelRivet_{i}"
        riv.data.materials.append(mat_gold if i % 2 == 0 else mat_titanium)
        for p in riv.data.polygons:
            p.use_smooth = True
        objs.append(riv)
    return objs


def build_rotor_ring(mat_gunmetal, mat_gold, mat_chrome):
    objs = []
    rim = make_annulus_mesh(
        "RotorRim", ROTOR_OUTER_R, ROTOR_INNER_R, 0.09, segments=128, bevel_w=0.012, mat=mat_gunmetal
    )
    objs.append(rim)

    # 12 perimeter pegs on wedge boundaries (starts at 12 o'clock / +Y axis)
    for i in range(PEG_COUNT):
        a = math.pi * 0.5 - (2.0 * math.pi * i) / PEG_COUNT
        px, py = PEG_RING_R * math.cos(a), PEG_RING_R * math.sin(a)
        bpy.ops.mesh.primitive_uv_sphere_add(
            segments=20, ring_count=12, radius=PEG_RADIUS, location=(px, py, 0.068)
        )
        peg = bpy.context.active_object
        peg.name = f"RotorPeg_{i}"
        peg.scale = (1.0, 1.0, 1.35)
        peg.data.materials.append(mat_gold if i % 2 == 0 else mat_chrome)
        for p in peg.data.polygons:
            p.use_smooth = True
        objs.append(peg)

        # Tiny metallic collar under each peg
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=16, radius=PEG_RADIUS * 1.25, depth=0.025, location=(px, py, 0.048)
        )
        col = bpy.context.active_object
        col.name = f"RotorPegCollar_{i}"
        col.data.materials.append(mat_gunmetal)
        for p in col.data.polygons:
            p.use_smooth = True
        objs.append(col)
    return objs


def build_hub(mat_titanium, mat_chrome, mat_cyan):
    objs = []
    bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=HUB_OUTER_R, depth=0.14, location=(0, 0, 0))
    base = bpy.context.active_object
    base.name = "HubBase"
    base.data.materials.append(mat_titanium)
    bev = base.modifiers.new("Bevel", type="BEVEL")
    bev.width = 0.028
    bev.segments = 4
    for p in base.data.polygons:
        p.use_smooth = True
    objs.append(base)

    ring = make_annulus_mesh(
        "HubGlowRing", 0.145, 0.108, 0.155, segments=64, bevel_w=0.008, mat=mat_cyan
    )
    objs.append(ring)

    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.095, depth=0.165, location=(0, 0, 0.005))
    cap = bpy.context.active_object
    cap.name = "HubCap"
    cap.data.materials.append(mat_chrome)
    bev2 = cap.modifiers.new("Bevel", type="BEVEL")
    bev2.width = 0.02
    bev2.segments = 3
    for p in cap.data.polygons:
        p.use_smooth = True
    objs.append(cap)
    return objs


def build_pointer(mat_gold, mat_crimson, mat_chrome):
    objs = []
    # Build centered around pivot near (0, 0.16) so UV (0.5, 0.22) in 128x192 sprite lands on the pin.
    # Camera ortho_scale = 0.64 on X (0.96 on Y for 128x192).
    # In sprite space: Y=+0.48 is top, Y=-0.48 is bottom. Pin at Y = +0.268 -> UV.y from top = (0.48 - 0.268) / 0.96 = 0.22.
    pin_y = 0.268

    bm = bmesh.new()
    # Sculpted diamond/arrow clapper blade pointing down toward -Y
    pts_top = [
        (0.0, pin_y + 0.06, 0.05),
        (0.105, pin_y + 0.01, 0.045),
        (0.088, pin_y - 0.10, 0.04),
        (0.0, pin_y - 0.44, 0.025),
        (-0.088, pin_y - 0.10, 0.04),
        (-0.105, pin_y + 0.01, 0.045),
    ]
    pts_bot = [(x, y, -z) for (x, y, z) in pts_top]
    vt = [bm.verts.new(p) for p in pts_top]
    vb = [bm.verts.new(p) for p in pts_bot]
    center_top = bm.verts.new((0.0, pin_y - 0.06, 0.078))
    center_bot = bm.verts.new((0.0, pin_y - 0.06, -0.04))
    n = len(vt)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((vt[i], vt[j], center_top))
        bm.faces.new((vb[j], vb[i], center_bot))
        bm.faces.new((vt[j], vt[i], vb[i], vb[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new("PointerBlade")
    bm.to_mesh(mesh)
    bm.free()
    blade = bpy.data.objects.new("PointerBlade", mesh)
    bpy.context.collection.objects.link(blade)
    blade.data.materials.append(mat_gold)
    objs.append(blade)

    # Crimson enameled tip inlay
    bm2 = bmesh.new()
    inlay_pts = [
        (0.0, pin_y - 0.14, 0.070),
        (0.044, pin_y - 0.19, 0.056),
        (0.0, pin_y - 0.39, 0.036),
        (-0.044, pin_y - 0.19, 0.056),
    ]
    vi = [bm2.verts.new(p) for p in inlay_pts]
    bm2.faces.new(vi)
    bmesh.ops.recalc_face_normals(bm2, faces=bm2.faces)
    mesh2 = bpy.data.meshes.new("PointerInlay")
    bm2.to_mesh(mesh2)
    bm2.free()
    inlay = bpy.data.objects.new("PointerInlay", mesh2)
    bpy.context.collection.objects.link(inlay)
    inlay.data.materials.append(mat_crimson)
    objs.append(inlay)

    # Pivot pin cylinder
    bpy.ops.mesh.primitive_cylinder_add(vertices=32, radius=0.042, depth=0.14, location=(0.0, pin_y, 0.04))
    pin = bpy.context.active_object
    pin.name = "PointerPin"
    pin.data.materials.append(mat_chrome)
    for p in pin.data.polygons:
        p.use_smooth = True
    objs.append(pin)
    return objs


def build_sheen():
    # Soft noise-free translucent specular arc above wheel face using direct emission/transparent mix
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=0.86, depth=0.01, location=(0, 0, 0.04))
    disc = bpy.context.active_object
    disc.name = "GlassSheen"
    mat = bpy.data.materials.new("GlassSheenMat")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    mix_s = nt.nodes.new("ShaderNodeMixShader")
    trans = nt.nodes.new("ShaderNodeBsdfTransparent")
    emit = nt.nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (0.85, 0.94, 1.0, 1.0)
    emit.inputs["Strength"].default_value = 0.95

    coord = nt.nodes.new("ShaderNodeTexCoord")
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    math_sub = nt.nodes.new("ShaderNodeMath")
    math_sub.operation = "SUBTRACT"
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.interpolation = "EASE"
    ramp.color_ramp.elements[0].position = 0.28
    ramp.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
    ramp.color_ramp.elements[1].position = 0.92
    ramp.color_ramp.elements[1].color = (0.14, 0.14, 0.14, 1.0)
    nt.links.new(coord.outputs["Object"], sep.inputs["Vector"])
    nt.links.new(sep.outputs["Y"], math_sub.inputs[0])
    nt.links.new(sep.outputs["X"], math_sub.inputs[1])
    nt.links.new(math_sub.outputs["Value"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], mix_s.inputs["Fac"])
    nt.links.new(trans.outputs["BSDF"], mix_s.inputs[1])
    nt.links.new(emit.outputs["Emission"], mix_s.inputs[2])
    nt.links.new(mix_s.outputs["Shader"], out.inputs["Surface"])
    disc.data.materials.append(mat)
    return [disc]


def main():
    clear_scene()
    mat_titanium = make_pbr_mat("Titanium", (0.10, 0.12, 0.16), metallic=0.88, roughness=0.28)
    mat_gunmetal = make_pbr_mat("Gunmetal", (0.18, 0.21, 0.26), metallic=0.92, roughness=0.22)
    mat_chrome = make_pbr_mat("Chrome", (0.82, 0.86, 0.92), metallic=0.98, roughness=0.14)
    mat_gold = make_pbr_mat("BrushedGold", (0.88, 0.68, 0.30), metallic=0.95, roughness=0.22)
    mat_crimson = make_pbr_mat("CrimsonEnamel", (0.90, 0.18, 0.26), metallic=0.35, roughness=0.18, emission=(0.9, 0.12, 0.2), emission_strength=0.45)
    mat_cyan = make_pbr_mat("CyanCore", (0.20, 0.72, 0.88), metallic=0.35, roughness=0.18, emission=(0.24, 0.80, 0.96), emission_strength=0.62)

    groups = {
        "bezel": build_bezel(mat_titanium, mat_gold, mat_cyan),
        "rotor": build_rotor_ring(mat_gunmetal, mat_gold, mat_chrome),
        "hub": build_hub(mat_titanium, mat_chrome, mat_cyan),
        "pointer": build_pointer(mat_gold, mat_crimson, mat_chrome),
        "sheen": build_sheen(),
    }

    # Export clean .glb and .blend before adding preview lighting/camera
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(OUT_MODELS, "roulette_wheel.blend"))
    try:
        bpy.ops.export_scene.gltf(
            filepath=os.path.join(OUT_MODELS, "roulette_wheel.glb"),
            export_format="GLB",
            export_yup=True,
            export_apply=True,
        )
    except Exception as exc:
        print(f"GLB export warning: {exc}")

    setup_lights()
    cam = setup_ortho_camera(2.12)

    renders = [
        ("wheel_bezel.webp", 512, 512, 2.12, {"bezel"}),
        ("wheel_rotor_ring.webp", 512, 512, 2.12, {"rotor"}),
        ("wheel_hub.webp", 256, 256, 0.50, {"hub"}),
        ("wheel_sheen.webp", 512, 512, 2.12, {"sheen"}),
    ]
    for fname, rx, ry, oscale, vis in renders:
        setup_render(rx, ry)
        cam.data.ortho_scale = oscale
        cam.location = Vector((0.0, 0.0, 3.0))
        bpy.context.view_layer.update()
        set_visible(groups, vis)
        out_path = os.path.join(OUT_SPRITES, fname)
        bpy.context.scene.render.filepath = out_path
        bpy.ops.render.render(write_still=True)
        print(f"Rendered {out_path} ({os.path.getsize(out_path)} bytes)")

    # Pointer rendered with vertical ortho framing (128x192 -> aspect 2:3)
    setup_render(128, 192)
    cam.data.ortho_scale = 0.96
    cam.location = Vector((0.0, 0.0, 3.0))
    bpy.context.view_layer.update()
    set_visible(groups, {"pointer"})
    ptr_path = os.path.join(OUT_SPRITES, "wheel_pointer.webp")
    bpy.context.scene.render.filepath = ptr_path
    bpy.ops.render.render(write_still=True)
    print(f"Rendered {ptr_path} ({os.path.getsize(ptr_path)} bytes)")


if __name__ == "__main__":
    main()

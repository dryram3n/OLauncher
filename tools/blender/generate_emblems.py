"""Headless Blender 5.3.1 generator for OLauncher hero brand emblem & 5 badge tier medallions.

Exports:
  - assets/models/olauncher_emblems.blend
  - assets/models/olauncher_emblems.glb
  - assets/emblems/olauncher_emblem.webp (256x256 RGBA)
  - assets/emblems/tier_bronze.webp      (192x192 RGBA)
  - assets/emblems/tier_silver.webp      (192x192 RGBA)
  - assets/emblems/tier_gold.webp        (192x192 RGBA)
  - assets/emblems/tier_platinum.webp    (192x192 RGBA)
  - assets/emblems/tier_obsidian.webp    (192x192 RGBA)
"""

import math
import os
import bpy
import bmesh
from mathutils import Vector

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(SCRIPT_DIR, "..", ".."))
OUT_MODELS = os.path.join(REPO_ROOT, "assets", "models")
OUT_EMBLEMS = os.path.join(REPO_ROOT, "assets", "emblems")

CYCLES_SAMPLES = 36
WEBP_QUALITY = 86

os.makedirs(OUT_MODELS, exist_ok=True)
os.makedirs(OUT_EMBLEMS, exist_ok=True)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def make_pbr_mat(name, base_color, metallic=0.88, roughness=0.22, emission=None, emission_strength=0.0):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    if bsdf is None:
        bsdf = mat.node_tree.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    if emission is not None and emission_strength > 0.0:
        if "Emission Color" in bsdf.inputs:
            bsdf.inputs["Emission Color"].default_value = (*emission, 1.0)
        if "Emission Strength" in bsdf.inputs:
            bsdf.inputs["Emission Strength"].default_value = emission_strength
    return mat


def make_annulus(name, outer_r, inner_r, height, segments=64, bevel_w=0.02, mat=None):
    bm = bmesh.new()
    top_o, top_i, bot_o, bot_i = [], [], [], []
    hz = height * 0.5
    for i in range(segments):
        a = (2.0 * math.pi * i) / segments
        ca, sa = math.cos(a), math.sin(a)
        top_o.append(bm.verts.new((outer_r * ca, outer_r * sa, hz)))
        top_i.append(bm.verts.new((inner_r * ca, inner_r * sa, hz)))
        bot_o.append(bm.verts.new((outer_r * ca, outer_r * sa, -hz)))
        bot_i.append(bm.verts.new((inner_r * ca, inner_r * sa, -hz)))
    for i in range(segments):
        j = (i + 1) % segments
        bm.faces.new((top_o[i], top_o[j], top_i[j], top_i[i]))
        bm.faces.new((bot_i[i], bot_i[j], bot_o[j], bot_o[i]))
        bm.faces.new((top_o[j], top_o[i], bot_o[i], bot_o[j]))
        bm.faces.new((top_i[i], top_i[j], bot_i[j], bot_i[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    if segments >= 24:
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


def setup_render(res):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = CYCLES_SAMPLES
    try:
        scene.cycles.use_denoising = True
    except Exception:
        pass
    scene.render.resolution_x = res
    scene.render.resolution_y = res
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "WEBP"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.quality = WEBP_QUALITY
    scene.view_settings.view_transform = "Standard"
    if scene.world is None:
        scene.world = bpy.data.worlds.new("EmblemWorld")
        scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs["Color"].default_value = (0.04, 0.05, 0.08, 1.0)
        bg.inputs["Strength"].default_value = 0.65


def setup_lights():
    def add_area(name, loc, energy, color, size):
        data = bpy.data.lights.new(name=name, type="AREA")
        data.energy = energy
        data.color = color
        data.size = size
        obj = bpy.data.objects.new(name, data)
        bpy.context.collection.objects.link(obj)
        obj.location = Vector(loc)
        obj.rotation_euler = (-obj.location).to_track_quat("-Z", "Y").to_euler()

    add_area("Key", (-1.8, 2.0, 2.6), 40.0, (0.97, 0.99, 1.0), 1.8)
    add_area("Fill", (2.0, -1.6, 2.0), 22.0, (0.66, 0.86, 1.0), 2.0)
    add_area("Rim", (0.2, 2.2, 1.1), 24.0, (1.0, 0.84, 0.65), 1.4)


def setup_camera(ortho_scale=2.25):
    cam_data = bpy.data.cameras.new("Cam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = ortho_scale
    cam_obj = bpy.data.objects.new("Cam", cam_data)
    bpy.context.collection.objects.link(cam_obj)
    cam_obj.location = Vector((0.0, 0.0, 3.2))
    cam_obj.rotation_euler = (0.0, 0.0, 0.0)
    bpy.context.scene.camera = cam_obj
    bpy.context.view_layer.update()
    return cam_obj


def build_hero_emblem():
    mat_obs = make_pbr_mat("Obsidian", (0.06, 0.08, 0.12), metallic=0.90, roughness=0.22)
    mat_bg = make_pbr_mat("ObsidianBack", (0.03, 0.04, 0.07), metallic=0.80, roughness=0.35)
    mat_tit = make_pbr_mat("Titanium", (0.72, 0.78, 0.88), metallic=0.96, roughness=0.18)
    mat_cyan = make_pbr_mat("BrandCyan", (0.18, 0.72, 0.92), metallic=0.30, roughness=0.18, emission=(0.18, 0.78, 0.98), emission_strength=0.58)
    mat_violet = make_pbr_mat("BrandViolet", (0.58, 0.42, 0.98), metallic=0.35, roughness=0.18, emission=(0.62, 0.44, 1.0), emission_strength=0.85)

    objs = []
    # Solid dark obsidian backing disc so center never looks washed out
    bpy.ops.mesh.primitive_cylinder_add(vertices=8, radius=0.92, depth=0.12, location=(0, 0, -0.05))
    back = bpy.context.active_object
    back.name = "EmblemBack"
    back.rotation_euler = (0.0, 0.0, math.pi / 8.0)
    back.data.materials.append(mat_bg)
    objs.append(back)

    # Sculpted octagonal obsidian shield base
    shield = make_annulus("EmblemShield", 0.96, 0.56, 0.18, segments=8, bevel_w=0.055, mat=mat_obs)
    shield.rotation_euler = (0.0, 0.0, math.pi / 8.0)
    objs.append(shield)

    # Outer titanium precision ring
    outer_ring = make_annulus("EmblemOuterRing", 0.79, 0.69, 0.22, segments=64, bevel_w=0.022, mat=mat_tit)
    objs.append(outer_ring)

    # Crisp cyan inner "O" ring
    o_ring = make_annulus("EmblemORing", 0.58, 0.44, 0.24, segments=64, bevel_w=0.024, mat=mat_cyan)
    objs.append(o_ring)

    # Bold violet crystal play chevron core
    bm = bmesh.new()
    pts_top = [(-0.15, 0.24, 0.17), (0.27, 0.0, 0.17), (-0.15, -0.24, 0.17)]
    pts_bot = [(x, y, -0.06) for (x, y, _) in pts_top]
    vt = [bm.verts.new(p) for p in pts_top]
    vb = [bm.verts.new(p) for p in pts_bot]
    bm.faces.new(vt)
    bm.faces.new(list(reversed(vb)))
    for i in range(3):
        j = (i + 1) % 3
        bm.faces.new((vt[j], vt[i], vb[i], vb[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new("EmblemPlayCore")
    bm.to_mesh(mesh)
    bm.free()
    core = bpy.data.objects.new("EmblemPlayCore", mesh)
    bpy.context.collection.objects.link(core)
    bev = core.modifiers.new("Bevel", type="BEVEL")
    bev.width = 0.024
    bev.segments = 3
    core.data.materials.append(mat_violet)
    objs.append(core)
    return objs


def build_medallion(tag, sides, outer_col, inner_col, glow_col, metallic=0.95, roughness=0.20):
    mat_outer = make_pbr_mat(f"{tag}_Outer", outer_col, metallic=metallic, roughness=roughness)
    mat_inner = make_pbr_mat(f"{tag}_Inner", inner_col, metallic=0.90, roughness=0.28)
    mat_glow = make_pbr_mat(f"{tag}_Glow", glow_col, metallic=0.65, roughness=0.14, emission=glow_col, emission_strength=0.45)

    objs = []
    # Base disc
    bpy.ops.mesh.primitive_cylinder_add(vertices=sides, radius=0.90, depth=0.14, location=(0, 0, -0.02))
    disc = bpy.context.active_object
    disc.name = f"{tag}_Disc"
    disc.rotation_euler = (0.0, 0.0, math.pi / sides)
    bev = disc.modifiers.new("Bevel", type="BEVEL")
    bev.width = 0.04
    bev.segments = 3
    disc.data.materials.append(mat_inner)
    objs.append(disc)

    # Raised metallic bezel rim
    rim = make_annulus(f"{tag}_Rim", 0.94, 0.72, 0.21, segments=sides, bevel_w=0.036, mat=mat_outer)
    rim.rotation_euler = (0.0, 0.0, math.pi / sides)
    objs.append(rim)

    # Inner glowing star / gem facet
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=0.38, location=(0, 0, 0.12))
    gem = bpy.context.active_object
    gem.name = f"{tag}_Gem"
    gem.scale = (1.0, 1.0, 0.42)
    gem.data.materials.append(mat_glow)
    objs.append(gem)

    # Accent outer prongs matching tier sides
    for i in range(sides):
        a = (2.0 * math.pi * i) / sides + math.pi / sides
        bpy.ops.mesh.primitive_cube_add(size=0.14, location=(0.56 * math.cos(a), 0.56 * math.sin(a), 0.09))
        p = bpy.context.active_object
        p.name = f"{tag}_Prong_{i}"
        p.scale = (0.7, 0.35, 0.6)
        p.rotation_euler = (0.0, 0.0, a)
        p.data.materials.append(mat_outer)
        objs.append(p)
    return objs


def set_vis(groups, active):
    for k, objs in groups.items():
        hide = k != active
        for o in objs:
            o.hide_render = hide
            o.hide_viewport = hide


def main():
    clear_scene()
    groups = {
        "olauncher_emblem": build_hero_emblem(),
        "tier_bronze": build_medallion("Bronze", 6, (0.78, 0.47, 0.25), (0.34, 0.19, 0.10), (0.95, 0.58, 0.28), 0.90, 0.28),
        "tier_silver": build_medallion("Silver", 6, (0.80, 0.84, 0.90), (0.30, 0.34, 0.40), (0.78, 0.90, 1.0), 0.96, 0.18),
        "tier_gold": build_medallion("Gold", 8, (0.95, 0.74, 0.24), (0.42, 0.29, 0.08), (1.0, 0.84, 0.32), 0.97, 0.16),
        "tier_platinum": build_medallion("Platinum", 8, (0.72, 0.94, 0.96), (0.20, 0.34, 0.42), (0.42, 0.96, 1.0), 0.98, 0.12),
        "tier_obsidian": build_medallion("Obsidian", 10, (0.14, 0.12, 0.22), (0.05, 0.04, 0.09), (0.68, 0.42, 1.0), 0.92, 0.16),
    }

    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(OUT_MODELS, "olauncher_emblems.blend"))
    try:
        bpy.ops.export_scene.gltf(
            filepath=os.path.join(OUT_MODELS, "olauncher_emblems.glb"),
            export_format="GLB",
            export_yup=True,
            export_apply=True,
        )
    except Exception as exc:
        print(f"GLB export warning: {exc}")

    setup_lights()
    cam = setup_camera(2.22)

    for key in groups:
        res = 256 if key == "olauncher_emblem" else 192
        setup_render(res)
        cam.data.ortho_scale = 2.22
        bpy.context.view_layer.update()
        set_vis(groups, key)
        out_path = os.path.join(OUT_EMBLEMS, f"{key}.webp")
        bpy.context.scene.render.filepath = out_path
        bpy.ops.render.render(write_still=True)
        print(f"Rendered {out_path} ({os.path.getsize(out_path)} bytes)")


if __name__ == "__main__":
    main()

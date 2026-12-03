#!/usr/bin/env python3
"""
koiRUSTsu Asset Backend (Python + UnityPy)
Extracts and caches Koikatsu meshes, skeletons, shape animations, blendshapes,
and textures from an `abdata` directory for the Rust wgpu 3D viewer.
"""

import argparse
import csv
import glob
import hashlib
import io
import json
import os
import struct
import sys
import threading
import xml.etree.ElementTree as ET
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import msgpack
import UnityPy
from UnityPy.helpers.MeshHelper import MeshHandler

_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_BASE_FEMALE_CACHE: Optional[Dict[str, Any]] = None
_MOD_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_MODS_DIR_MTIME_NS: Optional[int] = None
_PART_RESULT_CACHE: Dict[Tuple[str, int], Dict[str, Any]] = {}
_TEX_ITEM_CACHE: Dict[Tuple[int, int, str, str], Optional[str]] = {}
_ZIP_NAMELIST_CACHE: Dict[str, set] = {}
_ZIP_LOCK = threading.Lock()
_ENV_CACHE: Dict[Tuple[str, str], Any] = {}
_ENV_LOCK = threading.Lock()


def read_textasset_bytes(obj) -> bytes:
    raw = obj.get_raw_data()
    nlen = struct.unpack_from("<i", raw, 0)[0]
    pos = (4 + nlen + 3) & ~3
    slen = struct.unpack_from("<i", raw, pos)[0]
    return raw[pos + 4 : pos + 4 + slen]


def read_7bit_str(buf: bytes, pos: int) -> Tuple[str, int]:
    length = 0
    shift = 0
    while True:
        b = buf[pos]
        pos += 1
        length |= (b & 0x7F) << shift
        if (b & 0x80) == 0:
            break
        shift += 7
    s = buf[pos : pos + length].decode("utf-8", errors="replace")
    return s, pos + length


def parse_anm_shape(buf: bytes) -> Dict[str, List[Dict[str, Any]]]:
    """Parse cf_anmShapeBody / cf_anmShapeHead_00 binary animation data."""
    pos = 0
    num_bones = struct.unpack_from("<i", buf, pos)[0]
    pos += 4
    result: Dict[str, List[Dict[str, Any]]] = {}
    for _ in range(num_bones):
        bone_name, pos = read_7bit_str(buf, pos)
        num_keys = struct.unpack_from("<i", buf, pos)[0]
        pos += 4
        keys = []
        for _ in range(num_keys):
            key_idx = struct.unpack_from("<i", buf, pos)[0]
            pos += 4
            px, py, pz, rx, ry, rz, sx, sy, sz = struct.unpack_from("<9f", buf, pos)
            pos += 36
            keys.append({
                "id": key_idx,
                "pos": [px, py, pz],
                "rot": [rx, ry, rz],
                "scale": [sx, sy, sz],
            })
        result[bone_name] = keys
    return result


def parse_custom_shape_tsv(text: str) -> List[Dict[str, Any]]:
    """Parse cf_custombody / cf_customhead TSV lines."""
    rows = []
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        cols = line.split("\t")
        if len(cols) < 11:
            continue
        try:
            rows.append({
                "category": int(cols[0]),
                "bone": cols[1],
                "tx": int(cols[2]) != 0,
                "ty": int(cols[3]) != 0,
                "tz": int(cols[4]) != 0,
                "rx": int(cols[5]) != 0,
                "ry": int(cols[6]) != 0,
                "rz": int(cols[7]) != 0,
                "sx": int(cols[8]) != 0,
                "sy": int(cols[9]) != 0,
                "sz": int(cols[10]) != 0,
            })
        except ValueError:
            continue
    return rows


def mat4_to_list(m) -> List[float]:
    """Column-major 4x4 matrix list from Unity Matrix4x4f."""
    return [
        float(m.e00), float(m.e10), float(m.e20), float(m.e30),
        float(m.e01), float(m.e11), float(m.e21), float(m.e31),
        float(m.e02), float(m.e12), float(m.e22), float(m.e32),
        float(m.e03), float(m.e13), float(m.e23), float(m.e33),
    ]


def normalize_vec3(v) -> List[float]:
    if v is None:
        return [0.0, 0.0, 0.0]
    if hasattr(v, "x"):
        return [float(v.x), float(v.y), float(v.z)]
    if isinstance(v, dict):
        return [float(v.get("x", 0.0)), float(v.get("y", 0.0)), float(v.get("z", 0.0))]
    return [float(v[0]), float(v[1]), float(v[2])]


def normalize_quat(q) -> List[float]:
    if hasattr(q, "x"):
        return [float(q.x), float(q.y), float(q.z), float(q.w)]
    return [float(q[0]), float(q[1]), float(q[2]), float(q[3])]


def ensure_catalog(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _CATALOG_CACHE
    if _CATALOG_CACHE is not None:
        return _CATALOG_CACHE
    catalog_path = cache_dir / "catalog.json"
    if catalog_path.exists():
        with open(catalog_path, "r", encoding="utf-8") as f:
            _CATALOG_CACHE = json.load(f)
            return _CATALOG_CACHE

    cache_dir.mkdir(parents=True, exist_ok=True)
    categories: Dict[str, Dict[str, Dict[str, str]]] = {}

    list_dir = abdata / "list" / "characustom"
    for p in sorted(glob.glob(str(list_dir / "*.unity3d"))):
        try:
            env = UnityPy.load(p)
        except Exception:
            continue
        for obj in env.objects:
            if obj.type.name == "TextAsset":
                try:
                    b = read_textasset_bytes(obj)
                    cld = msgpack.unpackb(b, raw=False, strict_map_key=False)
                    if isinstance(cld, dict) and "categoryNo" in cld:
                        cno = str(cld["categoryNo"])
                        keys = cld.get("lstKey", [])
                        cat_map = categories.setdefault(cno, {})
                        for item_id, vals in cld.get("dictList", {}).items():
                            cat_map[str(item_id)] = {
                                k: str(v) for k, v in zip(keys, vals)
                            }
                except Exception:
                    pass

    # Custom shape mappings
    customshape_bundle = abdata / "list" / "customshape.unity3d"
    custom_body = []
    custom_head = []
    if customshape_bundle.exists():
        env_cs = UnityPy.load(str(customshape_bundle))
        for obj in env_cs.objects:
            if obj.type.name == "TextAsset":
                d = obj.read()
                if d.m_Name == "cf_custombody":
                    custom_body = parse_custom_shape_tsv(d.m_Script)
                elif d.m_Name == "cf_customhead":
                    custom_head = parse_custom_shape_tsv(d.m_Script)

    data = {
        "categories": categories,
        "custom_body": custom_body,
        "custom_head": custom_head,
    }
    with open(catalog_path, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False)
    _CATALOG_CACHE = data
    return data


def save_texture_png(tex_obj, out_path: Path) -> Optional[str]:
    if tex_obj is None:
        return None
    try:
        tex = tex_obj.read()
        if out_path.exists():
            return str(out_path)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        img = tex.image
        if img is not None:
            img.save(str(out_path))
            return str(out_path)
    except Exception:
        pass
    return None


def find_texture_in_env(env, tex_name: str, tex_dir: Path) -> Optional[str]:
    if not tex_name or tex_name == "0":
        return None
    out_path = tex_dir / f"{tex_name}.png"
    if out_path.exists():
        return str(out_path)
    exact_obj = None
    ci_obj = None
    tex_lower = tex_name.lower()
    for obj in env.objects:
        if obj.type.name == "Texture2D":
            try:
                d = obj.read()
                if d.m_Name == tex_name:
                    exact_obj = d
                    break
                if ci_obj is None and d.m_Name.lower() == tex_lower:
                    ci_obj = d
            except Exception:
                pass
    pick = exact_obj if exact_obj is not None else ci_obj
    if pick is not None:
        try:
            out_path.parent.mkdir(parents=True, exist_ok=True)
            img = pick.image
            if img is not None:
                img.save(str(out_path))
                return str(out_path)
        except Exception:
            pass
    return None


def get_mesh_uv_channel(mesh_obj, ch_idx: int) -> Optional[List[Tuple[float, float]]]:
    """Read an arbitrary UV channel (e.g., 4=UV1, 6=UV3) from Mesh m_VertexData."""
    try:
        tt = mesh_obj.object_reader.read_typetree()
        vd = tt.get("m_VertexData", {})
        vc = int(vd.get("m_VertexCount", 0) or 0)
        chs = vd.get("m_Channels", [])
        raw = bytes(vd.get("m_DataSize", b""))
        if vc == 0 or ch_idx >= len(chs) or chs[ch_idx].get("dimension", 0) < 2 or not raw:
            return None
        target_stream = int(chs[ch_idx]["stream"])
        stream_strides: Dict[int, int] = {}
        for c in chs:
            dim = int(c.get("dimension", 0))
            if dim > 0:
                fmt = int(c.get("format", 0))
                fmt_sz = 4 if fmt == 0 else (2 if fmt == 1 else 1)
                st = int(c.get("stream", 0))
                stream_strides[st] = max(stream_strides.get(st, 0), int(c["offset"]) + dim * fmt_sz)
        pos = 0
        for s in sorted(stream_strides):
            if s == target_stream:
                break
            pos = ((pos + stream_strides[s] * vc + 15) // 16) * 16
        stride = stream_strides[target_stream]
        off = int(chs[ch_idx]["offset"])
        fmt = int(chs[ch_idx]["format"])
        if pos + vc * stride > len(raw):
            return None
        out: List[Tuple[float, float]] = []
        for i in range(vc):
            base = pos + i * stride + off
            if fmt == 0:
                u, v = struct.unpack_from("<2f", raw, base)
            else:
                h0, h1 = struct.unpack_from("<2e", raw, base)
                u, v = float(h0), float(h1)
            out.append((float(u), float(v)))
        return out
    except Exception:
        return None


def _read_shader_name(md) -> str:
    try:
        if getattr(md, "m_Shader", None) and md.m_Shader.path_id:
            sh = md.m_Shader.read()
            name = str(getattr(sh, "m_Name", "") or "")
            if not name:
                pf = getattr(sh, "m_ParsedForm", None)
                if pf is not None:
                    name = str(getattr(pf, "m_Name", "") or (pf.get("m_Name", "") if isinstance(pf, dict) else "") or "")
            return name
    except Exception:
        pass
    return ""


def _read_material_props(mp, tex_dir: Path) -> Tuple[Dict[str, Optional[str]], Dict[str, Any]]:
    tex_map: Dict[str, Optional[str]] = {}
    mat_props: Dict[str, Any] = {"name": ""}
    if not mp:
        return tex_map, mat_props
    try:
        md = mp.read()
        mat_props["name"] = md.m_Name
        mat_props["render_queue"] = int(getattr(md, "m_CustomRenderQueue", -1))
        sh_name = _read_shader_name(md)
        if sh_name:
            mat_props["shader"] = sh_name
        for k, v in md.m_SavedProperties.m_TexEnvs:
            if k == "_HairGloss":
                mat_props["_HairGloss_ST"] = [
                    float(v.m_Scale.x),
                    float(v.m_Scale.y),
                    float(v.m_Offset.x),
                    float(v.m_Offset.y),
                ]
            if v.m_Texture:
                try:
                    t_obj = v.m_Texture.read()
                    saved = save_texture_png(v.m_Texture, tex_dir / f"{t_obj.m_Name}.png")
                    if saved:
                        tex_map[k] = saved
                except Exception:
                    pass
        for k, v in md.m_SavedProperties.m_Colors:
            mat_props[k] = [float(v.r), float(v.g), float(v.b), float(v.a)]
        for k, v in md.m_SavedProperties.m_Floats:
            mat_props[k] = float(v)
    except Exception:
        pass
    return tex_map, mat_props


def extract_mesh_binary(
    mesh_obj,
    bone_names: List[str],
    bin_file,
    mat_entries: List[Tuple[Dict[str, Optional[str]], Dict[str, Any]]],
    node_name: str,
    local_pos: List[float],
    local_rot: List[float],
    local_scale: List[float],
    parent_bone: str,
    extract_blendshapes: bool = False,
    node_idx: Optional[int] = None,
    bone_indices: Optional[List[int]] = None,
) -> List[Dict[str, Any]]:
    mh = MeshHandler(mesh_obj)
    mh.process()
    vcount = len(mh.m_Vertices)
    if vcount == 0:
        return []

    tris = mh.get_triangles()
    if not tris:
        return []

    # Group submeshes by material: if multiple materials & multiple submeshes exist, emit per-submesh entries
    # sharing the vertex buffer so multi-material mods keep distinct textures/shaders.
    split_submeshes = len(tris) > 1 and len(mat_entries) > 1
    sub_groups: List[Tuple[List[int], Dict[str, Optional[str]], Dict[str, Any]]] = []
    if split_submeshes:
        for s_idx, sub in enumerate(tris):
            sub_indices: List[int] = []
            for tri in sub:
                sub_indices.extend([int(tri[0]), int(tri[1]), int(tri[2])])
            if sub_indices:
                tm, mp = mat_entries[min(s_idx, len(mat_entries) - 1)]
                sub_groups.append((sub_indices, tm, mp))
    elif len(tris) == 1 and len(mat_entries) > 1:
        flat_indices: List[int] = []
        for sub in tris:
            for tri in sub:
                flat_indices.extend([int(tri[0]), int(tri[1]), int(tri[2])])
        if flat_indices:
            for tm, mp in mat_entries:
                sub_groups.append((flat_indices, tm, mp))
    else:
        flat_indices: List[int] = []
        for sub in tris:
            for tri in sub:
                flat_indices.extend([int(tri[0]), int(tri[1]), int(tri[2])])
        if flat_indices:
            tm, mp = mat_entries[0] if mat_entries else ({}, {"name": ""})
            sub_groups.append((flat_indices, tm, mp))

    if not sub_groups:
        return []

    # Pack vertices into binary buffer (72 bytes/vertex):
    # pos(3f=12) + norm(3f=12) + uv0(2f=8) + uv2(2f=8) + bones(4u32=16) + weights(4f=16) = 72 bytes
    vert_offset = bin_file.tell()
    normals = mh.m_Normals if len(mh.m_Normals) == vcount else [(0.0, 1.0, 0.0)] * vcount
    uvs = mh.m_UV0 if len(mh.m_UV0) == vcount else [(0.0, 0.0)] * vcount
    # cf_O_face uses UV3 (channel 6) for _overtex3 eyeshadow; hair/others use UV1 (channel 4) for _HairGloss
    extra_ch = 6 if node_name == "cf_O_face" else 4
    uvs2 = get_mesh_uv_channel(mesh_obj, extra_ch) or uvs
    b_idx = mh.m_BoneIndices if mh.m_BoneIndices and len(mh.m_BoneIndices) == vcount else [(0, 0, 0, 0)] * vcount
    b_wgt = mh.m_BoneWeights if mh.m_BoneWeights and len(mh.m_BoneWeights) == vcount else [(1.0, 0.0, 0.0, 0.0)] * vcount

    chunk = bytearray(vcount * 72)
    for i in range(vcount):
        vx, vy, vz = mh.m_Vertices[i][:3]
        nx, ny, nz = normals[i][:3]
        u, v = uvs[i][:2]
        u2, v2 = uvs2[i][:2]
        bi = b_idx[i]
        bw = b_wgt[i]
        b0 = int(bi[0]) if len(bi) > 0 else 0
        b1 = int(bi[1]) if len(bi) > 1 else 0
        b2 = int(bi[2]) if len(bi) > 2 else 0
        b3 = int(bi[3]) if len(bi) > 3 else 0
        w0 = float(bw[0]) if len(bw) > 0 else 0.0
        w1 = float(bw[1]) if len(bw) > 1 else 0.0
        w2 = float(bw[2]) if len(bw) > 2 else 0.0
        w3 = float(bw[3]) if len(bw) > 3 else 0.0
        struct.pack_into(
            "<10f4I4f",
            chunk,
            i * 72,
            float(vx), float(vy), float(vz),
            float(nx), float(ny), float(nz),
            float(u), float(1.0 - v),
            float(u2), float(1.0 - v2),
            b0, b1, b2, b3,
            w0, w1, w2, w3,
        )
    bin_file.write(chunk)

    bindposes = [mat4_to_list(bp) for bp in (mesh_obj.m_BindPose or [])]

    blendshapes = []
    if extract_blendshapes and getattr(mesh_obj, "m_Shapes", None):
        shapes = mesh_obj.m_Shapes
        if shapes.channels and shapes.shapes and shapes.vertices:
            for ch in shapes.channels:
                # Only export key facial expression blendshapes to keep payload fast & compact
                sname = ch.name
                if not any(k in sname for k in ("def_cl", "def_op", "egao", "bisyou", "wink", "a_op", "i_op", "u_op", "e_op", "o_op", "kuti", "mayuge")):
                    continue
                sh_idx = ch.frameIndex
                if sh_idx < 0 or sh_idx >= len(shapes.shapes):
                    continue
                sh = shapes.shapes[sh_idx]
                start = sh.firstVertex
                count = sh.vertexCount
                deltas = []
                for vi in range(start, start + count):
                    sv = shapes.vertices[vi]
                    deltas.append([
                        int(sv.index),
                        float(sv.vertex.x), float(sv.vertex.y), float(sv.vertex.z),
                        float(sv.normal.x), float(sv.normal.y), float(sv.normal.z),
                    ])
                blendshapes.append({"name": sname, "deltas": deltas})

    results: List[Dict[str, Any]] = []
    for sub_indices, tm, mp in sub_groups:
        idx_offset = bin_file.tell()
        bin_file.write(struct.pack(f"<{len(sub_indices)}I", *sub_indices))
        results.append({
            "name": node_name,
            "mesh_name": mesh_obj.m_Name,
            "vertex_count": vcount,
            "vertex_offset": vert_offset,
            "vertex_stride": 72,
            "index_count": len(sub_indices),
            "index_offset": idx_offset,
            "bone_names": bone_names,
            "bone_indices": bone_indices if bone_indices is not None else [],
            "node_idx": node_idx,
            "bindposes": bindposes,
            "textures": tm,
            "material": mp,
            "local_pos": local_pos,
            "local_rot": local_rot,
            "local_scale": local_scale,
            "parent_bone": parent_bone,
            "blendshapes": blendshapes,
        })
    return results


def collect_transform_tree(root_go) -> Tuple[List[Dict[str, Any]], Dict[int, int]]:
    """Walk Transform hierarchy from root_go and build (bones, transform PathID -> bone index)."""
    bones: List[Dict[str, Any]] = []
    pid_to_idx: Dict[int, int] = {}

    def walk(go, parent_idx: int):
        t = None
        for comp in go.m_Component:
            if comp.component.type.name == "Transform":
                t = comp.component.read()
                break
        if t is None:
            return
        idx = len(bones)
        pid_to_idx[t.object_reader.path_id] = idx
        bones.append({
            "name": go.m_Name,
            "parent": parent_idx,
            "pos": normalize_vec3(t.m_LocalPosition),
            "rot": normalize_quat(t.m_LocalRotation),
            "scale": normalize_vec3(t.m_LocalScale),
        })
        for ch in t.m_Children:
            try:
                ch_t = ch.read()
                ch_go = ch_t.m_GameObject.read()
                walk(ch_go, idx)
            except Exception:
                pass

    walk(root_go, -1)
    return bones, pid_to_idx


def _collect_descendants(root_go) -> Tuple[set, Dict[int, str]]:
    """Return (set of GameObject PathIDs, dict Transform PathID -> GameObject name) under root_go."""
    go_pids = set()
    tr_to_name: Dict[int, str] = {}

    def walk(go):
        if hasattr(go, "object_reader") and go.object_reader is not None:
            go_pids.add(go.object_reader.path_id)
        t = None
        for comp in getattr(go, "m_Component", []):
            if comp.component.type.name == "Transform":
                t = comp.component.read()
                break
        if t is None:
            return
        tr_to_name[t.object_reader.path_id] = go.m_Name
        for ch in t.m_Children:
            try:
                walk(ch.read().m_GameObject.read())
            except Exception:
                pass

    walk(root_go)
    return go_pids, tr_to_name


def _extract_curve_keys(curve_dict: Any) -> List[List[float]]:
    if not isinstance(curve_dict, dict):
        return []
    keys = curve_dict.get("m_Curve") or []
    return [[float(k.get("time", 0.0)), float(k.get("value", 1.0))] for k in keys if isinstance(k, dict)]


def extract_dynamic_bones_and_colliders(
    env, root_go
) -> Tuple[List[Dict[str, Any]], List[Dict[str, Any]]]:
    """Extract Unity DynamicBone and DynamicBoneCollider MonoBehaviours attached under root_go."""
    if root_go is None:
        return [], []
    go_pids, tr_to_name = _collect_descendants(root_go)
    dynamic_bones: List[Dict[str, Any]] = []
    colliders: List[Dict[str, Any]] = []

    for obj in env.objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            mb = obj.read_typetree()
        except Exception:
            continue
        if not isinstance(mb, dict):
            continue
        if mb.get("m_Enabled", 1) == 0:
            continue
        go_pid = (mb.get("m_GameObject") or {}).get("m_PathID")
        if go_pid not in go_pids:
            continue

        if "m_Root" in mb and "m_Damping" in mb:
            root_pid = (mb.get("m_Root") or {}).get("m_PathID")
            root_name = tr_to_name.get(root_pid)
            if not root_name:
                continue
            exclusions: List[str] = []
            for ex in mb.get("m_Exclusions") or []:
                ep = ex.get("m_PathID") if isinstance(ex, dict) else None
                if ep in tr_to_name:
                    exclusions.append(tr_to_name[ep])
            dynamic_bones.append({
                "root": root_name,
                "damping": float(mb.get("m_Damping", 0.15)),
                "elasticity": float(mb.get("m_Elasticity", 0.1)),
                "stiffness": float(mb.get("m_Stiffness", 0.6)),
                "inert": float(mb.get("m_Inert", 0.0)),
                "radius": float(mb.get("m_Radius", 0.02)),
                "radius_curve": _extract_curve_keys(mb.get("m_RadiusDistrib")),
                "end_length": float(mb.get("m_EndLength", 0.0)),
                "end_offset": normalize_vec3(mb.get("m_EndOffset")),
                "gravity": normalize_vec3(mb.get("m_Gravity")),
                "force": normalize_vec3(mb.get("m_Force")),
                "exclusions": exclusions,
                "freeze_axis": int(mb.get("m_FreezeAxis", 0)),
            })
        elif "m_Radius" in mb and "m_Direction" in mb:
            try:
                go = obj.assets_file.objects[go_pid].read()
                go_name = go.m_Name
                parent_bone = ""
                lp, lr, ls = [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]
                for c in go.m_Component:
                    if c.component.type.name == "Transform":
                        ct = c.component.read()
                        lp = normalize_vec3(ct.m_LocalPosition)
                        lr = normalize_quat(ct.m_LocalRotation)
                        ls = normalize_vec3(ct.m_LocalScale)
                        if ct.m_Father.path_id:
                            parent_bone = ct.m_Father.read().m_GameObject.read().m_Name
                        break
            except Exception:
                continue
            colliders.append({
                "bone": go_name,
                "parent_bone": parent_bone,
                "pos": lp,
                "rot": lr,
                "scale": ls,
                "center": normalize_vec3(mb.get("m_Center")),
                "radius": float(mb.get("m_Radius", 0.05)),
                "height": float(mb.get("m_Height", 0.0)),
                "direction": int(mb.get("m_Direction", 0)),
                "bound": int(mb.get("m_Bound", 0)),
            })

    return dynamic_bones, colliders


def classify_cloth_state(node_name: str, parent_name: str) -> str:
    n = node_name.lower()
    p = parent_name.lower()
    is_emblem = "emblem" in n or "enblem" in n
    if not is_emblem and (n.endswith("_c") or "_c_" in n or p.endswith("_c")):
        return "hang"
    if (
        n.endswith("_b")
        or "_b_" in n
        or p.endswith("_b")
        or p == "n_top_b"
        or (not is_emblem and (n.endswith("_n") or "_n_" in n or n.startswith("cf_o_bor_china_n")))
    ):
        return "shift"
    return "on"


def extract_gameobject_meshes(
    env,
    root_go,
    bin_file,
    tex_dir: Path,
    extra_tex_envs: List[Any],
    extract_blendshapes: bool = False,
    allowed_names: Optional[set] = None,
    pid_to_idx: Optional[Dict[int, int]] = None,
) -> List[Dict[str, Any]]:
    meshes_out: List[Dict[str, Any]] = []

    def walk(go, parent_name: str):
        t = None
        renderer = None
        mesh_filter = None
        for comp in go.m_Component:
            cname = comp.component.type.name
            if cname == "Transform":
                t = comp.component.read()
            elif cname in ("SkinnedMeshRenderer", "MeshRenderer"):
                renderer = comp.component.read()
            elif cname == "MeshFilter":
                mesh_filter = comp.component.read()

        if renderer is not None:
            m_obj = None
            if hasattr(renderer, "m_Mesh") and renderer.m_Mesh:
                try:
                    m_obj = renderer.m_Mesh.read()
                except Exception:
                    m_obj = None
            elif mesh_filter is not None and getattr(mesh_filter, "m_Mesh", None):
                try:
                    m_obj = mesh_filter.m_Mesh.read()
                except Exception:
                    m_obj = None

            is_lod_low = go.m_Name.lower().endswith("_low")
            skip = is_lod_low or (allowed_names is not None and go.m_Name not in allowed_names)
            if m_obj is not None and not skip:
                bone_names: List[str] = []
                bone_indices: List[int] = []
                if hasattr(renderer, "m_Bones"):
                    for bp in renderer.m_Bones:
                        if bp:
                            try:
                                b_t = bp.read()
                                bone_names.append(b_t.m_GameObject.read().m_Name)
                                bone_indices.append(
                                    int(pid_to_idx[bp.path_id])
                                    if (pid_to_idx is not None and bp.path_id in pid_to_idx)
                                    else -1
                                )
                            except Exception:
                                bone_names.append("")
                                bone_indices.append(-1)
                        else:
                            bone_names.append("")
                            bone_indices.append(-1)

                mat_entries: List[Tuple[Dict[str, Optional[str]], Dict[str, Any]]] = []
                for mp in getattr(renderer, "m_Materials", []):
                    if not mp:
                        continue
                    mat_entries.append(_read_material_props(mp, tex_dir))
                if not mat_entries:
                    mat_entries = [({}, {"name": ""})]

                lp = normalize_vec3(t.m_LocalPosition) if t else [0.0, 0.0, 0.0]
                lr = normalize_quat(t.m_LocalRotation) if t else [0.0, 0.0, 0.0, 1.0]
                ls = normalize_vec3(t.m_LocalScale) if t else [1.0, 1.0, 1.0]
                node_idx = (
                    int(pid_to_idx[t.object_reader.path_id])
                    if (t is not None and pid_to_idx is not None and t.object_reader.path_id in pid_to_idx)
                    else None
                )

                m_list = extract_mesh_binary(
                    m_obj,
                    bone_names,
                    bin_file,
                    mat_entries,
                    go.m_Name,
                    lp,
                    lr,
                    ls,
                    parent_name,
                    extract_blendshapes=extract_blendshapes,
                    node_idx=node_idx,
                    bone_indices=bone_indices,
                )
                cstate = classify_cloth_state(go.m_Name, parent_name)
                for m_info in m_list:
                    m_info["cloth_state"] = cstate
                    meshes_out.append(m_info)

        if t is not None:
            for ch in t.m_Children:
                try:
                    ch_go = ch.read().m_GameObject.read()
                    walk(ch_go, go.m_Name)
                except Exception:
                    pass

    walk(root_go, "")
    return meshes_out


def ensure_base_female(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _BASE_FEMALE_CACHE
    if _BASE_FEMALE_CACHE is not None:
        return _BASE_FEMALE_CACHE
    abdata = Path(abdata).resolve()
    cache_dir = Path(cache_dir).resolve()
    meta_path = cache_dir / "base_female.json"
    bin_path = cache_dir / "base_female.bin"
    tex_dir = cache_dir / "textures"
    lut_out = tex_dir / "Lut_Amount.png"
    if meta_path.exists() and bin_path.exists() and lut_out.exists():
        try:
            with open(meta_path, "r", encoding="utf-8") as f:
                head = f.read(64)
            if '"version": 9' in head:
                _BASE_FEMALE_CACHE = {"meta": str(meta_path), "bin": str(bin_path)}
                return _BASE_FEMALE_CACHE
        except Exception:
            pass

    tex_dir.mkdir(parents=True, exist_ok=True)

    mm_base = abdata / "chara" / "mm_base.unity3d"
    oo_base = abdata / "chara" / "oo_base.unity3d"
    bo_head = abdata / "chara" / "bo_head_00.unity3d"

    env_body = UnityPy.load(str(oo_base), str(mm_base))
    env_head = UnityPy.load(str(bo_head), str(mm_base))

    # Extract body skeleton from p_cf_body_00 (and DynamicBoneColliders from p_cf_body_bone)
    body_root = None
    body_bone_root = None
    anm_body = {}
    for obj in env_body.objects:
        if obj.type.name == "GameObject":
            d = obj.read()
            if d.m_Name == "p_cf_body_00":
                body_root = d
            elif d.m_Name == "p_cf_body_bone":
                body_bone_root = d
        elif obj.type.name == "TextAsset":
            d = obj.read()
            if d.m_Name == "cf_anmShapeBody":
                anm_body = parse_anm_shape(read_textasset_bytes(obj))

    bones, _ = collect_transform_tree(body_root)
    if body_bone_root is not None:
        # Runtime ChaControl uses p_cf_body_bone for accessory attach points (e.g. a_n_wrist_R, a_n_ind_R, a_n_ankle_R);
        # p_cf_body_00 keeps o_body_a bind skinning intact while updating all a_n_* nodes to runtime transforms.
        bb_bones, _ = collect_transform_tree(body_bone_root)
        bb_map = {b["name"]: b for b in bb_bones}
        for b in bones:
            if b["name"].startswith("a_n_") and b["name"] in bb_map:
                src = bb_map[b["name"]]
                b["pos"] = src["pos"]
                b["rot"] = src["rot"]
                b["scale"] = src["scale"]

    # Extract head skeleton & shape anim from bo_head_00
    head_root = None
    anm_head = {}
    for obj in env_head.objects:
        if obj.type.name == "GameObject":
            d = obj.read()
            if d.m_Name == "p_cf_head_00":
                head_root = d
        elif obj.type.name == "TextAsset":
            d = obj.read()
            if d.m_Name == "cf_anmShapeHead_00":
                anm_head = parse_anm_shape(read_textasset_bytes(obj))

    head_bones, _ = collect_transform_tree(head_root) if head_root else ([], {})

    with open(bin_path, "wb") as bf:
        body_meshes = extract_gameobject_meshes(
            env_body,
            body_root,
            bf,
            tex_dir,
            [],
            extract_blendshapes=False,
            allowed_names={"o_body_a"},
        )
        head_meshes = extract_gameobject_meshes(
            env_head,
            head_root,
            bf,
            tex_dir,
            [],
            extract_blendshapes=True,
            allowed_names={
                "cf_O_face",
                "cf_O_mayuge",
                "cf_O_eyeline",
                "cf_O_eyeline_low",
                "cf_Ohitomi_L",
                "cf_Ohitomi_R",
                "cf_Ohitomi_L02",
                "cf_Ohitomi_R02",
                "cf_O_tooth",
                "o_tang",
                "cf_O_noseline",
            },
        )

    # Ensure key base textures & Koikatsu ramp textures exist
    for tname in ("cf_body_00_t", "cf_body_00_mc", "cf_body_00_md", "cf_body_01_mp", "cf_face_00_mp", "Ramp_Bell"):
        find_texture_in_env(env_body, tname, tex_dir)
    for tname in ("cf_face_00_t", "cf_face_00_mc", "cf_face_00_md"):
        find_texture_in_env(env_head, tname, tex_dir)
    ramp_ab = abdata / "chara" / "mt_ramp_00.unity3d"
    if ramp_ab.exists():
        env_ramp = UnityPy.load(str(ramp_ab))
        for i in range(7):
            find_texture_in_env(env_ramp, f"gt_ramp_0{i}", tex_dir)

    sa2 = abdata.parent / "Koikatu_Data" / "sharedassets2.assets"
    if sa2.exists():
        try:
            find_texture_in_env(UnityPy.load(str(sa2)), "Lut_Amount", tex_dir)
        except Exception:
            pass

    body_dbs, body_colliders = extract_dynamic_bones_and_colliders(env_body, body_root)
    bb_dbs, bb_colliders = extract_dynamic_bones_and_colliders(env_body, body_bone_root)
    head_dbs, head_colliders = extract_dynamic_bones_and_colliders(env_head, head_root)
    colliders = body_colliders + bb_colliders + head_colliders
    dynamic_bones = body_dbs + bb_dbs + head_dbs

    meta = {
        "version": 9,
        "bones": bones,
        "head_bones": head_bones,
        "colliders": colliders,
        "dynamic_bones": dynamic_bones,
        "body_meshes": body_meshes,
        "head_meshes": head_meshes,
        "anm_body": anm_body,
        "anm_head": anm_head,
        "textures": {
            "body_t": str(tex_dir / "cf_body_00_t.png"),
            "body_mc": str(tex_dir / "cf_body_00_mc.png"),
            "body_paintmask": str(tex_dir / "cf_body_01_mp.png"),
            "face_t": str(tex_dir / "cf_face_00_t.png"),
            "face_mc": str(tex_dir / "cf_face_00_mc.png"),
            "face_paintmask": str(tex_dir / "cf_face_00_mp.png"),
            "lut_amount": str(lut_out),
        },
    }
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f)
    _BASE_FEMALE_CACHE = {"meta": str(meta_path), "bin": str(bin_path)}
    return _BASE_FEMALE_CACHE


_MOD_CATALOG_CACHE: Optional[Dict[str, Any]] = None


def _scan_one_zipmod(zp: str) -> Optional[Tuple[str, str, Dict[str, str], Dict[str, Dict[str, Dict[str, str]]]]]:
    try:
        with zipfile.ZipFile(zp) as zf:
            names = zf.namelist()
            if "manifest.xml" not in names:
                return None
            root = ET.fromstring(zf.read("manifest.xml"))
            guid = (root.findtext("guid") or "").strip()
            if not guid:
                return None
            bundles: Dict[str, str] = {}
            cats: Dict[str, Dict[str, Dict[str, str]]] = {}
            for n in names:
                nl = n.lower()
                if nl.endswith(".unity3d") and nl.startswith("abdata/"):
                    bundles[n[7:].replace("\\", "/")] = zp
                elif nl.startswith("abdata/list/characustom/") and nl.endswith(".csv"):
                    try:
                        txt = zf.read(n).decode("utf-8-sig", errors="replace")
                        lines = txt.splitlines()
                        if len(lines) < 5:
                            continue
                        cno = lines[0].split(",")[0].strip()
                        if not cno.isdigit():
                            continue
                        reader = csv.reader(lines[3:])
                        headers = next(reader, [])
                        cat_map = cats.setdefault(cno, {})
                        for row in reader:
                            if not row or not row[0].strip().isdigit():
                                continue
                            iid = str(int(row[0].strip()))
                            d = {headers[i].strip(): row[i].strip() for i in range(min(len(headers), len(row))) if headers[i].strip()}
                            d["zip"] = zp
                            cat_map[iid] = d
                    except Exception:
                        pass
            return (zp, guid, bundles, cats)
    except Exception:
        return None


def ensure_mod_catalog(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _MOD_CATALOG_CACHE, _MODS_DIR_MTIME_NS
    mods_dir = Path(abdata).resolve().parent / "mods"
    if not mods_dir.is_dir():
        return {"sig": [0, 0], "mods": {}, "bundles": {}}

    try:
        cur_mtime = mods_dir.stat().st_mtime_ns
    except OSError:
        cur_mtime = None
    if _MOD_CATALOG_CACHE is not None and cur_mtime is not None and _MODS_DIR_MTIME_NS == cur_mtime:
        return _MOD_CATALOG_CACHE

    all_zms: List[str] = []
    total_sz = 0
    for dp, _, fns in os.walk(mods_dir):
        for fn in fns:
            fp = os.path.join(dp, fn)
            is_zm = fn.lower().endswith((".zipmod", ".zip"))
            if not is_zm and "." not in fn:
                try:
                    with open(fp, "rb") as zchk:
                        is_zm = zchk.read(4) == b"PK\x03\x04"
                except OSError:
                    is_zm = False
            if is_zm:
                all_zms.append(fp)
                try:
                    total_sz += os.path.getsize(fp)
                except OSError:
                    pass
    sig = [len(all_zms), total_sz]

    if _MOD_CATALOG_CACHE is not None and _MOD_CATALOG_CACHE.get("sig") == sig:
        _MODS_DIR_MTIME_NS = cur_mtime
        return _MOD_CATALOG_CACHE

    mod_cat_path = cache_dir / "mod_catalog.json"
    if mod_cat_path.exists():
        try:
            with open(mod_cat_path, "r", encoding="utf-8") as f:
                cached = json.load(f)
            if cached.get("version") == 5 and cached.get("sig") == sig:
                _MOD_CATALOG_CACHE = cached
                _MODS_DIR_MTIME_NS = cur_mtime
                return cached
        except Exception:
            pass

    mods: Dict[str, Dict[str, Dict[str, Dict[str, str]]]] = {}
    bundles: Dict[str, List[str]] = {}
    with ThreadPoolExecutor(max_workers=12) as ex:
        for res in ex.map(_scan_one_zipmod, all_zms):
            if res is None:
                continue
            _zp, guid, zbundles, zcats = res
            for bpath, zfile in zbundles.items():
                lst = bundles.setdefault(bpath, [])
                if zfile not in lst:
                    lst.append(zfile)
            gmap = mods.setdefault(guid, {})
            for cno, cmap in zcats.items():
                gmap.setdefault(cno, {}).update(cmap)

    data = {"version": 5, "sig": sig, "mods": mods, "bundles": bundles}
    cache_dir.mkdir(parents=True, exist_ok=True)
    with open(mod_cat_path, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False)
    _MOD_CATALOG_CACHE = data
    _MODS_DIR_MTIME_NS = cur_mtime
    return data


def _normalize_ab_rel(ab_rel: str) -> str:
    norm = ab_rel.replace("\\", "/").lstrip("/")
    if norm.startswith("abdata/"):
        norm = norm[7:]
    return norm


def iter_candidate_bundles(
    ab_rel: str,
    abdata: Path,
    mod_catalog: Optional[Dict[str, Any]],
    mm_base: Optional[Path] = None,
    primary_zip: Optional[str] = None,
):
    """Yield UnityPy environments in proper Koikatsu priority:
    - Mod items (`primary_zip` set): primary zipmod -> matching mod bundles -> vanilla abdata.
    - Vanilla items (`primary_zip` None): vanilla abdata FIRST -> fallback to mod bundles if missing.
    """
    norm = _normalize_ab_rel(ab_rel)
    zip_member = f"abdata/{norm}"
    mm_arg = [str(mm_base)] if (mm_base is not None and mm_base.exists()) else []
    seen_zips = set()

    def load_zip(zpath: str):
        if zpath in seen_zips or not os.path.exists(zpath):
            return None
        seen_zips.add(zpath)
        ckey = (zpath, norm)
        with _ENV_LOCK:
            if ckey in _ENV_CACHE:
                return _ENV_CACHE[ckey]
        try:
            with _ZIP_LOCK:
                nset = _ZIP_NAMELIST_CACHE.get(zpath)
            if nset is None:
                with zipfile.ZipFile(zpath) as zf:
                    nset = set(zf.namelist())
                    with _ZIP_LOCK:
                        _ZIP_NAMELIST_CACHE[zpath] = nset
                    if zip_member not in nset:
                        return None
                    raw = zf.read(zip_member)
            else:
                if zip_member not in nset:
                    return None
                with zipfile.ZipFile(zpath) as zf:
                    raw = zf.read(zip_member)
            env = UnityPy.load(io.BytesIO(raw), *mm_arg)
            with _ENV_LOCK:
                if len(_ENV_CACHE) > 48:
                    _ENV_CACHE.clear()
                _ENV_CACHE[ckey] = env
            return env
        except Exception:
            pass
        return None

    def load_disk():
        disk_path = abdata / norm
        if disk_path.exists():
            ckey = ("disk", norm)
            with _ENV_LOCK:
                if ckey in _ENV_CACHE:
                    return _ENV_CACHE[ckey]
            try:
                env = UnityPy.load(str(disk_path), *mm_arg)
                with _ENV_LOCK:
                    if len(_ENV_CACHE) > 48:
                        _ENV_CACHE.clear()
                    _ENV_CACHE[ckey] = env
                return env
            except Exception:
                pass
        return None

    def zip_candidates() -> List[str]:
        if not mod_catalog:
            return []
        val = mod_catalog.get("bundles", {}).get(norm)
        if isinstance(val, list):
            return val
        if isinstance(val, str):
            return [val]
        return []

    if primary_zip:
        e = load_zip(primary_zip)
        if e is not None:
            yield e
        for zp in zip_candidates():
            e = load_zip(zp)
            if e is not None:
                yield e
        e = load_disk()
        if e is not None:
            yield e
    else:
        e = load_disk()
        if e is not None:
            yield e
        for zp in zip_candidates():
            e = load_zip(zp)
            if e is not None:
                yield e


def load_unitypy_bundle(
    ab_rel: str,
    abdata: Path,
    mod_catalog: Optional[Dict[str, Any]],
    mm_base: Optional[Path] = None,
    primary_zip: Optional[str] = None,
):
    for e in iter_candidate_bundles(ab_rel, abdata, mod_catalog, mm_base=mm_base, primary_zip=primary_zip):
        return e
    return None


def mod_part_key(mod_id: str, cat_no: int, slot: int) -> str:
    h = hashlib.sha1(f"{mod_id}:{cat_no}:{slot}".encode("utf-8")).hexdigest()[:12]
    return f"mod_{cat_no}_{h}_{slot}"


def _find_mod_item_fallback(
    mod_catalog: Optional[Dict[str, Any]],
    cat_no: int,
    item_id: int,
    tex_col: Optional[str] = None,
) -> Optional[Tuple[str, Dict[str, Any]]]:
    if not mod_catalog:
        return None
    mods = mod_catalog.get("mods") or {}
    c_key = str(cat_no)
    i_key = str(item_id)
    cands: List[Tuple[Tuple[str, str], str, Dict[str, Any]]] = []
    for mid, cats in mods.items():
        row = cats.get(c_key, {}).get(i_key)
        if not row:
            continue
        if tex_col is None:
            main_ab = row.get("MainAB", "0")
            main_data = row.get("MainData", "0")
            if not main_ab or main_ab == "0" or not main_data or main_data in ("0", "p_dummy"):
                continue
        else:
            ab_rel = row.get("MainAB", "0")
            if not ab_rel or ab_rel == "0":
                ab_rel = row.get("MainTexAB", "0")
            if not ab_rel or ab_rel == "0":
                ab_rel = row.get("ColorMaskAB", "0")
            tname = row.get(tex_col, "0")
            if not ab_rel or ab_rel == "0" or not tname or tname == "0":
                continue
        zname = os.path.basename(row.get("zip", "")).lower()
        cands.append(((zname, mid.lower()), mid, row))
    if not cands:
        return None
    cands.sort(key=lambda x: x[0])
    _, best_mid, best_row = cands[0]
    return best_mid, best_row


def resolve_part(
    abdata: Path,
    cache_dir: Path,
    catalog: Dict[str, Any],
    part_key: str,
    cat_no: int,
    item_id: int,
    mod_catalog: Optional[Dict[str, Any]] = None,
    mod_ref: Optional[Dict[str, Any]] = None,
    warn_list: Optional[List[str]] = None,
    slot_label: str = "",
) -> Optional[Dict[str, Any]]:
    def _warn(msg: str):
        if warn_list is not None:
            warn_list.append(msg)

    abdata = Path(abdata).resolve()
    cache_dir = Path(cache_dir).resolve()
    part_dir = cache_dir / "parts"
    part_dir.mkdir(parents=True, exist_ok=True)
    tag = slot_label or part_key

    primary_zip: Optional[str] = None
    if mod_ref:
        mid = str(mod_ref.get("mod_id", ""))
        mslot = int(mod_ref.get("slot", -1))
        mcno = int(mod_ref.get("category", cat_no))
        row = (
            (mod_catalog or {})
            .get("mods", {})
            .get(mid, {})
            .get(str(mcno), {})
            .get(str(mslot))
        )
        if not row:
            _warn(f"missing_mod {tag} mod={mid} cat={mcno} slot={mslot}")
            return None
        cat_no = mcno
        item_id = mslot
        part_key = mod_part_key(mid, mcno, mslot)
        primary_zip = row.get("zip")
    else:
        cat_map = catalog["categories"].get(str(cat_no), {})
        row = cat_map.get(str(item_id))
        if not row and (cat_no in (200, 201, 202, 210, 211, 212) or item_id >= 99999999):
            row = cat_map.get("0")
        if not row and (item_id > 0 or cat_no > 120):
            fb = _find_mod_item_fallback(mod_catalog, cat_no, item_id)
            if fb is not None:
                fb_mid, row = fb
                part_key = mod_part_key(fb_mid, cat_no, item_id)
                primary_zip = row.get("zip")
        if not row:
            if item_id > 0 or cat_no > 120:
                _warn(f"missing_item {tag} cat={cat_no} id={item_id}")
            return None

    hide_bot = (cat_no == 105 and int(row.get("Coordinate", "0") or 0) == 2)
    want_version = 10 if primary_zip else (9 if cat_no == 100 else 8)
    ckey = (part_key, want_version)
    if ckey in _PART_RESULT_CACHE:
        res = _PART_RESULT_CACHE[ckey]
        if os.path.exists(res["meta"]) and os.path.exists(res["bin"]):
            return res

    meta_path = part_dir / f"{part_key}.json"
    bin_path = part_dir / f"{part_key}.bin"
    if meta_path.exists() and bin_path.exists():
        try:
            with open(meta_path, "r", encoding="utf-8") as f:
                head = f.read(64)
            if f'"version": {want_version}' in head:
                res = {"key": part_key, "meta": str(meta_path), "bin": str(bin_path), "hide_bot": hide_bot}
                _PART_RESULT_CACHE[ckey] = res
                return res
        except Exception:
            pass

    main_ab = row.get("MainAB", "0")
    main_data = row.get("MainData", "0")
    if not main_ab or main_ab == "0" or not main_data or main_data in ("0", "p_dummy"):
        return None

    tex_dir = (cache_dir / "textures" / "mods" / part_key) if primary_zip else (cache_dir / "textures")
    tex_dir.mkdir(parents=True, exist_ok=True)
    mm_base = abdata / "chara" / "mm_base.unity3d"
    env = None
    target_go = None
    main_data_lower = main_data.lower()
    for cand_env in iter_candidate_bundles(main_ab, abdata, mod_catalog, mm_base=mm_base, primary_zip=primary_zip):
        ci_go = None
        for obj in cand_env.objects:
            if obj.type.name == "GameObject":
                d = obj.read()
                if d.m_Name == main_data:
                    env = cand_env
                    target_go = d
                    break
                if ci_go is None and d.m_Name.lower() == main_data_lower:
                    ci_go = d
        if target_go is None and ci_go is not None:
            env = cand_env
            target_go = ci_go
        if target_go is not None:
            break

    if env is None or target_go is None:
        _warn(f"missing_bundle_obj {tag} cat={cat_no} id={item_id} ab={main_ab} go={main_data}")
        return None

    # Map renderer GameObject names -> ChaClothesComponent group & ChaAccessoryComponent color/move targets
    rend_group: Dict[str, int] = {}
    use_color = [True, True, True]
    rend_hair: List[str] = []
    move_pids: List[Optional[int]] = [None, None]
    for comp in getattr(target_go, "m_Component", []):
        try:
            if comp.component.type.name != "MonoBehaviour":
                continue
            mb = comp.component.read_typetree()
            if "useColor01" in mb or "rendHair" in mb:
                if "useColor01" in mb:
                    use_color = [
                        bool(mb.get("useColor01", 1)),
                        bool(mb.get("useColor02", 1)),
                        bool(mb.get("useColor03", 1)),
                    ]
                    for m_idx, mk in enumerate(("trfMove01", "trfMove02")):
                        mv = mb.get(mk)
                        if isinstance(mv, dict) and mv.get("m_PathID"):
                            move_pids[m_idx] = int(mv["m_PathID"])
                for ref in mb.get("rendHair") or []:
                    pid = ref.get("m_PathID") if isinstance(ref, dict) else None
                    if pid:
                        try:
                            ro = target_go.assets_file.objects.get(pid)
                            if ro is not None:
                                rd = ro.read()
                                gn = rd.m_GameObject.read().m_Name if hasattr(rd, "m_GameObject") else rd.m_Name
                                if gn not in rend_hair:
                                    rend_hair.append(gn)
                        except Exception:
                            pass
                if "rendNormal01" not in mb:
                    continue
            if "rendNormal01" not in mb:
                continue
            for grp_idx, keys in [
                (1, ("rendNormal01", "rendAlpha01")),
                (2, ("rendNormal02", "rendAlpha02")),
                (3, ("rendNormal03",)),
            ]:
                for k in keys:
                    for ref in mb.get(k) or []:
                        pid = ref.get("m_PathID") if isinstance(ref, dict) else None
                        if not pid:
                            continue
                        try:
                            ro = target_go.assets_file.objects.get(pid)
                            if ro is None:
                                continue
                            rd = ro.read()
                            gn = rd.m_GameObject.read().m_Name if hasattr(rd, "m_GameObject") else rd.m_Name
                            rend_group[gn] = grp_idx
                        except Exception:
                            pass
            break
        except Exception:
            pass

    # Resolve ChaListData MainTex/ColorMask/AlphaMask/LineMask pairs 01, 02, 03
    extra_tex_groups: Dict[int, Dict[str, Optional[str]]] = {1: {}, 2: {}, 3: {}}
    for grp_idx, ab_col, tex_col, slot_name in [
        (1, "MainTexAB", "MainTex", "_MainTex"),
        (1, "ColorMaskAB", "ColorMaskTex", "_ColorMask"),
        (1, "AlphaMaskAB", "AlphaMaskTex", "_AlphaMask"),
        (1, "LineMaskAB", "LineMaskTex", "_LineMask"),
        (2, "MainTex02AB", "MainTex02", "_MainTex"),
        (2, "ColorMask02AB", "ColorMask02Tex", "_ColorMask"),
        (2, "AlphaMask02AB", "AlphaMask02Tex", "_AlphaMask"),
        (3, "MainTex03AB", "MainTex03", "_MainTex"),
        (3, "ColorMask03AB", "ColorMask03Tex", "_ColorMask"),
        (3, "AlphaMask03AB", "AlphaMask03Tex", "_AlphaMask"),
    ]:
        tname = row.get(tex_col, "0")
        tab = row.get(ab_col, "0")
        if tname and tname != "0":
            # Some third-party mod CSVs omit a column header, shifting an .unity3d bundle name or flag into a texture column.
            if tname.lower().endswith(".unity3d") or (tname.isdigit() and tab and tab.lower().endswith(".unity3d")):
                continue
            search_env = env if (not tab or tab == "0" or tab == main_ab) else load_unitypy_bundle(tab, abdata, mod_catalog, primary_zip=primary_zip)
            found = find_texture_in_env(search_env, tname, tex_dir) if search_env is not None else None
            if not found and primary_zip:
                found = _extract_zip_loose_png(primary_zip, tab if (tab and tab != "0") else main_ab, tname, tex_dir)
            if found:
                extra_tex_groups[grp_idx][slot_name] = found
            else:
                _warn(f"missing_part_tex {tag} {slot_name}={tname} ab={tab or main_ab}")

    part_bones, pid_to_idx = collect_transform_tree(target_go)
    hair_length_targets: List[Dict[str, Any]] = []
    if cat_no in (101, 102, 103, 104):
        go_pids, _ = _collect_descendants(target_go)
        for obj in env.objects:
            if obj.type.name != "MonoBehaviour":
                continue
            try:
                mb = obj.read_typetree()
                if not isinstance(mb, dict) or "trfLength" not in mb or "baseLength" not in mb:
                    continue
                go_pid = (mb.get("m_GameObject") or {}).get("m_PathID")
                if go_pid not in go_pids:
                    continue
                add_len = float(mb.get("addLength", 0.0))
                if abs(add_len) < 1e-6:
                    continue
                trefs = mb.get("trfLength") or []
                blens = mb.get("baseLength") or []
                for ref, blen in zip(trefs, blens):
                    tpid = ref.get("m_PathID") if isinstance(ref, dict) else None
                    if tpid in pid_to_idx:
                        hair_length_targets.append({
                            "bone_idx": int(pid_to_idx[tpid]),
                            "base_length": float(blen),
                            "add_length": add_len,
                        })
            except Exception:
                pass
    with open(bin_path, "wb") as bf:
        meshes = extract_gameobject_meshes(
            env,
            target_go,
            bf,
            tex_dir,
            [],
            extract_blendshapes=(cat_no == 100),
            pid_to_idx=pid_to_idx,
        )
    if len(meshes) == 0 and (item_id > 0 or mod_ref is not None):
        _warn(f"empty_part_meshes {tag} cat={cat_no} id={item_id} go={main_data}")

    # Merge ChaListData textures into extracted meshes by ChaClothesComponent group (never onto emblem meshes)
    for m in meshes:
        mname = m.get("name", "").lower()
        mat_name = str(m.get("material", {}).get("name", "")).lower()
        if "emblem" in mname or "enblem" in mname or "emblem" in mat_name:
            continue
        grp = rend_group.get(m.get("name", ""), 1)
        merged_tex = dict(extra_tex_groups[1])
        if grp in (2, 3):
            merged_tex.update(extra_tex_groups[grp])
        for k, v in merged_tex.items():
            if v:
                m["textures"][k] = v

    # Resolve OverInnerMask (for jacket B hiding covered inner shirt A)
    over_inner_mask = None
    oim_ab = row.get("OverInnerMaskAB", "0")
    oim_name = row.get("OverInnerMask", "0")
    if oim_ab and oim_ab != "0" and oim_name and oim_name != "0":
        for oim_env in iter_candidate_bundles(oim_ab, abdata, mod_catalog, primary_zip=primary_zip):
            found_oim = find_texture_in_env(oim_env, oim_name, tex_dir)
            if found_oim:
                over_inner_mask = found_oim
                break

    part_dbs, part_colliders = extract_dynamic_bones_and_colliders(env, target_go)
    move_idx = pid_to_idx.get(move_pids[0]) if move_pids[0] is not None else None
    move2_idx = pid_to_idx.get(move_pids[1]) if move_pids[1] is not None else None

    meta = {
        "version": want_version,
        "key": part_key,
        "name": row.get("Name", ""),
        "cat_no": cat_no,
        "item_id": item_id,
        "kind": int(row.get("Kind", "0") or 0),
        "state_type": int(row.get("StateType", "0") or 0),
        "use_color": use_color,
        "rend_hair": rend_hair,
        "move_idx": move_idx,
        "move2_idx": move2_idx,
        "bones": part_bones,
        "hair_length_targets": hair_length_targets,
        "dynamic_bones": part_dbs,
        "colliders": part_colliders,
        "over_inner_mask": over_inner_mask,
        "meshes": meshes,
    }
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f)
    res = {"key": part_key, "meta": str(meta_path), "bin": str(bin_path), "hide_bot": hide_bot}
    _PART_RESULT_CACHE[ckey] = res
    return res


def _extract_zip_loose_png(
    primary_zip: Optional[str],
    ab_rel: str,
    tname: str,
    tex_dir: Path,
) -> Optional[str]:
    if not primary_zip or not os.path.exists(primary_zip) or not tname or tname == "0":
        return None
    norm_ab = _normalize_ab_rel(ab_rel) if ab_rel and ab_rel != "0" else ""
    ab_stem = norm_ab[:-8] if norm_ab.lower().endswith(".unity3d") else norm_ab
    cand_lower = f"abdata/{ab_stem}/{tname}.png".lower() if ab_stem else ""
    fallback_suffix = f"/{tname}.png".lower()
    try:
        with _ZIP_LOCK:
            nset = _ZIP_NAMELIST_CACHE.get(primary_zip)
        with zipfile.ZipFile(primary_zip) as zf:
            if nset is None:
                nset = set(zf.namelist())
                with _ZIP_LOCK:
                    _ZIP_NAMELIST_CACHE[primary_zip] = nset
            hit = None
            for n in nset:
                nl = n.lower()
                if nl == cand_lower:
                    hit = n
                    break
                if hit is None and nl.endswith(fallback_suffix):
                    hit = n
            if hit:
                tex_dir.mkdir(parents=True, exist_ok=True)
                out_path = tex_dir / f"{tname}.png"
                out_path.write_bytes(zf.read(hit))
                return str(out_path)
    except Exception:
        pass
    return None


def resolve_texture_item(
    abdata: Path,
    cache_dir: Path,
    catalog: Dict[str, Any],
    cat_no: int,
    item_id: int,
    tex_col: str,
    mod_catalog: Optional[Dict[str, Any]] = None,
    mod_ref: Optional[Dict[str, Any]] = None,
    warn_list: Optional[List[str]] = None,
    slot_label: str = "",
) -> Optional[str]:
    def _warn(msg: str):
        if warn_list is not None:
            warn_list.append(msg)

    mid = str(mod_ref.get("mod_id", "")) if mod_ref else ""
    mslot = int(mod_ref.get("slot", -1)) if mod_ref else item_id
    mcno = int(mod_ref.get("category", cat_no)) if mod_ref else cat_no
    if mcno == 0:
        mcno = cat_no
    tcache_key = (mcno, mslot, tex_col, mid)
    if tcache_key in _TEX_ITEM_CACHE:
        cached_p = _TEX_ITEM_CACHE[tcache_key]
        if cached_p is not None and os.path.exists(cached_p):
            return cached_p
        if cached_p is None:
            return None

    abdata = Path(abdata).resolve()
    cache_dir = Path(cache_dir).resolve()
    primary_zip: Optional[str] = None
    eff_mid = mid
    tag = slot_label or f"cat{cat_no}_{item_id}"
    if mod_ref:
        row = (
            (mod_catalog or {})
            .get("mods", {})
            .get(mid, {})
            .get(str(mcno), {})
            .get(str(mslot))
        )
        if not row:
            _TEX_ITEM_CACHE[tcache_key] = None
            _warn(f"missing_mod_tex {tag} mod={mid} cat={mcno} slot={mslot}")
            return None
        primary_zip = row.get("zip")
    else:
        row = catalog["categories"].get(str(cat_no), {}).get(str(item_id))
        if not row and item_id > 0:
            fb = _find_mod_item_fallback(mod_catalog, cat_no, item_id, tex_col=tex_col)
            if fb is not None:
                eff_mid, row = fb
                primary_zip = row.get("zip")
        if not row:
            _TEX_ITEM_CACHE[tcache_key] = None
            if item_id > 0:
                _warn(f"missing_tex_item {tag} cat={cat_no} id={item_id}")
            return None

    ab_rel = row.get("MainAB", "0")
    if not ab_rel or ab_rel == "0":
        ab_rel = row.get("MainTexAB", "0")
    if not ab_rel or ab_rel == "0":
        ab_rel = row.get("ColorMaskAB", "0")
    tname = row.get(tex_col, "0")
    if not ab_rel or ab_rel == "0" or not tname or tname == "0":
        _TEX_ITEM_CACHE[tcache_key] = None
        return None
    tex_dir = (
        (cache_dir / "textures" / "mods" / mod_part_key(eff_mid, mcno, mslot))
        if (eff_mid and primary_zip)
        else (cache_dir / "textures")
    )
    out_path = tex_dir / f"{tname}.png"
    if out_path.exists():
        res_p = str(out_path)
        _TEX_ITEM_CACHE[tcache_key] = res_p
        return res_p
    for env in iter_candidate_bundles(ab_rel, abdata, mod_catalog, primary_zip=primary_zip):
        found = find_texture_in_env(env, tname, tex_dir)
        if found:
            _TEX_ITEM_CACHE[tcache_key] = found
            return found
    loose = _extract_zip_loose_png(primary_zip, ab_rel, tname, tex_dir)
    if loose:
        _TEX_ITEM_CACHE[tcache_key] = loose
        return loose
    _TEX_ITEM_CACHE[tcache_key] = None
    _warn(f"missing_tex_asset {tag} {tex_col}={tname} ab={ab_rel}")
    return None


def handle_extract_card(abdata: Path, cache_dir: Path, req: Dict[str, Any]) -> Dict[str, Any]:
    catalog = ensure_catalog(abdata, cache_dir)
    mod_catalog = ensure_mod_catalog(abdata, cache_dir)
    base = ensure_base_female(abdata, cache_dir)

    part_jobs: List[Tuple[str, str, int, int, Optional[Dict[str, Any]]]] = []

    # Head (100) when non-default headId or UAR head mod
    head_id = int(req.get("head_id", 0) or 0)
    face_mods = req.get("face_mods", {})
    head_mref = face_mods.get("head")
    if head_id > 0 or head_mref is not None:
        part_jobs.append(("head", f"cat100_{head_id}", 100, head_id, head_mref))

    # Hair: 101=back, 102=front, 103=side, 104=ext
    hair_ids = req.get("hair", [0, 0, 0, 0])
    hair_mods = req.get("hair_mods", [None, None, None, None])
    for idx, cno in enumerate([101, 102, 103, 104]):
        hid = int(hair_ids[idx]) if idx < len(hair_ids) else 0
        mref = hair_mods[idx] if idx < len(hair_mods) else None
        if hid >= 0 or mref is not None:
            part_jobs.append((f"hair_{idx}", f"cat{cno}_{hid}", cno, hid, mref))

    # Clothes: [top, bot, bra, shorts, gloves, panst, socks, inner_shoes, outer_shoes]
    cloth_ids = req.get("clothes", [0] * 9)
    cloth_mods = req.get("cloth_mods", [None] * 9)
    sub_ids = req.get("sub_parts", [0, 0, 0])
    sub_mods = req.get("sub_part_mods", [None, None, None])

    # Top (105)
    top_id = int(cloth_ids[0]) if len(cloth_ids) > 0 else 0
    top_mref = cloth_mods[0] if len(cloth_mods) > 0 else None
    if top_id > 0 or top_mref is not None:
        if top_mref is not None:
            top_row = (
                mod_catalog.get("mods", {})
                .get(str(top_mref.get("mod_id", "")), {})
                .get(str(top_mref.get("category", 105) or 105), {})
                .get(str(top_mref.get("slot", -1)), {})
            )
        else:
            top_row = catalog["categories"].get("105", {}).get(str(top_id), {})
        top_kind = int(top_row.get("Kind", "0") or 0)
        if top_kind == 1:
            for si, cno in enumerate([200, 201, 202]):
                sid = int(sub_ids[si]) if si < len(sub_ids) else 0
                smref = sub_mods[si] if si < len(sub_mods) else None
                part_jobs.append((f"top_sub_{si}", f"cat{cno}_{sid}", cno, sid, smref))
        elif top_kind == 2:
            for si, cno in enumerate([210, 211, 212]):
                sid = int(sub_ids[si]) if si < len(sub_ids) else 0
                smref = sub_mods[si] if si < len(sub_mods) else None
                part_jobs.append((f"top_sub_{si}", f"cat{cno}_{sid}", cno, sid, smref))
        else:
            part_jobs.append(("cloth_0", f"cat105_{top_id}", 105, top_id, top_mref))

    for slot_idx, cno in [(1, 106), (2, 107), (3, 108), (4, 109), (5, 110), (6, 111), (7, 112), (8, 112)]:
        cid = int(cloth_ids[slot_idx]) if slot_idx < len(cloth_ids) else 0
        cmref = cloth_mods[slot_idx] if slot_idx < len(cloth_mods) else None
        if cid > 0 or cmref is not None:
            part_jobs.append((f"cloth_{slot_idx}", f"cat{cno}_{cid}", cno, cid, cmref))

    # Accessories: list of {slot, type, id, mod_ref}
    for acc in req.get("accessories", []):
        cno = int(acc.get("type", 120))
        aid = int(acc.get("id", 0))
        slot = int(acc.get("slot", 0))
        mref = acc.get("mod_ref")
        if cno > 120 and (aid >= 0 or mref is not None):
            part_jobs.append((f"acc_{slot}", f"cat{cno}_{aid}", cno, aid, mref))

    warnings: List[str] = []
    parts_out: Dict[str, Any] = {}
    if len(part_jobs) > 1:
        def _run_part(job):
            out_k, pk, cno, iid, mref = job
            pw: List[str] = []
            try:
                res = resolve_part(abdata, cache_dir, catalog, pk, cno, iid, mod_catalog, mref, warn_list=pw, slot_label=out_k)
                return out_k, res, pw
            except Exception as e:
                pw.append(f"part_error {out_k} cat={cno} id={iid}: {e}")
                return out_k, None, pw
        with ThreadPoolExecutor(max_workers=6) as ex:
            for out_k, res, pw in ex.map(_run_part, part_jobs):
                warnings.extend(pw)
                if res:
                    parts_out[out_k] = res
    else:
        for out_k, pk, cno, iid, mref in part_jobs:
            try:
                res = resolve_part(abdata, cache_dir, catalog, pk, cno, iid, mod_catalog, mref, warn_list=warnings, slot_label=out_k)
                if res:
                    parts_out[out_k] = res
            except Exception as e:
                warnings.append(f"part_error {out_k} cat={cno} id={iid}: {e}")

    # Face & body textures
    tex_out: Dict[str, str] = {}
    for key, cno, tid, col, mod_key in [
        ("eyebrow", 406, req.get("eyebrow_id", 0), "EyebrowTex", "eyebrow"),
        ("white", 407, req.get("white_id", 0), "EyeWhiteTex", "white"),
        ("eye_l", 408, req.get("eye_l_id", 0), "EyeTex", "eye_l"),
        ("eye_r", 408, req.get("eye_r_id", 0), "EyeTex", "eye_r"),
        ("eye_grad_l", 409, req.get("eye_grad_l_id", 0), "ColorMaskTex", "eye_grad_l"),
        ("eye_grad_r", 409, req.get("eye_grad_r_id", 0), "ColorMaskTex", "eye_grad_r"),
        ("hl_up", 410, req.get("hl_up_id", 0), "EyeHiUpTex", "hl_up"),
        ("hl_down", 411, req.get("hl_down_id", 0), "EyeHiDownTex", "hl_down"),
        ("eyeline_up", 412, req.get("eyeline_up_id", 0), "EyelineUpTex", "eyeline_up"),
        ("eyeline_shadow", 412, req.get("eyeline_up_id", 0), "EyelineShadowTex", "eyeline_up"),
        ("eyeline_down", 413, req.get("eyeline_down_id", 0), "EyelineDownTex", "eyeline_down"),
        ("cheek", 402, req.get("cheek_id", 0), "CheekTex", "cheek"),
        ("nose", 414, req.get("nose_id", 0), "NoseTex", "nose"),
        ("eyeshadow", 401, req.get("eyeshadow_id", 0), "EyeshadowTex", "eyeshadow"),
        ("lip", 403, req.get("lip_id", 0), "LipTex", "lip"),
        ("lip_line", 404, req.get("lip_line_id", 0), "LiplineTex", "lip_line"),
        ("hair_gloss", 433, req.get("gloss_id", 0), "MainTex", "hair_gloss"),
        ("nip", 423, req.get("nip_id", 0), "NipTex", "nip"),
        ("face_detail", 400, req.get("detail_id", 0), "LineMask", "face_detail"),
        ("body_detail", 420, req.get("body_detail_id", 0), "LineMask", "body_detail"),
        ("body_paint_0", 421, (req.get("body_paint_id") or [0, 0])[0], "PaintTex", "body_paint_0"),
        ("body_paint_1", 421, (req.get("body_paint_id") or [0, 0])[1], "PaintTex", "body_paint_1"),
        ("face_paint_0", 405, (req.get("face_paint_id") or [0, 0])[0], "PaintTex", "face_paint_0"),
        ("face_paint_1", 405, (req.get("face_paint_id") or [0, 0])[1], "PaintTex", "face_paint_1"),
        ("mole", 415, req.get("mole_id", 0), "MoleTex", "mole"),
        ("sunburn", 422, req.get("sunburn_id", 0), "SunburnTex", "sunburn"),
        ("underhair", 424, req.get("underhair_id", 0), "UnderhairTex", "underhair"),
    ]:
        p = resolve_texture_item(abdata, cache_dir, catalog, cno, int(tid), col, mod_catalog, face_mods.get(mod_key), warn_list=warnings, slot_label=key)
        if p:
            tex_out[key] = p

    pat_mods = req.get("pattern_mods", {})
    for pid in req.get("patterns", []):
        pid = int(pid)
        if pid > 0:
            p = resolve_texture_item(abdata, cache_dir, catalog, 430, pid, "MainTex", mod_catalog, pat_mods.get(str(pid)), warn_list=warnings, slot_label=f"pattern_{pid}")
            if p:
                tex_out[f"pattern_{pid}"] = p

    emb_mods = req.get("emblem_mods", {})
    for eid in req.get("emblems", []):
        eid = int(eid)
        if eid > 0:
            p = resolve_texture_item(abdata, cache_dir, catalog, 431, eid, "MainTex", mod_catalog, emb_mods.get(str(eid)), warn_list=warnings, slot_label=f"emblem_{eid}")
            if p:
                tex_out[f"emblem_{eid}"] = p

    return {
        "ok": True,
        "base": base,
        "catalog": str(cache_dir / "catalog.json"),
        "parts": parts_out,
        "textures": tex_out,
        "warnings": warnings,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--abdata", required=True)
    parser.add_argument("--cache", required=True)
    parser.add_argument("--mode", choices=["index", "extract_card", "server"], required=True)
    parser.add_argument("--request", help="JSON file or inline JSON for extract_card")
    args = parser.parse_args()

    abdata = Path(args.abdata).resolve()
    cache_dir = Path(args.cache).resolve()

    if args.mode == "index":
        ensure_catalog(abdata, cache_dir)
        base = ensure_base_female(abdata, cache_dir)
        print(json.dumps({"ok": True, "base": base, "catalog": str(cache_dir / "catalog.json")}), flush=True)
    elif args.mode == "extract_card":
        if os.path.exists(args.request):
            with open(args.request, "r", encoding="utf-8") as f:
                req = json.load(f)
        else:
            req = json.loads(args.request)
        res = handle_extract_card(abdata, cache_dir, req)
        print(json.dumps(res), flush=True)
    elif args.mode == "server":
        # Keep catalog & base preloaded and serve line-delimited JSON requests
        ensure_catalog(abdata, cache_dir)
        ensure_base_female(abdata, cache_dir)
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
                seq = req.get("seq", 0)
                if req.get("action") == "extract_texture":
                    catalog = ensure_catalog(abdata, cache_dir)
                    mod_catalog = ensure_mod_catalog(abdata, cache_dir)
                    p = resolve_texture_item(
                        abdata,
                        cache_dir,
                        catalog,
                        int(req.get("cat_no", 0)),
                        int(req.get("item_id", 0)),
                        str(req.get("tex_col", "MainTex")),
                        mod_catalog,
                        req.get("mod_ref"),
                    )
                    print(
                        json.dumps({
                            "ok": True,
                            "action": "extract_texture",
                            "seq": seq,
                            "key": str(req.get("key", "")),
                            "path": p,
                        }),
                        flush=True,
                    )
                else:
                    res = handle_extract_card(abdata, cache_dir, req)
                    res["seq"] = seq
                    print(json.dumps(res), flush=True)
            except Exception as e:
                print(json.dumps({"ok": False, "error": str(e)}), flush=True)


if __name__ == "__main__":
    main()

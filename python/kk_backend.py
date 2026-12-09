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
import re
import struct
import sys
import threading
import xml.etree.ElementTree as ET
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import msgpack
import UnityPy
from UnityPy.helpers.MeshHelper import MeshHandler

_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_BASE_FEMALE_CACHE: Optional[Dict[str, Any]] = None
_ANIM_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_BONE_HASH_CACHE: Optional[Dict[int, str]] = None
_MOD_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_MODS_DIR_MTIME_NS: Optional[int] = None
_PART_RESULT_CACHE: Dict[Tuple[str, int], Dict[str, Any]] = {}
_TEX_ITEM_CACHE: Dict[Tuple[int, int, str, str], Optional[str]] = {}
_CACHE_LOCK = threading.Lock()
_ZIP_NAMELIST_CACHE: Dict[str, set] = {}
_ZIP_LOCK = threading.Lock()
# Per-thread UnityPy environments because UnityPy's EndianBinaryReader cursor is not thread-safe.
_THREAD_ENV_LOCAL = threading.local()
VANILLA_HIDE_SHORTS_BOT_IDS = {1, 2, 3, 9, 16, 22, 25, 28, 29, 30, 32, 34, 35}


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
                tmp_path = out_path.with_name(f"{out_path.stem}.{threading.get_ident()}.tmp.png")
                img.save(str(tmp_path))
                try:
                    os.replace(str(tmp_path), str(out_path))
                except OSError:
                    if tmp_path.exists():
                        tmp_path.unlink(missing_ok=True)
                if out_path.exists():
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

    # Pack vertices into binary buffer (72 bytes/vertex, or 80 bytes for cf_O_face with UV1 for lips):
    # pos(3f=12) + norm(3f=12) + uv0(2f=8) + uv2(2f=8) [+ uv1(2f=8)] + bones(4u32=16) + weights(4f=16)
    vert_offset = bin_file.tell()
    normals = mh.m_Normals if len(mh.m_Normals) == vcount else [(0.0, 1.0, 0.0)] * vcount
    uvs = mh.m_UV0 if len(mh.m_UV0) == vcount else [(0.0, 0.0)] * vcount
    # cf_O_face uses UV3 (channel 6) for _overtex3 eyeshadow and UV1 (channel 4) for _overtex1 lip; hair/others use UV1 (channel 4) for _HairGloss
    extra_ch = 6 if node_name == "cf_O_face" else 4
    uvs2 = get_mesh_uv_channel(mesh_obj, extra_ch) or uvs
    has_face_uv1 = node_name == "cf_O_face"
    uvs1 = (get_mesh_uv_channel(mesh_obj, 4) or [(0.0, 0.0)] * vcount) if has_face_uv1 else None
    stride = 80 if has_face_uv1 else 72
    b_idx = mh.m_BoneIndices if mh.m_BoneIndices and len(mh.m_BoneIndices) == vcount else [(0, 0, 0, 0)] * vcount
    b_wgt = mh.m_BoneWeights if mh.m_BoneWeights and len(mh.m_BoneWeights) == vcount else [(1.0, 0.0, 0.0, 0.0)] * vcount

    chunk = bytearray(vcount * stride)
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
        if has_face_uv1:
            u1, v1 = uvs1[i][:2]
            struct.pack_into(
                "<12f4I4f",
                chunk,
                i * 80,
                float(vx), float(vy), float(vz),
                float(nx), float(ny), float(nz),
                float(u), float(1.0 - v),
                float(u2), float(1.0 - v2),
                float(u1), float(1.0 - v1),
                b0, b1, b2, b3,
                w0, w1, w2, w3,
            )
        else:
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
            "vertex_stride": stride,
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

            is_lod_low = go.m_Name.lower().endswith("_low") and "eyeline" not in go.m_Name.lower()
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
            if '"version": 11' in head:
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
        "version": 11,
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

    def _thread_env_cache() -> Dict[Tuple[str, str], Any]:
        cache = getattr(_THREAD_ENV_LOCAL, "env_cache", None)
        if cache is None:
            cache = {}
            _THREAD_ENV_LOCAL.env_cache = cache
        return cache

    def load_zip(zpath: str):
        if zpath in seen_zips or not os.path.exists(zpath):
            return None
        seen_zips.add(zpath)
        ckey = (zpath, norm)
        env_cache = _thread_env_cache()
        if ckey in env_cache:
            return env_cache[ckey]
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
            if len(env_cache) > 24:
                env_cache.clear()
            env_cache[ckey] = env
            return env
        except Exception:
            pass
        return None

    def load_disk():
        disk_path = abdata / norm
        if disk_path.exists():
            ckey = ("disk", norm)
            env_cache = _thread_env_cache()
            if ckey in env_cache:
                return env_cache[ckey]
            try:
                env = UnityPy.load(str(disk_path), *mm_arg)
                if len(env_cache) > 24:
                    env_cache.clear()
                env_cache[ckey] = env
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
    not_bra = (cat_no in (105, 200, 210, 211) and int(row.get("NotBra", "0") or 0) == 1)
    hide_shorts = (
        cat_no == 106
        and (
            int(row.get("HideShorts", "0") or 0) == 1
            or (primary_zip is None and item_id in VANILLA_HIDE_SHORTS_BOT_IDS)
        )
    ) or (cat_no == 107 and int(row.get("Coordinate", "0") or 0) == 2)
    hide_hair = (int(row.get("HideHair", "0") or 0) != 0)
    if cat_no == 100:
        want_version = 12 if primary_zip else 11
    elif cat_no in (101, 102, 103, 104):
        want_version = 11 if primary_zip else 9
    elif cat_no >= 105:
        want_version = 11 if primary_zip else 9
    else:
        want_version = 10 if primary_zip else 8
    ckey = (part_key, want_version)
    with _CACHE_LOCK:
        cached_res = _PART_RESULT_CACHE.get(ckey)
    if cached_res is not None:
        if os.path.exists(cached_res["meta"]) and os.path.exists(cached_res["bin"]):
            return cached_res

    meta_path = part_dir / f"{part_key}.json"
    bin_path = part_dir / f"{part_key}.bin"
    if meta_path.exists() and bin_path.exists():
        try:
            with open(meta_path, "r", encoding="utf-8") as f:
                head = f.read(64)
            if f'"version": {want_version}' in head:
                res = {"key": part_key, "meta": str(meta_path), "bin": str(bin_path), "hide_bot": hide_bot}
                with _CACHE_LOCK:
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

    # Resolve OverInnerMask (for jacket B hiding covered inner shirt A) & OverBraMask (for top hiding covered bra)
    over_inner_mask = None
    oim_ab = row.get("OverInnerMaskAB", "0")
    oim_name = row.get("OverInnerMask", "0")
    if oim_ab and oim_ab != "0" and oim_name and oim_name != "0":
        for oim_env in iter_candidate_bundles(oim_ab, abdata, mod_catalog, primary_zip=primary_zip):
            found_oim = find_texture_in_env(oim_env, oim_name, tex_dir)
            if found_oim:
                over_inner_mask = found_oim
                break

    over_bra_mask = None
    obm_ab = row.get("OverBraMaskAB", "0")
    obm_name = row.get("OverBraMask", "0")
    if obm_name and obm_name != "0":
        eff_obm_ab = obm_ab if (obm_ab and obm_ab != "0") else main_ab
        if eff_obm_ab and eff_obm_ab != "0":
            for obm_env in iter_candidate_bundles(eff_obm_ab, abdata, mod_catalog, primary_zip=primary_zip):
                found_obm = find_texture_in_env(obm_env, obm_name, tex_dir)
                if found_obm:
                    over_bra_mask = found_obm
                    break
            if not over_bra_mask and primary_zip:
                over_bra_mask = _extract_zip_loose_png(primary_zip, eff_obm_ab, obm_name, tex_dir)

    part_dbs, part_colliders = extract_dynamic_bones_and_colliders(env, target_go)
    part_anim_clip = None
    if cat_no in (101, 102, 103, 104, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132):
        part_anim_clip = _extract_part_anim_clip(env, part_bones, part_key)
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
        "not_bra": not_bra,
        "hide_shorts": hide_shorts,
        "hide_hair": hide_hair,
        "use_color": use_color,
        "rend_hair": rend_hair,
        "move_idx": move_idx,
        "move2_idx": move2_idx,
        "bones": part_bones,
        "hair_length_targets": hair_length_targets,
        "dynamic_bones": part_dbs,
        "colliders": part_colliders,
        "anim_clip": part_anim_clip,
        "over_inner_mask": over_inner_mask,
        "over_bra_mask": over_bra_mask,
        "meshes": meshes,
    }
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f)
    res = {"key": part_key, "meta": str(meta_path), "bin": str(bin_path), "hide_bot": hide_bot}
    with _CACHE_LOCK:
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


ANIM_CATALOG_VERSION = 3
ANIM_CLIP_VERSION = 1
_ENV_CACHE: Dict[str, Any] = {}


def get_cached_env(path: Path):
    key = str(path.resolve()).lower()
    env = _ENV_CACHE.get(key)
    if env is None:
        if len(_ENV_CACHE) >= 16:
            _ENV_CACHE.pop(next(iter(_ENV_CACHE)))
        env = UnityPy.load(str(path))
        _ENV_CACHE[key] = env
    return env


def _build_bone_hash_map(abdata: Path, cache_dir: Path) -> Dict[int, str]:
    global _BONE_HASH_CACHE
    if _BONE_HASH_CACHE is not None:
        return _BONE_HASH_CACHE
    base = ensure_base_female(abdata, cache_dir)
    bf_json = json.loads(Path(base["meta"]).read_text(encoding="utf-8"))
    body_bones = bf_json.get("bones", [])
    head_bones = bf_json.get("head_bones", [])

    paths = [""] * len(body_bones)
    hmap: Dict[int, str] = {}

    def register_path(full_path: str, target_bone: str):
        parts = full_path.split("/")
        for k in range(len(parts)):
            sub = "/".join(parts[k:])
            h = zlib.crc32(sub.encode("utf-8")) & 0xFFFFFFFF
            if h not in hmap:
                hmap[h] = target_bone

    for i, b in enumerate(body_bones):
        par = int(b.get("parent", -1))
        name = b["name"]
        p = f"{paths[par]}/{name}" if (par >= 0 and par < i and paths[par]) else name
        paths[i] = p
        register_path(p, name)

    head_parent = next((p for p in paths if p.endswith("/cf_s_head")), "")
    hpaths = [""] * len(head_bones)
    for i, b in enumerate(head_bones):
        par = int(b.get("parent", -1))
        name = b["name"]
        p = (
            f"{hpaths[par]}/{name}"
            if (par >= 0 and par < i and hpaths[par])
            else (f"{head_parent}/{name}" if head_parent else name)
        )
        hpaths[i] = p
        register_path(p, name)

    _BONE_HASH_CACHE = hmap
    return hmap


def _scan_studio_dat_poses(abdata: Path) -> List[Dict[str, Any]]:
    pose_root = abdata.parent / "UserData" / "studio" / "pose"
    if not pose_root.exists():
        return []
    out: List[Dict[str, Any]] = []
    for p in sorted(pose_root.rglob("*.dat")):
        name = p.stem
        group = -1
        category = -1
        no = -1
        try:
            with open(p, "rb") as f:
                raw = f.read(512)
            pos = 0

            def r7():
                nonlocal pos
                v = 0
                s = 0
                while pos < len(raw):
                    b = raw[pos]
                    pos += 1
                    v |= (b & 0x7F) << s
                    if not (b & 0x80):
                        return v
                    s += 7
                return 0

            hlen = r7()
            hdr = raw[pos : pos + hlen].decode("utf-8", "replace")
            pos += hlen
            if hdr == "【pose】" and pos + 8 <= len(raw):
                pos += 8  # version + sex
                nlen = r7()
                if pos + nlen <= len(raw):
                    nm = raw[pos : pos + nlen].decode("utf-8", "replace").strip()
                    pos += nlen
                    if nm:
                        name = nm
                    if pos + 12 <= len(raw):
                        group, category, no = struct.unpack_from("<3i", raw, pos)
        except Exception:
            pass
        rel_folder = str(p.parent.relative_to(pose_root)).replace("\\", "/")
        if rel_folder == ".":
            rel_folder = ""
        out.append({
            "name": name,
            "folder": rel_folder,
            "path": str(p),
            "group": group,
            "category": category,
            "no": no,
        })
    return out


_CJK_RE = re.compile(r"[\u3040-\u30ff\u4e00-\u9fff]")
_CYR_RE = re.compile(r"[\u0400-\u04ff]")
_FW_TRANS = str.maketrans(
    "０１２３４５６７８９ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺ",
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ",
)


def _read_xunity_txt(path: Path, out: Dict[str, str], skip_cyrillic: bool = False):
    try:
        for line in path.read_text(encoding="utf-8-sig", errors="replace").splitlines():
            s = line.strip()
            if not s or s.startswith(("#", "//", ";", "r:", "sr:")):
                continue
            if "=" not in s:
                continue
            k, v = s.split("=", 1)
            k = k.replace(r"\n", "\n").strip()
            v = v.replace(r"\n", "\n").strip()
            if not k or not v or _CJK_RE.search(v):
                continue
            if skip_cyrillic and _CYR_RE.search(v):
                continue
            out[k] = v
    except Exception:
        pass


def _load_anim_translations(abdata: Path, cache_dir: Path) -> Dict[str, str]:
    tr: Dict[str, str] = {}
    t_root = abdata.parent / "BepInEx" / "Translation"
    if (t_root / "ru" / "Text").exists():
        for txt in sorted((t_root / "ru" / "Text").glob("*.txt")):
            _read_xunity_txt(txt, tr, skip_cyrillic=True)
    if (t_root / "en" / "Text").exists():
        for txt in sorted((t_root / "en" / "Text").glob("*.txt")):
            _read_xunity_txt(txt, tr, skip_cyrillic=False)

    builtin = Path(__file__).resolve().parent.parent / "assets" / "anim_translations.txt"
    if builtin.exists():
        _read_xunity_txt(builtin, tr, skip_cyrillic=False)

    custom = cache_dir / "anim_translations_custom.txt"
    if custom.exists():
        _read_xunity_txt(custom, tr, skip_cyrillic=False)
    return tr


def _translate_anim_label(text: str, tr_map: Dict[str, str], missing: Optional[set] = None) -> str:
    if not text:
        return text
    if text in tr_map:
        return tr_map[text]
    norm = text.translate(_FW_TRANS)
    if norm in tr_map:
        return tr_map[norm]
    if _CJK_RE.search(norm):
        m = re.match(r"^(.+?)(\d+)$", norm)
        if m:
            base_en = tr_map.get(m.group(1).strip())
            if base_en and not _CJK_RE.search(base_en):
                return f"{base_en} {m.group(2)}"
        if missing is not None:
            missing.add(text)
    return text


def _index_bundle_anim_controllers(abdata: Path, bundle_rel: str, cache: Dict[str, Any]):
    key = bundle_rel.lower()
    if key in cache:
        return cache[key]
    p = abdata / bundle_rel
    if not p.exists():
        cache[key] = ({}, {}, {})
        return cache[key]
    try:
        env = get_cached_env(p)
        pid_to_name: Dict[int, str] = {}
        name_to_pids: Dict[str, List[int]] = {}
        for o in env.objects:
            if o.type.name == "AnimationClip":
                cn = getattr(o.read(), "m_Name", "")
                if cn:
                    pid_to_name[o.path_id] = cn
                    name_to_pids.setdefault(cn, []).append(o.path_id)
        ctrl_map: Dict[str, Dict[str, List[Tuple[str, int]]]] = {}
        for o in env.objects:
            if o.type.name == "AnimatorController":
                tt = o.read_typetree()
                cname = tt.get("m_Name", "")
                tos = dict(tt.get("m_TOS", []))
                clips_arr = tt.get("m_AnimationClips", [])
                st_map: Dict[str, List[Tuple[str, int]]] = {}
                for sm in tt.get("m_Controller", {}).get("m_StateMachineArray", []):
                    sd = sm.get("data", sm)
                    for st in sd.get("m_StateConstantArray", []):
                        std = st.get("data", st)
                        snm = tos.get(std.get("m_NameID"), "")
                        short_snm = snm.rsplit(".", 1)[-1] if snm else ""
                        if not short_snm:
                            continue
                        out: List[Tuple[str, int]] = []
                        seen_pids = set()
                        for bt in std.get("m_BlendTreeConstantArray", []):
                            btd = bt.get("data", bt)
                            for nd in btd.get("m_NodeArray", []):
                                ndd = nd.get("data", nd)
                                cid = ndd.get("m_ClipID", -1)
                                if 0 <= cid < len(clips_arr):
                                    pid = clips_arr[cid]["m_PathID"]
                                    clp = pid_to_name.get(pid, "")
                                    if clp and pid not in seen_pids:
                                        seen_pids.add(pid)
                                        out.append((clp, pid))
                        if out:
                            st_map[short_snm] = out
                if cname:
                    ctrl_map[cname] = st_map
        cache[key] = (ctrl_map, name_to_pids, pid_to_name)
    except Exception:
        cache[key] = ({}, {}, {})
    return cache[key]


def _pick_preferred_clip(cands: List[Tuple[str, int]], name_to_pids: Dict[str, List[int]]) -> str:
    chosen_name, chosen_pid = cands[0]
    for cn, pid in cands:
        if cn.endswith("_M") or cn.startswith("M_"):
            chosen_name, chosen_pid = cn, pid
            break
    if len(name_to_pids.get(chosen_name, [])) > 1:
        return f"{chosen_name}#{chosen_pid}"
    return chosen_name


def _resolve_studio_clip_name(
    abdata: Path,
    bundle_rel: str,
    ctrl_name: str,
    state_or_clip: str,
    cache: Dict[str, Any],
) -> str:
    ctrl_map, name_to_pids, _ = _index_bundle_anim_controllers(abdata, bundle_rel, cache)
    cand_names = [
        state_or_clip,
        f"{state_or_clip}_M",
        f"{state_or_clip}_L",
        f"{state_or_clip}_S",
        f"M_{state_or_clip}",
        f"M_{state_or_clip}1",
        f"L_{state_or_clip}",
        f"L_{state_or_clip}1",
        f"S_{state_or_clip}",
        f"S_{state_or_clip}1",
        f"{state_or_clip}1",
    ]
    if "_OUT_A" in state_or_clip:
        alt = state_or_clip.replace("_OUT_A", "_M_OUT_A")
        cand_names.extend([f"M_{alt}", f"L_{alt}", f"S_{alt}", alt])

    st_map = ctrl_map.get(ctrl_name, {}) if ctrl_name else {}
    for cand in cand_names:
        if cand in st_map and st_map[cand]:
            return _pick_preferred_clip(st_map[cand], name_to_pids)

    for cand in cand_names:
        pids = name_to_pids.get(cand)
        if pids:
            return f"{cand}#{pids[0]}" if len(pids) > 1 else cand

    for other_st_map in ctrl_map.values():
        for cand in cand_names:
            if cand in other_st_map and other_st_map[cand]:
                return _pick_preferred_clip(other_st_map[cand], name_to_pids)
    return state_or_clip


def ensure_anim_catalog(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _ANIM_CATALOG_CACHE
    cat_path = cache_dir / "anim_catalog.json"
    if _ANIM_CATALOG_CACHE is None and cat_path.exists():
        try:
            data = json.loads(cat_path.read_text(encoding="utf-8"))
            if data.get("version") == ANIM_CATALOG_VERSION and len(data.get("animations", [])) > 0:
                _ANIM_CATALOG_CACHE = data
        except Exception:
            _ANIM_CATALOG_CACHE = None

    if _ANIM_CATALOG_CACHE is None:
        animations: List[Dict[str, Any]] = []
        seen_entry_keys = set()
        seen_bundle_clips = set()
        studio_bones: Dict[str, Dict[str, Any]] = {}
        ctrl_idx_cache: Dict[str, Tuple[Dict[str, Dict[str, List[str]]], set]] = {}

        # 1. Custom Maker poses (customscenelist.unity3d)
        cscene = abdata / "custom" / "customscenelist.unity3d"
        if cscene.exists():
            try:
                env = get_cached_env(cscene)
                for o in env.objects:
                    if o.type.name != "MonoBehaviour":
                        continue
                    tt = o.read_typetree()
                    if tt.get("m_Name") in ("cus_pose", "cus_pose_trial"):
                        for row in tt.get("list", []):
                            cols = row.get("list", [])
                            if len(cols) >= 5 and cols[1].endswith(".unity3d") and cols[4]:
                                bdl = cols[1].replace("\\", "/")
                                clp = cols[4]
                                key = (-1, -1, -1, bdl.lower(), clp)
                                if key not in seen_entry_keys:
                                    seen_entry_keys.add(key)
                                    seen_bundle_clips.add((bdl.lower(), clp))
                                    animations.append({
                                        "name": cols[3] or clp,
                                        "category": "Maker",
                                        "bundle": bdl,
                                        "clip": clp,
                                        "group": -1,
                                        "cat_id": -1,
                                        "no": int(cols[0]) if cols[0].isdigit() else -1,
                                    })
            except Exception:
                pass

        # 2. Studio info tables (Bone_*, AnimeGroup_*, AnimeCategory_*, Anime_*, HAnime_*)
        studio_groups: Dict[int, str] = {}
        studio_cats: Dict[Tuple[int, int], str] = {}
        raw_animes: List[Tuple[int, int, int, str, str, str, str]] = []
        for ip in sorted((abdata / "studio" / "info").glob("*.unity3d")) if (abdata / "studio" / "info").exists() else []:
            try:
                env = get_cached_env(ip)
                for o in env.objects:
                    if o.type.name != "MonoBehaviour":
                        continue
                    tt = o.read_typetree()
                    nm = tt.get("m_Name", "")
                    rows = tt.get("list", [])
                    if nm.startswith("Bone_"):
                        for r in rows[1:]:
                            cols = r.get("list", [])
                            if len(cols) >= 4 and cols[0].isdigit() and cols[1]:
                                studio_bones[cols[0]] = {
                                    "bone": cols[1],
                                    "group": int(cols[3]) if cols[3].lstrip("-").isdigit() else -1,
                                }
                    elif nm.startswith("AnimeGroup_"):
                        for r in rows[1:]:
                            cols = r.get("list", [])
                            if len(cols) >= 2 and cols[0].lstrip("-").isdigit():
                                studio_groups[int(cols[0])] = cols[1]
                    elif nm.startswith("AnimeCategory_"):
                        parts = nm.split("_")
                        if len(parts) >= 3 and parts[2].isdigit():
                            g_id = int(parts[2])
                            for r in rows[1:]:
                                cols = r.get("list", [])
                                if len(cols) >= 2 and cols[0].isdigit():
                                    studio_cats[(g_id, int(cols[0]))] = cols[1]
                    elif nm.startswith("Anime_") and "_" in nm[6:]:
                        for r in rows[2:]:
                            cols = r.get("list", [])
                            if len(cols) >= 7 and cols[0].isdigit() and cols[4].endswith(".unity3d") and cols[6]:
                                raw_animes.append((
                                    int(cols[1]) if cols[1].lstrip("-").isdigit() else 0,
                                    int(cols[2]) if cols[2].lstrip("-").isdigit() else 0,
                                    int(cols[0]),
                                    cols[3] or cols[6],
                                    cols[4].replace("\\", "/"),
                                    cols[5],
                                    cols[6],
                                ))
                    elif nm.startswith("HAnime_") and "_" in nm[7:]:
                        for r in rows[2:]:
                            cols = r.get("list", [])
                            if len(cols) >= 9 and cols[0].isdigit():
                                bdl = (cols[6] or cols[4]).replace("\\", "/")
                                ctrl = cols[7] or cols[5]
                                st = cols[8]
                                if bdl.endswith(".unity3d") and st and "/male/" not in bdl.lower():
                                    raw_animes.append((
                                        int(cols[1]) if cols[1].lstrip("-").isdigit() else 0,
                                        int(cols[2]) if cols[2].lstrip("-").isdigit() else 0,
                                        int(cols[0]),
                                        cols[3] or st,
                                        bdl,
                                        ctrl,
                                        st,
                                    ))
            except Exception:
                pass

        for g_id, c_id, no, dname, bdl, ctrl_nm, state_or_clp in raw_animes:
            resolved_clp = _resolve_studio_clip_name(abdata, bdl, ctrl_nm, state_or_clp, ctrl_idx_cache)
            g_lbl = studio_groups.get(g_id, f"Group {g_id}")
            c_lbl = studio_cats.get((g_id, c_id), f"Cat {c_id}")
            key = (g_id, c_id, no, bdl.lower(), resolved_clp)
            if key not in seen_entry_keys:
                seen_entry_keys.add(key)
                seen_bundle_clips.add((bdl.lower(), resolved_clp))
                animations.append({
                    "name": dname,
                    "category": f"{g_lbl} / {c_lbl}",
                    "bundle": bdl,
                    "clip": resolved_clp,
                    "group": g_id,
                    "cat_id": c_id,
                    "no": no,
                })

        # 3. Any extra AnimationClips in custompose*, studio/anime*, action/animator*
        extra_dirs = [
            ("Maker", sorted((abdata / "custom").glob("custompose*.unity3d")) if (abdata / "custom").exists() else []),
            ("Studio", sorted((abdata / "studio" / "anime").glob("*.unity3d")) if (abdata / "studio" / "anime").exists() else []),
            ("Action", sorted((abdata / "action" / "animator").glob("*.unity3d")) if (abdata / "action" / "animator").exists() else []),
        ]
        for cat_lbl, files in extra_dirs:
            for fp in files:
                rel_b = str(fp.relative_to(abdata)).replace("\\", "/")
                try:
                    env = get_cached_env(fp)
                    for o in env.objects:
                        if o.type.name != "AnimationClip":
                            continue
                        clp = getattr(o.read(), "m_Name", "")
                        if not clp:
                            continue
                        if (rel_b.lower(), clp) not in seen_bundle_clips:
                            seen_bundle_clips.add((rel_b.lower(), clp))
                            animations.append({
                                "name": clp,
                                "category": f"{cat_lbl} ({fp.stem})",
                                "bundle": rel_b,
                                "clip": clp,
                                "group": -1,
                                "cat_id": -1,
                                "no": -1,
                            })
                except Exception:
                    pass

        _ANIM_CATALOG_CACHE = {
            "version": ANIM_CATALOG_VERSION,
            "animations": animations,
            "studio_bones": studio_bones,
        }
        if animations:
            try:
                cache_dir.mkdir(parents=True, exist_ok=True)
                cat_path.write_text(json.dumps(_ANIM_CATALOG_CACHE, ensure_ascii=False), encoding="utf-8")
            except Exception:
                pass

    tr_map = _load_anim_translations(abdata, cache_dir)
    missing_cjk: set = set()
    translated_anims: List[Dict[str, Any]] = []
    for a in _ANIM_CATALOG_CACHE.get("animations", []):
        item = dict(a)
        raw_name = item.get("name", "")
        item["name_raw"] = raw_name
        item["name"] = _translate_anim_label(raw_name, tr_map, missing_cjk)
        cat_parts = [
            _translate_anim_label(part.strip(), tr_map, missing_cjk)
            for part in item.get("category", "").split(" / ")
            if part.strip()
        ]
        if cat_parts:
            item["category"] = " / ".join(cat_parts)
        translated_anims.append(item)

    raw_poses = _scan_studio_dat_poses(abdata)
    translated_poses: List[Dict[str, Any]] = []
    for p in raw_poses:
        item = dict(p)
        raw_name = item.get("name", "")
        item["name_raw"] = raw_name
        item["name"] = _translate_anim_label(raw_name, tr_map, missing_cjk)
        if item.get("folder"):
            fparts = [
                _translate_anim_label(part, tr_map, missing_cjk)
                for part in item["folder"].split("/")
            ]
            item["folder"] = "/".join(fparts)
        translated_poses.append(item)

    missing_path = cache_dir / "untranslated_anims.txt"
    try:
        if missing_cjk:
            cache_dir.mkdir(parents=True, exist_ok=True)
            missing_lines = [
                "# Add translations in Original=English and copy/move to anim_translations_custom.txt",
                *[f"{s}=" for s in sorted(missing_cjk)],
            ]
            missing_path.write_text("\n".join(missing_lines) + "\n", encoding="utf-8")
        elif missing_path.exists():
            missing_path.unlink()
    except Exception:
        pass

    return {
        "version": ANIM_CATALOG_VERSION,
        "animations": translated_anims,
        "studio_bones": _ANIM_CATALOG_CACHE.get("studio_bones", {}),
        "poses": translated_poses,
    }


def _decode_streamed_clip(streamed_clip) -> List[Tuple[float, List[Tuple[int, Tuple[float, float, float, float]]]]]:
    u32 = list(streamed_clip.data)
    frames: List[Tuple[float, List[Tuple[int, Tuple[float, float, float, float]]]]] = []
    pos = 0
    n = len(u32)
    while pos + 2 <= n:
        t = struct.unpack("<f", struct.pack("<I", u32[pos]))[0]
        cnt = int(u32[pos + 1])
        pos += 2
        entries: List[Tuple[int, Tuple[float, float, float, float]]] = []
        if pos + cnt * 5 > n:
            break
        for _ in range(cnt):
            cidx = int(u32[pos])
            c0, c1, c2, c3 = struct.unpack("<4f", struct.pack("<4I", *u32[pos + 1 : pos + 5]))
            entries.append((cidx, (c0, c1, c2, c3)))
            pos += 5
        frames.append((t, entries))
    return frames


def _eval_streamed_at(frames, curve_count: int, target_times: List[float]) -> List[List[float]]:
    """Evaluate all StreamedClip curves across `target_times` in a single forward sweep."""
    if curve_count <= 0:
        return []
    n_t = len(target_times)
    out = [[0.0] * n_t for _ in range(curve_count)]
    if not frames:
        return out

    # Gather keyframe lists only once: (t, (d, c, b, a)) per curve
    curve_keys: List[List[Tuple[float, Tuple[float, float, float, float]]]] = [[] for _ in range(curve_count)]
    for ft, entries in frames:
        for cidx, coeff in entries:
            if 0 <= cidx < curve_count:
                curve_keys[cidx].append((ft, coeff))

    import bisect
    for cidx in range(curve_count):
        keys = curve_keys[cidx]
        if not keys:
            continue
        ktimes = [k[0] for k in keys]
        dst = out[cidx]
        for fi, t in enumerate(target_times):
            pos = bisect.bisect_right(ktimes, t) - 1
            if pos < 0:
                dst[fi] = keys[0][1][3]
            else:
                kt, (d, c, b, a) = keys[pos]
                if abs(kt) > 1e6 or pos + 1 >= len(keys):
                    dst[fi] = a
                else:
                    dt = t - kt
                    dst[fi] = ((d * dt + c) * dt + b) * dt + a
    return out


def _extract_part_anim_clip(env, part_bones: List[Dict[str, Any]], part_key: str) -> Optional[Dict[str, Any]]:
    """Extract an embedded AnimationClip from a hair/accessory prefab bundle (e.g. animated fox ears)."""
    if not part_bones:
        return None
    clips = []
    for o in env.objects:
        if o.type.name == "AnimationClip":
            try:
                rd = o.read()
                nm = getattr(rd, "m_Name", "") or ""
                clips.append((nm, rd))
            except Exception:
                pass
    if not clips:
        return None

    # Build CRC32 hash map for all full and relative transform paths in part_bones
    hmap: Dict[int, str] = {}
    for idx, b in enumerate(part_bones):
        chain: List[str] = []
        cur = idx
        seen = set()
        while 0 <= cur < len(part_bones) and cur not in seen:
            seen.add(cur)
            chain.append(part_bones[cur]["name"])
            cur = part_bones[cur].get("parent", -1)
        chain.reverse()
        bname = b["name"]
        for start in range(len(chain)):
            rel = "/".join(chain[start:])
            hmap[zlib.crc32(rel.encode("utf-8")) & 0xFFFFFFFF] = bname

    # Prefer non-test, non-color clips first
    clips.sort(key=lambda pair: (1 if ("test" in pair[0].lower() or "color" in pair[0].lower()) else 0, pair[0]))

    for clip_name, clip_obj in clips:
        try:
            mc = clip_obj.m_MuscleClip
            cd = mc.m_Clip.data
            sc = cd.m_StreamedClip
            dc = cd.m_DenseClip
            cc = cd.m_ConstantClip
            gb = clip_obj.m_ClipBindingConstant.genericBindings
        except Exception:
            continue

        # Check if any transform binding matches part_bones
        matched_any = any(
            int(b.typeID) == 4 and int(b.attribute) in (1, 2, 3) and int(b.path) in hmap
            for b in gb
        )
        if not matched_any:
            continue

        duration = float(getattr(mc, "m_StopTime", 0.0) or 0.0)
        if duration <= 1e-4:
            continue
        fps = min(20.0, 240.0 / duration) if duration > 12.0 else 20.0
        n_frames = max(2, int(round(duration * fps)) + 1)
        target_times = [(duration * i) / (n_frames - 1) for i in range(n_frames)]

        sc_cnt = int(sc.curveCount)
        dc_cnt = int(dc.m_CurveCount)
        cc_data = list(cc.data)
        sc_samples = _eval_streamed_at(_decode_streamed_clip(sc), sc_cnt, target_times)

        dc_samples: List[List[float]] = []
        if dc_cnt > 0 and dc.m_FrameCount > 0 and dc.m_SampleArray:
            arr = list(dc.m_SampleArray)
            begin_t = float(dc.m_BeginTime)
            dc_rate = float(dc.m_SampleRate)
            dc_frames = int(dc.m_FrameCount)
            dc_samples = [[0.0] * n_frames for _ in range(dc_cnt)]
            for fi, t in enumerate(target_times):
                ft = (t - begin_t) * dc_rate
                f0 = max(0, min(dc_frames - 1, int(ft)))
                f1 = max(0, min(dc_frames - 1, f0 + 1))
                alpha = max(0.0, min(1.0, ft - f0))
                base0 = f0 * dc_cnt
                base1 = f1 * dc_cnt
                for di in range(dc_cnt):
                    v0 = arr[base0 + di]
                    v1 = arr[base1 + di]
                    dc_samples[di][fi] = v0 + (v1 - v0) * alpha

        def get_curve_series(ci_idx: int) -> List[float]:
            if ci_idx < sc_cnt:
                return sc_samples[ci_idx]
            elif ci_idx < sc_cnt + dc_cnt:
                di = ci_idx - sc_cnt
                return dc_samples[di] if di < len(dc_samples) else [0.0] * n_frames
            else:
                ci = ci_idx - sc_cnt - dc_cnt
                val = float(cc_data[ci]) if 0 <= ci < len(cc_data) else 0.0
                return [val] * n_frames

        def compress_vec(frames_list: List[List[float]]) -> List[List[float]]:
            if not frames_list:
                return []
            f0 = frames_list[0]
            if all(all(abs(x - y) < 1e-4 for x, y in zip(row, f0)) for row in frames_list[1:]):
                return [[round(x, 6) for x in f0]]
            return [[round(x, 6) for x in row] for row in frames_list]

        bone_tracks: Dict[str, Dict[str, List[List[float]]]] = {}
        off = 0
        for b in gb:
            attr = int(b.attribute)
            width = 3 if attr in (1, 3) else (4 if attr == 2 else 1)
            if int(b.typeID) == 4 and attr in (1, 2, 3):
                bname = hmap.get(int(b.path))
                if bname:
                    series = [get_curve_series(off + k) for k in range(width)]
                    frames_vec = [[series[k][fi] for k in range(width)] for fi in range(n_frames)]
                    tr = bone_tracks.setdefault(bname, {})
                    if attr == 1:
                        tr["pos"] = compress_vec(frames_vec)
                    elif attr == 2:
                        qframes = []
                        for q in frames_vec:
                            ql = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]) ** 0.5
                            qframes.append([c / ql for c in q] if ql > 1e-6 else [0.0, 0.0, 0.0, 1.0])
                        tr["rot"] = compress_vec(qframes)
                    elif attr == 3:
                        tr["scale"] = compress_vec(frames_vec)
            off += width

        if bone_tracks:
            return {
                "name": clip_name,
                "bundle": part_key,
                "duration": round(duration, 6),
                "fps": round(fps, 3),
                "frame_count": n_frames,
                "loop_time": True,
                "tracks": [
                    {
                        "bone": bn,
                        "pos": tr.get("pos", []),
                        "rot": tr.get("rot", []),
                        "scale": tr.get("scale", []),
                    }
                    for bn, tr in bone_tracks.items()
                ],
            }
    return None


def extract_animation_clip(
    abdata: Path,
    cache_dir: Path,
    bundle_rel: str,
    clip_name: str,
) -> Optional[str]:
    h = hashlib.sha1(f"v{ANIM_CLIP_VERSION}:{bundle_rel}:{clip_name}".encode("utf-8")).hexdigest()[:16]
    anim_dir = cache_dir / "anims"
    anim_dir.mkdir(parents=True, exist_ok=True)
    out_path = anim_dir / f"{h}.json"
    if out_path.exists():
        return str(out_path)

    bdl_path = abdata / bundle_rel
    if not bdl_path.exists():
        return None
    hmap = _build_bone_hash_map(abdata, cache_dir)
    env = get_cached_env(bdl_path)

    target_pid: Optional[int] = None
    base_clip_name = clip_name
    if "#" in clip_name:
        head, tail = clip_name.rsplit("#", 1)
        if tail.lstrip("-").isdigit():
            target_pid = int(tail)
            base_clip_name = head

    clip_obj = None
    fallback_cands = (
        base_clip_name,
        f"{base_clip_name}_M",
        f"{base_clip_name}_L",
        f"{base_clip_name}_S",
        f"M_{base_clip_name}",
        f"M_{base_clip_name}1",
    )
    clips_by_name: Dict[str, Any] = {}
    for o in env.objects:
        if o.type.name == "AnimationClip":
            if target_pid is not None and o.path_id == target_pid:
                clip_obj = o.read()
                break
            rd = o.read()
            nm = getattr(rd, "m_Name", "")
            if target_pid is None and nm == base_clip_name:
                clip_obj = rd
                break
            if nm in fallback_cands and nm not in clips_by_name:
                clips_by_name[nm] = rd
    if clip_obj is None:
        for cand in fallback_cands:
            if cand in clips_by_name:
                clip_obj = clips_by_name[cand]
                break
    if clip_obj is None:
        return None

    mc = clip_obj.m_MuscleClip
    cd = mc.m_Clip.data
    sc = cd.m_StreamedClip
    dc = cd.m_DenseClip
    cc = cd.m_ConstantClip
    duration = float(getattr(mc, "m_StopTime", 0.0) or 0.0)
    loop_time = bool(getattr(mc, "m_LoopTime", False))

    if duration <= 1e-4:
        fps = 30.0
        target_times = [0.0]
    else:
        fps = min(30.0, 450.0 / duration) if duration > 15.0 else 30.0
        n_frames = max(2, int(round(duration * fps)) + 1)
        target_times = [(duration * i) / (n_frames - 1) for i in range(n_frames)]
    n_frames = len(target_times)

    sc_cnt = int(sc.curveCount)
    dc_cnt = int(dc.m_CurveCount)
    cc_data = list(cc.data)
    sc_samples = _eval_streamed_at(_decode_streamed_clip(sc), sc_cnt, target_times)

    dc_samples: List[List[float]] = []
    if dc_cnt > 0 and dc.m_FrameCount > 0 and dc.m_SampleArray:
        arr = list(dc.m_SampleArray)
        begin_t = float(dc.m_BeginTime)
        dc_rate = float(dc.m_SampleRate)
        dc_frames = int(dc.m_FrameCount)
        dc_samples = [[0.0] * n_frames for _ in range(dc_cnt)]
        for fi, t in enumerate(target_times):
            ft = (t - begin_t) * dc_rate
            f0 = max(0, min(dc_frames - 1, int(ft)))
            f1 = max(0, min(dc_frames - 1, f0 + 1))
            alpha = max(0.0, min(1.0, ft - f0))
            base0 = f0 * dc_cnt
            base1 = f1 * dc_cnt
            for di in range(dc_cnt):
                v0 = arr[base0 + di]
                v1 = arr[base1 + di]
                dc_samples[di][fi] = v0 + (v1 - v0) * alpha

    def get_curve_series(idx: int) -> List[float]:
        if idx < sc_cnt:
            return sc_samples[idx]
        elif idx < sc_cnt + dc_cnt:
            di = idx - sc_cnt
            return dc_samples[di] if di < len(dc_samples) else [0.0] * n_frames
        else:
            ci = idx - sc_cnt - dc_cnt
            val = float(cc_data[ci]) if 0 <= ci < len(cc_data) else 0.0
            return [val] * n_frames

    def compress_vec(frames_list: List[List[float]]) -> List[List[float]]:
        if not frames_list:
            return []
        f0 = frames_list[0]
        if all(all(abs(x - y) < 1e-4 for x, y in zip(row, f0)) for row in frames_list[1:]):
            return [[round(x, 6) for x in f0]]
        return [[round(x, 6) for x in row] for row in frames_list]

    gb = clip_obj.m_ClipBindingConstant.genericBindings
    bone_tracks: Dict[str, Dict[str, List[List[float]]]] = {}
    unique_paths = set()
    matched_paths = set()
    off = 0
    for b in gb:
        attr = int(b.attribute)
        width = 3 if attr in (1, 3) else (4 if attr == 2 else 1)
        if int(b.typeID) == 4 and attr in (1, 2, 3):
            ph = int(b.path)
            unique_paths.add(ph)
            bname = hmap.get(ph)
            if bname:
                matched_paths.add(ph)
                series = [get_curve_series(off + k) for k in range(width)]
                frames_vec = [[series[k][fi] for k in range(width)] for fi in range(n_frames)]
                tr = bone_tracks.setdefault(bname, {})
                if attr == 1:
                    tr["pos"] = compress_vec(frames_vec)
                elif attr == 2:
                    # Normalize quaternions per frame
                    qframes = []
                    for q in frames_vec:
                        ql = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]) ** 0.5
                        qframes.append([c / ql for c in q] if ql > 1e-6 else [0.0, 0.0, 0.0, 1.0])
                    tr["rot"] = compress_vec(qframes)
                elif attr == 3:
                    tr["scale"] = compress_vec(frames_vec)
        off += width

    tracks_list = []
    for bname, tr in bone_tracks.items():
        tracks_list.append({
            "bone": bname,
            "pos": tr.get("pos", []),
            "rot": tr.get("rot", []),
            "scale": tr.get("scale", []),
        })

    payload = {
        "name": clip_name,
        "bundle": bundle_rel,
        "duration": round(duration, 6),
        "fps": round(fps, 3),
        "frame_count": n_frames,
        "loop_time": loop_time,
        "tracks": tracks_list,
        "total_binding_paths": len(unique_paths),
        "matched_binding_paths": len(matched_paths),
    }
    out_path.write_text(json.dumps(payload), encoding="utf-8")
    return str(out_path)


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if hasattr(sys.stdin, "reconfigure"):
        sys.stdin.reconfigure(encoding="utf-8", errors="replace")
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
                elif req.get("action") == "list_animations":
                    cat = ensure_anim_catalog(abdata, cache_dir)
                    print(
                        json.dumps({
                            "ok": True,
                            "action": "list_animations",
                            "seq": seq,
                            "animations": cat.get("animations", []),
                            "studio_bones": cat.get("studio_bones", {}),
                            "poses": cat.get("poses", []),
                        }),
                        flush=True,
                    )
                elif req.get("action") == "extract_animation":
                    p = extract_animation_clip(
                        abdata,
                        cache_dir,
                        str(req.get("bundle", "")),
                        str(req.get("clip", "")),
                    )
                    print(
                        json.dumps({
                            "ok": p is not None,
                            "action": "extract_animation",
                            "seq": seq,
                            "bundle": str(req.get("bundle", "")),
                            "clip": str(req.get("clip", "")),
                            "path": p,
                            "error": None if p is not None else "AnimationClip not found",
                        }),
                        flush=True,
                    )
                else:
                    res = handle_extract_card(abdata, cache_dir, req)
                    res["seq"] = seq
                    print(json.dumps(res), flush=True)
            except Exception as e:
                act = req.get("action") if isinstance(locals().get("req"), dict) else None
                sq = req.get("seq", 0) if isinstance(locals().get("req"), dict) else 0
                print(json.dumps({"ok": False, "action": act, "seq": sq, "error": str(e)}), flush=True)


if __name__ == "__main__":
    main()

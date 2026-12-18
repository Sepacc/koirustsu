#!/usr/bin/env python3
"""
koiRUSTsu Asset Backend (Python + UnityPy)
Extracts and caches Koikatsu meshes, skeletons, shape animations, blendshapes,
and textures from an `abdata` directory for the Rust wgpu 3D viewer.
"""

import argparse
import bisect
import csv
import glob
import hashlib
import io
import json
import os
import pickle
import re
import struct
import subprocess
import sys
import threading
import atexit
import xml.etree.ElementTree as ET
import zipfile
import zlib
from collections import OrderedDict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import msgpack

UnityPy = None
MeshHandler = None
_UNITYPY_LOCK = threading.Lock()
_UNITYPY_PATCHED = False
_KTEX_HDR_STRUCT = struct.Struct("<4sHHIII")
# KTEX format codes (must match Rust renderer.rs):
# 1=BC1 (DXT1), 3=BC3 (DXT5), 4=RGBA8, 5=RGB24, 6=ARGB32, 7=BGRA32, 8=ALPHA8, 9=R8
_KTEX_FLAG_BOTTOM_UP = 1


class _LazyFSStream:
    """On-demand LZ4/uncompressed UnityFS block reader with small LRU cache."""

    __slots__ = (
        "src", "data_start", "blocks_info", "cache_limit", "_cache",
        "u_starts", "c_starts", "total_size", "_lz4_dec", "_lzma_dec",
        "_last_start", "_last_end", "_last_blk",
    )

    def __init__(self, src_reader, data_start: int, blocks_info: list, lz4_dec, lzma_dec, cache_limit: int = 128):
        self.src = src_reader
        self.data_start = data_start
        self.blocks_info = blocks_info
        self.cache_limit = cache_limit
        self._cache: OrderedDict[int, bytes] = OrderedDict()
        self._lz4_dec = lz4_dec
        self._lzma_dec = lzma_dec
        self._last_start = -1
        self._last_end = -1
        self._last_blk = b""
        u_starts = []
        c_starts = []
        u_off = 0
        c_off = data_start
        for b in blocks_info:
            u_starts.append(u_off)
            c_starts.append(c_off)
            u_off += b.uncompressedSize
            c_off += b.compressedSize
        self.u_starts = u_starts
        self.c_starts = c_starts
        self.total_size = u_off

    def _get_block(self, bi: int) -> bytes:
        blk = self._cache.get(bi)
        if blk is not None:
            self._cache.move_to_end(bi)
            return blk
        binfo = self.blocks_info[bi]
        self.src.Position = self.c_starts[bi]
        comp_bytes = self.src.read_bytes(binfo.compressedSize)
        ctype = binfo.flags & 0x3F
        if ctype == 0:
            blk = comp_bytes
        elif ctype in (2, 3):
            blk = self._lz4_dec(comp_bytes, binfo.uncompressedSize)
        else:
            blk = self._lzma_dec(comp_bytes)
        self._cache[bi] = blk
        if len(self._cache) > self.cache_limit:
            self._cache.popitem(last=False)
        return blk

    def read_at(self, offset: int, size: int) -> bytes:
        if size <= 0 or offset >= self.total_size:
            return b""
        end = offset + size
        if end > self.total_size:
            end = self.total_size
        if self._last_start <= offset and end <= self._last_end:
            lo = offset - self._last_start
            return self._last_blk[lo : lo + (end - offset)]
        bi = bisect.bisect_right(self.u_starts, offset) - 1
        b_start = self.u_starts[bi]
        blk = self._get_block(bi)
        self._last_start = b_start
        self._last_end = b_start + len(blk)
        self._last_blk = blk
        local_off = offset - b_start
        avail = len(blk) - local_off
        need = end - offset
        if avail >= need:
            return blk[local_off : local_off + need]
        parts = [blk[local_off:]]
        pos = offset + avail
        bi += 1
        while pos < end and bi < len(self.blocks_info):
            blk = self._get_block(bi)
            take = min(len(blk), end - pos)
            parts.append(blk[:take])
            pos += take
            bi += 1
        return b"".join(parts)


class _LazySliceIO:
    __slots__ = ("fs", "base", "length", "pos")

    def __init__(self, fs: _LazyFSStream, base_offset: int, length: int):
        self.fs = fs
        self.base = base_offset
        self.length = length
        self.pos = 0

    def read(self, size: int = -1) -> bytes:
        if size is None or size < 0:
            size = self.length - self.pos
        if size <= 0 or self.pos >= self.length:
            return b""
        size = min(size, self.length - self.pos)
        data = self.fs.read_at(self.base + self.pos, size)
        self.pos += len(data)
        return data

    def seek(self, offset: int, whence: int = 0) -> int:
        if whence == 0:
            self.pos = offset
        elif whence == 1:
            self.pos += offset
        elif whence == 2:
            self.pos = self.length + offset
        if self.pos < 0:
            self.pos = 0
        return self.pos

    def tell(self) -> int:
        return self.pos

    def close(self):
        pass


class _LazyBlocksMarker:
    __slots__ = ("fs", "BaseOffset")

    def __init__(self, fs: _LazyFSStream, base_offset: int):
        self.fs = fs
        self.BaseOffset = base_offset


class _LazyObjectDict(dict):
    """Dict of path_id -> ObjectReader that instantiates ObjectReaders on demand."""

    __slots__ = ("_sf", "_raw", "_types", "_clz_cache", "_obj_cls", "_materialized")

    def __init__(self, sf, raw_map: dict, types_list: list, clz_enum, obj_cls):
        super().__init__()
        self._sf = sf
        self._raw = raw_map
        self._types = types_list
        self._clz_cache = [clz_enum(t.class_id) for t in types_list]
        self._obj_cls = obj_cls
        self._materialized = False

    def _make_obj(self, pid: int):
        rec = self._raw.get(pid)
        if rec is None:
            return None
        bstart, bsize, tid = rec
        typ = self._types[tid]
        obj = self._obj_cls(
            self._sf,
            self._sf.reader,
            pid,
            tid,
            typ,
            typ.class_id,
            self._clz_cache[tid],
            bstart,
            bsize,
            None,
            None,
        )
        dict.__setitem__(self, pid, obj)
        return obj

    def _materialize_all(self):
        if not self._materialized:
            self._materialized = True
            for pid in self._raw:
                if not dict.__contains__(self, pid):
                    self._make_obj(pid)

    def __getitem__(self, pid):
        if dict.__contains__(self, pid):
            return dict.__getitem__(self, pid)
        obj = self._make_obj(pid)
        if obj is None:
            raise KeyError(pid)
        return obj

    def get(self, pid, default=None):
        if dict.__contains__(self, pid):
            return dict.__getitem__(self, pid)
        obj = self._make_obj(pid)
        return default if obj is None else obj

    def __contains__(self, pid):
        return pid in self._raw or dict.__contains__(self, pid)

    def __len__(self):
        return len(self._raw)

    def __iter__(self):
        return iter(self._raw)

    def keys(self):
        return self._raw.keys()

    def values(self):
        self._materialize_all()
        return dict.values(self)

    def items(self):
        self._materialize_all()
        return dict.items(self)

    def iter_by_class_id(self, class_id: int):
        want_tids = {i for i, t in enumerate(self._types) if t.class_id == class_id}
        if not want_tids:
            return
        for pid, rec in self._raw.items():
            if rec[2] in want_tids:
                yield self[pid]


def _install_unitypy_fast_patches():
    """Patch UnityPy for on-demand UnityFS LZ4 block decompression & lazy SerializedFile object tables."""
    global _UNITYPY_PATCHED
    if _UNITYPY_PATCHED:
        return
    try:
        import lz4.block as _lz4_block
        import UnityPy.files.BundleFile
        import UnityPy.files.File
        import UnityPy.files.SerializedFile
        from UnityPy.enums import ArchiveFlags, ArchiveFlagsOld, ClassIDType
        from UnityPy.files.ObjectReader import ObjectReader
        from UnityPy.helpers import CompressionHelper, ImportHelper
        from UnityPy.helpers.ContainerHelper import ContainerHelper
        from UnityPy.helpers.Tpk import get_common_strings
        from UnityPy.streams import EndianBinaryReader

        BF_mod = sys.modules["UnityPy.files.BundleFile"]
        File_mod = sys.modules["UnityPy.files.File"]
        SF_mod = sys.modules["UnityPy.files.SerializedFile"]

        _orig_read_fs = BF_mod.BundleFile.read_fs
        _orig_read_files = File_mod.File.read_files
        _orig_sf_init = SF_mod.SerializedFile.__init__

        def _fast_read_fs(self, reader):
            saved_pos = reader.Position
            _size = reader.read_long()
            compressedSize = reader.read_u_int()
            uncompressedSize = reader.read_u_int()
            dataflagsValue = reader.read_u_int()
            if self.signature != "UnityFS":
                reader.read_byte()
            version = self.parse_version()
            if (
                version < (2020,)
                or (version[0] == 2020 and version < (2020, 3, 34))
                or (version[0] == 2021 and version < (2021, 3, 2))
                or (version[0] == 2022 and version < (2022, 1, 1))
            ):
                self.dataflags = ArchiveFlagsOld(dataflagsValue)
            else:
                self.dataflags = ArchiveFlags(dataflagsValue)
            if self.dataflags & self.dataflags.UsesAssetBundleEncryption:
                reader.Position = saved_pos
                return _orig_read_fs(self, reader)
            if self.version >= 7 or (version[0] == 2019 and version >= (2019, 4, 15)):
                reader.align_stream(16)
                self._uses_block_alignment = True
            start = reader.Position
            if self.dataflags & ArchiveFlags.BlocksInfoAtTheEnd:
                reader.Position = reader.Length - compressedSize
                blocksInfoBytes = reader.read_bytes(compressedSize)
                reader.Position = start
            else:
                blocksInfoBytes = reader.read_bytes(compressedSize)
            blocksInfoBytes = self.decompress_data(blocksInfoBytes, uncompressedSize, self.dataflags)
            blocksInfoReader = EndianBinaryReader(blocksInfoBytes, offset=start)
            blocksInfoReader.read_bytes(16)  # uncompressedDataHash
            blocksInfoCount = blocksInfoReader.read_int()
            m_BlocksInfo = [
                BF_mod.BlockInfo(
                    blocksInfoReader.read_u_int(),
                    blocksInfoReader.read_u_int(),
                    blocksInfoReader.read_u_short(),
                )
                for _ in range(blocksInfoCount)
            ]
            nodesCount = blocksInfoReader.read_int()
            m_DirectoryInfo = [
                BF_mod.DirectoryInfoFS(
                    blocksInfoReader.read_long(),
                    blocksInfoReader.read_long(),
                    blocksInfoReader.read_u_int(),
                    blocksInfoReader.read_string_to_null(),
                )
                for _ in range(nodesCount)
            ]
            if m_BlocksInfo:
                self._block_info_flags = m_BlocksInfo[0].flags
            if isinstance(self.dataflags, ArchiveFlags) and self.dataflags & ArchiveFlags.BlockInfoNeedPaddingAtStart:
                reader.align_stream(16)

            total_uncomp = sum(b.uncompressedSize for b in m_BlocksInfo)
            all_fast_comp = all((b.flags & 0x3F) in (0, 2, 3) for b in m_BlocksInfo)
            if all_fast_comp and total_uncomp >= 512 * 1024 and len(m_BlocksInfo) >= 4:
                fs = _LazyFSStream(
                    reader,
                    reader.Position,
                    m_BlocksInfo,
                    _lz4_block.decompress,
                    CompressionHelper.decompress_lzma,
                )
                return m_DirectoryInfo, _LazyBlocksMarker(fs, blocksInfoReader.real_offset())

            blocksReader = EndianBinaryReader(
                b"".join(
                    self.decompress_data(
                        reader.read_bytes(b.compressedSize),
                        b.uncompressedSize,
                        b.flags,
                        i,
                    )
                    for i, b in enumerate(m_BlocksInfo)
                ),
                offset=(blocksInfoReader.real_offset()),
            )
            return m_DirectoryInfo, blocksReader

        def _fast_read_files(self, reader, files):
            if isinstance(reader, _LazyBlocksMarker):
                for node in files:
                    name = node.path
                    slice_io = _LazySliceIO(reader.fs, node.offset, node.size)
                    node_reader = EndianBinaryReader(slice_io, offset=0)
                    f = ImportHelper.parse_file(node_reader, self, name, is_dependency=self.is_dependency)
                    if isinstance(f, (EndianBinaryReader, SF_mod.SerializedFile)):
                        if self.environment:
                            self.environment.register_cab(name, f)
                    f.flags = getattr(node, "flags", 0)
                    self.files[name] = f
                return
            return _orig_read_files(self, reader, files)

        def _fast_sf_init(self, reader, parent=None, name=None, **kwargs):
            pos0 = reader.Position
            end0 = reader.endian
            reader.endian = ">"
            _hdr_meta, _hdr_fsize, hdr_ver, _hdr_doff = reader.read_u_int_array(4)
            reader.Position = pos0
            reader.endian = end0
            if not (17 <= hdr_ver <= 21):
                return _orig_sf_init(self, reader, parent=parent, name=name, **kwargs)

            File_mod.File.__init__(self, parent=parent, name=name, **kwargs)
            self.reader = reader
            self.unity_version = "2.5.0f5"
            self.target_platform = SF_mod.BuildTarget.UnknownPlatform
            self._enable_type_tree = True
            self.types = []
            self.script_types = []
            self.externals = []
            self._cache = {}
            self.unknown = 0
            header = SF_mod.SerializedFileHeader(reader)
            self.header = header
            header.endian = ">" if reader.read_boolean() else "<"
            header.reserved = reader.read_bytes(3)
            reader.endian = header.endian
            self.set_version(reader.read_string_to_null())
            self._m_target_platform = reader.read_int()
            self.target_platform = SF_mod.BuildTarget(self._m_target_platform)
            self._enable_type_tree = reader.read_boolean()
            type_count = reader.read_int()
            self.types = [SF_mod.SerializedType(reader, self, False) for _ in range(type_count)]
            self.big_id_enabled = 0

            object_count = reader.read_int()
            reader.align_stream()
            raw_bytes = reader.read_bytes(object_count * 20)
            doff = header.data_offset
            raw_map = {}
            ab_tids = {i for i, t in enumerate(self.types) if t.class_id == 142}
            ab_pid = None
            for pid, bstart, bsize, tid in struct.iter_unpack(f"{header.endian}qIIi", raw_bytes):
                raw_map[pid] = (bstart + doff, bsize, tid)
                if ab_pid is None and tid in ab_tids:
                    ab_pid = pid
            self.objects = _LazyObjectDict(self, raw_map, self.types, ClassIDType, ObjectReader)

            script_count = reader.read_int()
            self.script_types = [SF_mod.LocalSerializedObjectIdentifier(header, reader) for _ in range(script_count)]
            externals_count = reader.read_int()
            self.externals = [SF_mod.FileIdentifier(header, reader) for _ in range(externals_count)]
            if header.version >= 20:
                ref_type_count = reader.read_int()
                self.ref_types = [SF_mod.SerializedType(reader, self, True) for _ in range(ref_type_count)]
            if SF_mod.config.SERIALIZED_FILE_PARSE_TYPETREE is False:
                self._enable_type_tree = False
            self.userInformation = reader.read_string_to_null()

            if ab_pid is not None:
                self.assetbundle = self.objects[ab_pid].parse_as_object()
                self._container = ContainerHelper(self.assetbundle)
            else:
                self.assetbundle = None
                self._container = ContainerHelper([])

        BF_mod.BundleFile.read_fs = _fast_read_fs
        File_mod.File.read_files = _fast_read_files
        SF_mod.SerializedFile.__init__ = _fast_sf_init
        # Pre-warm TPK common strings once so first bundle parse never stalls
        get_common_strings()
        _UNITYPY_PATCHED = True
    except Exception:
        pass


def _ensure_unitypy():
    global UnityPy, MeshHandler
    if UnityPy is not None:
        return UnityPy
    with _UNITYPY_LOCK:
        if UnityPy is None:
            import UnityPy as _up
            from UnityPy.helpers.MeshHelper import MeshHandler as _mh
            UnityPy = _up
            MeshHandler = _mh
            _install_unitypy_fast_patches()
    return UnityPy


_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_BASE_FEMALE_CACHE: Optional[Dict[str, Any]] = None
_ANIM_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_ANIM_TRANSLATED_CACHE: Optional[Tuple[Any, Dict[str, Any]]] = None
_BONE_HASH_CACHE: Optional[Dict[int, str]] = None
_MOD_CATALOG_CACHE: Optional[Dict[str, Any]] = None
_MODS_DIR_MTIME_NS: Optional[int] = None
_UNCENSOR_LIST_CACHE: Optional[Tuple[int, List[Dict[str, str]]]] = None
_FALLBACK_PART_INDEX: Optional[Dict[Tuple[int, int], Tuple[str, Dict[str, Any]]]] = None
_FALLBACK_TEX_CACHE: Dict[Tuple[int, int, str], Optional[Tuple[str, Dict[str, Any]]]] = {}
_FALLBACK_CATALOG_ID: int = 0
_PART_RESULT_CACHE: Dict[Tuple[str, int], Dict[str, Any]] = {}
_TEX_ITEM_CACHE: Dict[Tuple[int, int, str, str], Optional[str]] = {}
_CACHE_LOCK = threading.Lock()
_TEX_SAVE_LOCK = threading.Lock()
_TEX_INFLIGHT: Dict[str, threading.Event] = {}
_ZIP_NAMELIST_CACHE: Dict[str, set] = {}
_ZIP_LOCK = threading.Lock()
_MM_BASE_BYTES: Optional[bytes] = None
_MM_BASE_PATH_STR: Optional[str] = None
_EXECUTOR: Optional[ThreadPoolExecutor] = None
_EXECUTOR_LOCK = threading.Lock()
_IS_SERVER_PROCESS = False
_SUB_WORKERS: List[Dict[str, Any]] = []
_SUB_WORKERS_LOCK = threading.Lock()
_SUB_WORKERS_STARTED = False
_BUNDLE_WORKER_AFFINITY: Dict[Tuple[str, str], int] = {}
# Per-thread UnityPy environments because UnityPy's EndianBinaryReader cursor is not thread-safe.
_THREAD_ENV_LOCAL = threading.local()
VANILLA_HIDE_SHORTS_BOT_IDS = {1, 2, 3, 9, 16, 22, 25, 28, 29, 30, 32, 34, 35}
_USED_MATERIAL_TEX_KEYS = frozenset({
    "_MainTex",
    "_ColorMask",
    "_DetailMask",
    "_NormalMap",
    "_BumpMap",
    "_AlphaMask",
    "_AnotherRamp",
    "_MetallicGlossMap",
    "_LineMask",
    "_EmissionMap",
    "_HairGloss",
    "_Matcap",
    "_GlassRamp",
})
_STRUCT_VERT_72 = struct.Struct("<10f4I4f")
_STRUCT_VERT_80 = struct.Struct("<12f4I4f")


def _get_executor() -> ThreadPoolExecutor:
    global _EXECUTOR
    if _EXECUTOR is None:
        with _EXECUTOR_LOCK:
            if _EXECUTOR is None:
                _EXECUTOR = ThreadPoolExecutor(max_workers=4)
    return _EXECUTOR


def _iter_env_objects_by_class(env, class_id: int, type_name: str):
    """Iterate objects of a single Unity ClassID without materializing all ObjectReaders in lazy bundles."""
    for f in env.files.values():
        sfs = f.files.values() if hasattr(f, "files") else (f,)
        for sf in sfs:
            objs = getattr(sf, "objects", None)
            if not objs:
                continue
            if isinstance(objs, _LazyObjectDict):
                yield from objs.iter_by_class_id(class_id)
            else:
                for o in objs.values():
                    if o.type.name == type_name:
                        yield o


def _get_env_index(env) -> Dict[str, Any]:
    idx = getattr(env, "_kk_env_index", None)
    if idx is not None:
        return idx
    c_go: Dict[str, Any] = {}
    c_tex: Dict[str, Any] = {}
    try:
        for f in env.files.values():
            sfs = f.files.values() if hasattr(f, "files") else (f,)
            for sf in sfs:
                ab = getattr(sf, "assetbundle", None)
                if ab is None:
                    objs = getattr(sf, "objects", None)
                    if not objs:
                        continue
                    ab_reader = objs.get(1)
                    if ab_reader is None or ab_reader.type.name != "AssetBundle":
                        ab_reader = None
                        if isinstance(objs, _LazyObjectDict):
                            for o in objs.iter_by_class_id(142):
                                ab_reader = o
                                break
                        else:
                            for o in objs.values():
                                if o.type.name == "AssetBundle":
                                    ab_reader = o
                                    break
                    if ab_reader is None:
                        continue
                    ab = ab_reader.read()
                for k, info in getattr(ab, "m_Container", ()):
                    pptr = getattr(info, "asset", None)
                    if pptr is None:
                        continue
                    tn = pptr.type.name
                    if tn == "GameObject":
                        stem = k.rsplit("/", 1)[-1]
                        if "." in stem:
                            stem = stem.rsplit(".", 1)[0]
                        sl = stem.lower()
                        if sl not in c_go:
                            c_go[sl] = pptr
                    elif tn == "Texture2D":
                        stem = k.rsplit("/", 1)[-1]
                        if "." in stem:
                            stem = stem.rsplit(".", 1)[0]
                        sl = stem.lower()
                        if sl not in c_tex:
                            c_tex[sl] = pptr
    except Exception:
        pass
    idx = {
        "c_go": c_go,
        "c_tex": c_tex,
        "go_exact": None,
        "go_lower": None,
        "tex_exact": None,
        "tex_lower": None,
        "anim_clips": None,
    }
    try:
        setattr(env, "_kk_env_index", idx)
    except Exception:
        pass
    return idx


def _find_go_in_env(env, target_name: str):
    idx = _get_env_index(env)
    tl = target_name.lower()
    pptr = idx["c_go"].get(tl)
    if pptr is not None:
        try:
            d = pptr.read()
            if getattr(d, "m_Name", "").lower() == tl:
                return d
        except Exception:
            pass
    if idx["go_exact"] is None:
        ge: Dict[str, Any] = {}
        gl: Dict[str, Any] = {}
        for obj in _iter_env_objects_by_class(env, 1, "GameObject"):
            try:
                nm = obj.peek_name()
                if nm:
                    if nm not in ge:
                        ge[nm] = obj
                    nml = nm.lower()
                    if nml not in gl:
                        gl[nml] = obj
            except Exception:
                pass
        idx["go_exact"] = ge
        idx["go_lower"] = gl
    hit = idx["go_exact"].get(target_name) or idx["go_lower"].get(tl)
    if hit is not None:
        try:
            return hit.read()
        except Exception:
            pass
    return None


def _find_cached_tex(tex_dir: Path, tname: str, force_png: bool = False) -> Optional[str]:
    if not force_png:
        kp = str(tex_dir / f"{tname}.ktex")
        if os.path.exists(kp):
            return kp
    pp = str(tex_dir / f"{tname}.png")
    if os.path.exists(pp):
        return pp
    return None


def _save_ktex_atomic(out_path: Path, fmt_code: int, flags: int, width: int, height: int, payload: bytes) -> Optional[str]:
    out_str = str(out_path)
    if os.path.exists(out_str):
        return out_str
    ev = None
    is_owner = False
    with _TEX_SAVE_LOCK:
        if os.path.exists(out_str):
            return out_str
        ev = _TEX_INFLIGHT.get(out_str)
        if ev is None:
            ev = threading.Event()
            _TEX_INFLIGHT[out_str] = ev
            is_owner = True
    if not is_owner:
        ev.wait(timeout=30.0)
        return out_str if os.path.exists(out_str) else None
    try:
        if os.path.exists(out_str):
            return out_str
        out_path.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = out_path.with_name(f"{out_path.stem}.{os.getpid()}.{threading.get_ident()}.tmp.ktex")
        hdr = _KTEX_HDR_STRUCT.pack(b"KTEX", 1, fmt_code, flags, width, height)
        with open(tmp_path, "wb") as f:
            f.write(hdr)
            f.write(payload)
        try:
            os.replace(str(tmp_path), out_str)
        except OSError:
            if tmp_path.exists():
                tmp_path.unlink(missing_ok=True)
        return out_str if os.path.exists(out_str) else None
    except Exception:
        return None
    finally:
        with _TEX_SAVE_LOCK:
            _TEX_INFLIGHT.pop(out_str, None)
        ev.set()


def _save_texture_ktex(tex, ktex_path: Path) -> Optional[str]:
    """Save a Unity Texture2D directly to GPU-ready .ktex (BC1/BC3/raw) with zero PIL PNG overhead."""
    if tex is None:
        return None
    ktex_str = str(ktex_path)
    if os.path.exists(ktex_str):
        return ktex_str
    try:
        w = int(getattr(tex, "m_Width", 0) or 0)
        h = int(getattr(tex, "m_Height", 0) or 0)
        if w <= 0 or h <= 0:
            return None
        tf = int(getattr(tex, "m_TextureFormat", 0) or 0)
        platform = int(getattr(getattr(tex, "object_reader", None), "platform", 0) or 0)
        # Skip Switch (38) & Xbox360 (11) swizzled formats — let UnityPy handle them
        if platform not in (11, 38):
            raw = tex.get_image_data()
            if raw:
                if tf == 10 and w >= 4 and h >= 4 and (w & 3) == 0 and (h & 3) == 0:
                    need = (w >> 2) * (h >> 2) * 8
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 1, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 12 and w >= 4 and h >= 4 and (w & 3) == 0 and (h & 3) == 0:
                    need = (w >> 2) * (h >> 2) * 16
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 3, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 4:  # RGBA32
                    need = w * h * 4
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 4, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 3:  # RGB24
                    need = w * h * 3
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 5, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 5:  # ARGB32
                    need = w * h * 4
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 6, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 14:  # BGRA32
                    need = w * h * 4
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 7, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 1:  # Alpha8
                    need = w * h
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 8, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf == 63:  # R8
                    need = w * h
                    if len(raw) >= need:
                        return _save_ktex_atomic(ktex_path, 9, _KTEX_FLAG_BOTTOM_UP, w, h, raw[:need])
                elif tf in (28, 29) and w >= 4 and h >= 4 and (w & 3) == 0 and (h & 3) == 0:
                    # DXT1Crunched / DXT5Crunched -> unpack raw BC1/BC3 directly!
                    try:
                        import texture2ddecoder
                        ver = getattr(getattr(tex, "object_reader", None), "version", (0, 0, 0, 0))
                        if ver[0] > 2017 or (ver[0] == 2017 and ver[1] >= 3):
                            unpacked = texture2ddecoder.unpack_unity_crunch(bytes(raw))
                        else:
                            unpacked = texture2ddecoder.unpack_crunch(bytes(raw))
                        fmt_c = 1 if tf == 28 else 3
                        need = (w >> 2) * (h >> 2) * (8 if tf == 28 else 16)
                        if len(unpacked) >= need:
                            return _save_ktex_atomic(ktex_path, fmt_c, _KTEX_FLAG_BOTTOM_UP, w, h, unpacked[:need])
                    except Exception:
                        pass
        # Fallback for exotic formats (BC7, ASTC, ETC2, odd DXT dimensions): decode via UnityPy, store raw RGBA8 .ktex (top-down)
        im = tex.image
        if im is not None:
            if im.mode != "RGBA":
                im = im.convert("RGBA")
            return _save_ktex_atomic(ktex_path, 4, 0, im.width, im.height, im.tobytes())
    except Exception:
        pass
    return None


def _save_pil_atomic(img, out_path: Path) -> Optional[str]:
    if img is None:
        return None
    out_str = str(out_path)
    if os.path.exists(out_str):
        return out_str
    ev = None
    is_owner = False
    with _TEX_SAVE_LOCK:
        if os.path.exists(out_str):
            return out_str
        ev = _TEX_INFLIGHT.get(out_str)
        if ev is None:
            ev = threading.Event()
            _TEX_INFLIGHT[out_str] = ev
            is_owner = True
    if not is_owner:
        ev.wait(timeout=30.0)
        return out_str if os.path.exists(out_str) else None
    try:
        if os.path.exists(out_str):
            return out_str
        out_path.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = out_path.with_name(f"{out_path.stem}.{threading.get_ident()}.tmp.png")
        img.save(str(tmp_path), format="PNG", compress_level=1)
        try:
            os.replace(str(tmp_path), out_str)
        except OSError:
            if tmp_path.exists():
                tmp_path.unlink(missing_ok=True)
        return out_str if os.path.exists(out_str) else None
    except Exception:
        return None
    finally:
        with _TEX_SAVE_LOCK:
            _TEX_INFLIGHT.pop(out_str, None)
        ev.set()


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

    _ensure_unitypy()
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


def save_texture_png(tex_obj, out_path: Path, already_read: Any = None, force_png: bool = False) -> Optional[str]:
    if tex_obj is None and already_read is None:
        return None
    if not force_png:
        ktex_path = out_path.with_suffix(".ktex")
        if os.path.exists(str(ktex_path)):
            return str(ktex_path)
    if os.path.exists(str(out_path)):
        return str(out_path)
    try:
        tex = already_read if already_read is not None else tex_obj.read()
        if not force_png:
            saved = _save_texture_ktex(tex, out_path.with_suffix(".ktex"))
            if saved:
                return saved
        if os.path.exists(str(out_path)):
            return str(out_path)
        return _save_pil_atomic(tex.image, out_path)
    except Exception:
        pass
    return None


def find_texture_in_env(env, tex_name: str, tex_dir: Path, force_png: bool = False) -> Optional[str]:
    if not tex_name or tex_name == "0":
        return None
    hit_cached = _find_cached_tex(tex_dir, tex_name, force_png=force_png)
    if hit_cached:
        return hit_cached
    out_path = tex_dir / f"{tex_name}.png"
    idx = _get_env_index(env)
    tex_lower = tex_name.lower()
    pick_reader = idx["c_tex"].get(tex_lower)
    pick = None
    if pick_reader is not None:
        try:
            cand = pick_reader.read()
            if getattr(cand, "m_Name", "").lower() == tex_lower:
                pick = cand
        except Exception:
            pick = None
    if pick is None:
        if idx["tex_exact"] is None:
            te: Dict[str, Any] = {}
            tl: Dict[str, Any] = {}
            for obj in _iter_env_objects_by_class(env, 28, "Texture2D"):
                try:
                    nm = obj.peek_name()
                    if nm:
                        if nm not in te:
                            te[nm] = obj
                        nml = nm.lower()
                        if nml not in tl:
                            tl[nml] = obj
                except Exception:
                    pass
            idx["tex_exact"] = te
            idx["tex_lower"] = tl
        hit = idx["tex_exact"].get(tex_name) or idx["tex_lower"].get(tex_lower)
        if hit is not None:
            try:
                pick = hit.read()
            except Exception:
                pick = None
    if pick is not None:
        try:
            if not force_png:
                saved = _save_texture_ktex(pick, tex_dir / f"{tex_name}.ktex")
                if saved:
                    return saved
            return _save_pil_atomic(pick.image, out_path)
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


def _read_material_props(
    mp,
    tex_dir: Path,
    skip_slots: Optional[set] = None,
) -> Tuple[Dict[str, Optional[str]], Dict[str, Any]]:
    tex_map: Dict[str, Optional[str]] = {}
    mat_props: Dict[str, Any] = {"name": ""}
    if not mp:
        return tex_map, mat_props
    try:
        md = mp.read()
        mat_name = md.m_Name
        mat_props["name"] = mat_name
        mat_props["render_queue"] = int(getattr(md, "m_CustomRenderQueue", -1))
        sh_name = _read_shader_name(md)
        if sh_name:
            mat_props["shader"] = sh_name
        mat_lo = mat_name.lower() if mat_name else ""
        is_emblem_mat = "emblem" in mat_lo or "enblem" in mat_lo
        eff_skip = None if is_emblem_mat else skip_slots
        for k, v in md.m_SavedProperties.m_TexEnvs:
            if k == "_HairGloss":
                mat_props["_HairGloss_ST"] = [
                    float(v.m_Scale.x),
                    float(v.m_Scale.y),
                    float(v.m_Offset.x),
                    float(v.m_Offset.y),
                ]
            if k not in _USED_MATERIAL_TEX_KEYS:
                continue
            if eff_skip and k in eff_skip:
                continue
            t_pptr = v.m_Texture
            if t_pptr and getattr(t_pptr, "path_id", 0):
                try:
                    t_name = None
                    try:
                        t_obj_reader = t_pptr.deref()
                        if t_obj_reader is not None:
                            t_name = t_obj_reader.peek_name()
                    except Exception:
                        t_name = None
                    if t_name:
                        cached_p = _find_cached_tex(tex_dir, t_name)
                        if cached_p:
                            tex_map[k] = cached_p
                            continue
                    t_obj = t_pptr.read()
                    saved = save_texture_png(t_pptr, tex_dir / f"{t_obj.m_Name}.png", already_read=t_obj)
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
    _ensure_unitypy()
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
    verts = mh.m_Vertices
    normals = mh.m_Normals if (mh.m_Normals and len(mh.m_Normals) == vcount) else [(0.0, 1.0, 0.0)] * vcount
    uvs = mh.m_UV0 if (mh.m_UV0 and len(mh.m_UV0) == vcount) else [(0.0, 0.0)] * vcount
    # cf_O_face uses UV3 (channel 6) for _overtex3 eyeshadow and UV1 (channel 4) for _overtex1 lip; hair/others use UV1 (channel 4) for _HairGloss
    has_face_uv1 = node_name == "cf_O_face"
    mh_uv1 = mh.m_UV1 if (getattr(mh, "m_UV1", None) and len(mh.m_UV1) == vcount) else None
    mh_uv3 = mh.m_UV3 if (getattr(mh, "m_UV3", None) and len(mh.m_UV3) == vcount) else None
    if has_face_uv1:
        uvs2 = mh_uv3 if mh_uv3 is not None else (get_mesh_uv_channel(mesh_obj, 6) or uvs)
        uvs1 = mh_uv1 if mh_uv1 is not None else (get_mesh_uv_channel(mesh_obj, 4) or [(0.0, 0.0)] * vcount)
    else:
        uvs2 = mh_uv1 if mh_uv1 is not None else uvs
        uvs1 = None
    stride = 80 if has_face_uv1 else 72
    b_idx = mh.m_BoneIndices if mh.m_BoneIndices and len(mh.m_BoneIndices) == vcount else None
    b_wgt = mh.m_BoneWeights if mh.m_BoneWeights and len(mh.m_BoneWeights) == vcount else None

    chunk = bytearray(vcount * stride)
    if has_face_uv1:
        pack_into = _STRUCT_VERT_80.pack_into
        for i in range(vcount):
            vx, vy, vz = verts[i][:3]
            nx, ny, nz = normals[i][:3]
            u, v = uvs[i][:2]
            u2, v2 = uvs2[i][:2]
            u1, v1 = uvs1[i][:2]
            if b_idx is not None:
                bi = b_idx[i]
                lb = len(bi)
                b0 = int(bi[0]) if lb > 0 else 0
                b1 = int(bi[1]) if lb > 1 else 0
                b2 = int(bi[2]) if lb > 2 else 0
                b3 = int(bi[3]) if lb > 3 else 0
            else:
                b0 = b1 = b2 = b3 = 0
            if b_wgt is not None:
                bw = b_wgt[i]
                lw = len(bw)
                w0 = float(bw[0]) if lw > 0 else 0.0
                w1 = float(bw[1]) if lw > 1 else 0.0
                w2 = float(bw[2]) if lw > 2 else 0.0
                w3 = float(bw[3]) if lw > 3 else 0.0
            else:
                w0, w1, w2, w3 = 1.0, 0.0, 0.0, 0.0
            pack_into(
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
        pack_into = _STRUCT_VERT_72.pack_into
        for i in range(vcount):
            vx, vy, vz = verts[i][:3]
            nx, ny, nz = normals[i][:3]
            u, v = uvs[i][:2]
            u2, v2 = uvs2[i][:2]
            if b_idx is not None:
                bi = b_idx[i]
                lb = len(bi)
                b0 = int(bi[0]) if lb > 0 else 0
                b1 = int(bi[1]) if lb > 1 else 0
                b2 = int(bi[2]) if lb > 2 else 0
                b3 = int(bi[3]) if lb > 3 else 0
            else:
                b0 = b1 = b2 = b3 = 0
            if b_wgt is not None:
                bw = b_wgt[i]
                lw = len(bw)
                w0 = float(bw[0]) if lw > 0 else 0.0
                w1 = float(bw[1]) if lw > 1 else 0.0
                w2 = float(bw[2]) if lw > 2 else 0.0
                w3 = float(bw[3]) if lw > 3 else 0.0
            else:
                w0, w1, w2, w3 = 1.0, 0.0, 0.0, 0.0
            pack_into(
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
            pack_bs = struct.Struct("<I6f").pack_into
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
                bs_offset = bin_file.tell()
                bs_buf = bytearray(count * 28)
                for di in range(count):
                    sv = shapes.vertices[start + di]
                    pack_bs(
                        bs_buf,
                        di * 28,
                        int(sv.index),
                        float(sv.vertex.x), float(sv.vertex.y), float(sv.vertex.z),
                        float(sv.normal.x), float(sv.normal.y), float(sv.normal.z),
                    )
                bin_file.write(bs_buf)
                blendshapes.append({"name": sname, "bin_offset": bs_offset, "bin_count": count})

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


def collect_transform_tree_with_mbs(
    root_go,
    rend_nodes_out: Optional[List[Tuple[Any, Any, str, Any, Any]]] = None,
) -> Tuple[List[Dict[str, Any]], Dict[int, int], Dict[int, str], List[Tuple[Any, Any]]]:
    """Single-pass Transform hierarchy walk from root_go.
    Returns (bones, transform PathID -> bone index, transform PathID -> GO name, list of (go, MonoBehaviour PPtr)).
    Optionally populates `rend_nodes_out` with (go, transform, parent_name, renderer_pptr, mesh_filter_pptr)
    so mesh extraction avoids walking the 560-bone hierarchy a second time.
    """
    bones: List[Dict[str, Any]] = []
    pid_to_idx: Dict[int, int] = {}
    tr_to_name: Dict[int, str] = {}
    mb_comps: List[Tuple[Any, Any]] = []

    def walk(go, parent_idx: int, parent_name: str, known_t=None):
        t = known_t
        rend_pptr = None
        mf_pptr = None
        for comp in getattr(go, "m_Component", []):
            cname = comp.component.type.name
            if cname == "Transform":
                if t is None:
                    t = comp.component.read()
            elif cname == "MonoBehaviour":
                mb_comps.append((go, comp.component))
            elif rend_nodes_out is not None:
                if cname in ("SkinnedMeshRenderer", "MeshRenderer"):
                    rend_pptr = comp.component
                elif cname == "MeshFilter":
                    mf_pptr = comp.component
        if t is None:
            return
        idx = len(bones)
        t_pid = t.object_reader.path_id
        go_name = go.m_Name
        pid_to_idx[t_pid] = idx
        tr_to_name[t_pid] = go_name
        bones.append({
            "name": go_name,
            "parent": parent_idx,
            "pos": normalize_vec3(t.m_LocalPosition),
            "rot": normalize_quat(t.m_LocalRotation),
            "scale": normalize_vec3(t.m_LocalScale),
        })
        if rend_nodes_out is not None and rend_pptr is not None:
            rend_nodes_out.append((go, t, parent_name, rend_pptr, mf_pptr))
        for ch in t.m_Children:
            try:
                ch_t = ch.read()
                ch_go = ch_t.m_GameObject.read()
                walk(ch_go, idx, go_name, known_t=ch_t)
            except Exception:
                pass

    walk(root_go, -1, "")
    return bones, pid_to_idx, tr_to_name, mb_comps


def collect_transform_tree(root_go) -> Tuple[List[Dict[str, Any]], Dict[int, int]]:
    """Walk Transform hierarchy from root_go and build (bones, transform PathID -> bone index)."""
    bones, pid_to_idx, _, _ = collect_transform_tree_with_mbs(root_go)
    return bones, pid_to_idx


def _extract_curve_keys(curve_dict: Any) -> List[List[float]]:
    if not isinstance(curve_dict, dict):
        return []
    keys = curve_dict.get("m_Curve") or []
    return [[float(k.get("time", 0.0)), float(k.get("value", 1.0))] for k in keys if isinstance(k, dict)]


def extract_dynamic_bones_and_colliders(
    env,
    root_go,
    precollected: Optional[Tuple[Dict[int, str], List[Tuple[Any, Any]]]] = None,
) -> Tuple[List[Dict[str, Any]], List[Dict[str, Any]]]:
    """Extract Unity DynamicBone and DynamicBoneCollider MonoBehaviours attached under root_go."""
    if root_go is None:
        return [], []
    if precollected is not None:
        tr_to_name, mb_comps = precollected
    else:
        _, _, tr_to_name, mb_comps = collect_transform_tree_with_mbs(root_go)
    dynamic_bones: List[Dict[str, Any]] = []
    colliders: List[Dict[str, Any]] = []

    for go, comp_pptr in mb_comps:
        try:
            mb = comp_pptr.read_typetree()
        except Exception:
            continue
        if not isinstance(mb, dict):
            continue
        if mb.get("m_Enabled", 1) == 0:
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
                            parent_bone = tr_to_name.get(ct.m_Father.path_id) or ct.m_Father.read().m_GameObject.read().m_Name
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
    tr_to_name: Optional[Dict[int, str]] = None,
    rend_group: Optional[Dict[str, int]] = None,
    extra_tex_groups: Optional[Dict[int, Dict[str, Optional[str]]]] = None,
    precollected_renderers: Optional[List[Tuple[Any, Any, str, Any, Any]]] = None,
) -> List[Dict[str, Any]]:
    meshes_out: List[Dict[str, Any]] = []
    # Precompute which texture slots are overridden by ChaListData for each ChaClothesComponent group
    skip_by_grp: Dict[int, set] = {}
    if extra_tex_groups:
        g1 = {k for k, v in extra_tex_groups.get(1, {}).items() if v}
        skip_by_grp[1] = g1
        for g in (2, 3):
            skip_by_grp[g] = g1 | {k for k, v in extra_tex_groups.get(g, {}).items() if v}

    def _process_renderer(go, t, parent_name: str, renderer, mesh_filter):
        if renderer is None:
            return
        go_lower = go.m_Name.lower()
        is_lod_low = go_lower.endswith("_low") and "eyeline" not in go_lower
        if is_lod_low or (allowed_names is not None and go.m_Name not in allowed_names):
            return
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
        if m_obj is None:
            return
        bone_names: List[str] = []
        bone_indices: List[int] = []
        if hasattr(renderer, "m_Bones"):
            for bp in renderer.m_Bones:
                if bp:
                    bpid = bp.path_id
                    if tr_to_name is not None and bpid in tr_to_name:
                        bone_names.append(tr_to_name[bpid])
                        bone_indices.append(
                            int(pid_to_idx[bpid])
                            if (pid_to_idx is not None and bpid in pid_to_idx)
                            else -1
                        )
                    else:
                        try:
                            b_t = bp.read()
                            bone_names.append(b_t.m_GameObject.read().m_Name)
                            bone_indices.append(
                                int(pid_to_idx[bpid])
                                if (pid_to_idx is not None and bpid in pid_to_idx)
                                else -1
                            )
                        except Exception:
                            bone_names.append("")
                            bone_indices.append(-1)
                else:
                    bone_names.append("")
                    bone_indices.append(-1)

        is_emblem_go = "emblem" in go_lower or "enblem" in go_lower
        skip_slots = None
        if not is_emblem_go and skip_by_grp:
            grp = rend_group.get(go.m_Name, 1) if rend_group else 1
            skip_slots = skip_by_grp.get(grp)

        mat_entries: List[Tuple[Dict[str, Optional[str]], Dict[str, Any]]] = []
        for mp in getattr(renderer, "m_Materials", []):
            if not mp:
                continue
            mat_entries.append(_read_material_props(mp, tex_dir, skip_slots=skip_slots))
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

    if precollected_renderers is not None:
        for go, t, parent_name, rend_pptr, mf_pptr in precollected_renderers:
            try:
                renderer = rend_pptr.read() if rend_pptr is not None else None
                mesh_filter = mf_pptr.read() if mf_pptr is not None else None
                _process_renderer(go, t, parent_name, renderer, mesh_filter)
            except Exception:
                pass
        return meshes_out

    def walk(go, parent_name: str, known_t=None):
        t = known_t
        renderer = None
        mesh_filter = None
        for comp in go.m_Component:
            cname = comp.component.type.name
            if cname == "Transform":
                if t is None:
                    t = comp.component.read()
            elif cname in ("SkinnedMeshRenderer", "MeshRenderer"):
                renderer = comp.component.read()
            elif cname == "MeshFilter":
                mesh_filter = comp.component.read()

        if renderer is not None:
            _process_renderer(go, t, parent_name, renderer, mesh_filter)

        if t is not None:
            for ch in t.m_Children:
                try:
                    ch_t = ch.read()
                    ch_go = ch_t.m_GameObject.read()
                    walk(ch_go, go.m_Name, known_t=ch_t)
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

    _ensure_unitypy()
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
                "cf_O_canine",
                "o_tang",
                "cf_O_noseline",
            },
        )

    # Ensure key base textures & Koikatsu ramp textures exist (kept as PNG for base_female & LUT/ramp loaders)
    for tname in ("cf_body_00_t", "cf_body_00_mc", "cf_body_00_md", "cf_body_01_mp", "cf_face_00_mp", "Ramp_Bell"):
        find_texture_in_env(env_body, tname, tex_dir, force_png=True)
    for tname in ("cf_face_00_t", "cf_face_00_mc", "cf_face_00_md"):
        find_texture_in_env(env_head, tname, tex_dir, force_png=True)
    ramp_ab = abdata / "chara" / "mt_ramp_00.unity3d"
    if ramp_ab.exists():
        env_ramp = UnityPy.load(str(ramp_ab))
        for i in range(7):
            find_texture_in_env(env_ramp, f"gt_ramp_0{i}", tex_dir, force_png=True)

    sa2 = abdata.parent / "Koikatu_Data" / "sharedassets2.assets"
    if sa2.exists():
        try:
            find_texture_in_env(UnityPy.load(str(sa2)), "Lut_Amount", tex_dir, force_png=True)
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


def _scan_one_zipmod(
    zp: str,
) -> Optional[Tuple[str, str, Dict[str, str], Dict[str, Dict[str, Dict[str, str]]], Dict[str, Dict[str, Any]]]]:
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
            uncensors: Dict[str, Dict[str, Any]] = {}
            us_node = root.find("KK_UncensorSelector")
            if us_node is not None:
                for bnode in us_node.findall("body"):
                    sex = (bnode.findtext("sex") or "").strip().lower()
                    if sex not in ("female", "1"):
                        continue
                    uguid = (bnode.findtext("guid") or "").strip()
                    uname = (bnode.findtext("displayName") or uguid).strip()
                    oo = bnode.find("oo_base")
                    if not uguid or oo is None:
                        continue
                    ufile = (oo.findtext("file") or "").strip().replace("\\", "/")
                    if not ufile:
                        continue
                    uasset = (oo.findtext("asset") or "p_cf_body_00").strip()
                    umain = (oo.findtext("mainTex") or "cf_body_00_t").strip()
                    umask = (oo.findtext("colorMask") or "cf_body_00_mc").strip()
                    adds = [(e.text or "").strip() for e in oo.findall("additionalPart") if (e.text or "").strip()]
                    uncensors[uguid] = {
                        "guid": uguid,
                        "name": uname,
                        "zip": zp,
                        "file": ufile,
                        "asset": uasset,
                        "main_tex": umain,
                        "color_mask": umask,
                        "additional_parts": adds,
                    }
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
            return (zp, guid, bundles, cats, uncensors)
    except Exception:
        return None


def ensure_mod_catalog(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _MOD_CATALOG_CACHE, _MODS_DIR_MTIME_NS
    mods_dir = Path(abdata).resolve().parent / "mods"
    if not mods_dir.is_dir():
        return {"sig": [0, 0], "mods": {}, "bundles": {}, "uncensors": {}}

    try:
        cur_mtime = mods_dir.stat().st_mtime_ns
    except OSError:
        cur_mtime = None
    if _MOD_CATALOG_CACHE is not None and cur_mtime is not None and _MODS_DIR_MTIME_NS == cur_mtime:
        return _MOD_CATALOG_CACHE

    all_zms: List[str] = []
    total_sz = 0
    stack = [str(mods_dir)]
    while stack:
        d = stack.pop()
        try:
            with os.scandir(d) as it:
                for entry in it:
                    try:
                        if entry.is_dir(follow_symlinks=False):
                            stack.append(entry.path)
                            continue
                        fn = entry.name
                        is_zm = fn.lower().endswith((".zipmod", ".zip"))
                        if not is_zm and "." not in fn:
                            try:
                                with open(entry.path, "rb") as zchk:
                                    is_zm = zchk.read(4) == b"PK\x03\x04"
                            except OSError:
                                is_zm = False
                        if is_zm:
                            all_zms.append(entry.path)
                            total_sz += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        pass
        except OSError:
            pass
    sig = [len(all_zms), total_sz]

    if _MOD_CATALOG_CACHE is not None and _MOD_CATALOG_CACHE.get("sig") == sig:
        _MODS_DIR_MTIME_NS = cur_mtime
        return _MOD_CATALOG_CACHE

    mod_pkl_path = cache_dir / "mod_catalog.pkl"
    if mod_pkl_path.exists():
        try:
            with open(mod_pkl_path, "rb") as f:
                cached = pickle.load(f)
            if isinstance(cached, dict) and cached.get("version") == 6 and cached.get("sig") == sig:
                _MOD_CATALOG_CACHE = cached
                _MODS_DIR_MTIME_NS = cur_mtime
                if "fallback_part_index" in cached:
                    global _FALLBACK_PART_INDEX, _FALLBACK_TEX_CACHE, _FALLBACK_CATALOG_ID
                    _FALLBACK_PART_INDEX = cached["fallback_part_index"]
                    _FALLBACK_TEX_CACHE = {}
                    _FALLBACK_CATALOG_ID = id(cached)
                else:
                    try:
                        cached["fallback_part_index"] = _ensure_fallback_part_index(cached)
                        tmp_pkl = mod_pkl_path.with_suffix(".tmp.pkl")
                        with open(tmp_pkl, "wb") as pf:
                            pickle.dump(cached, pf, protocol=pickle.HIGHEST_PROTOCOL)
                        os.replace(str(tmp_pkl), str(mod_pkl_path))
                    except Exception:
                        pass
                return cached
        except Exception:
            pass

    mod_cat_path = cache_dir / "mod_catalog.json"
    if mod_cat_path.exists():
        try:
            with open(mod_cat_path, "r", encoding="utf-8") as f:
                cached = json.load(f)
            if cached.get("version") == 6 and cached.get("sig") == sig:
                _MOD_CATALOG_CACHE = cached
                _MODS_DIR_MTIME_NS = cur_mtime
                try:
                    cached["fallback_part_index"] = _ensure_fallback_part_index(cached)
                    tmp_pkl = mod_pkl_path.with_suffix(".tmp.pkl")
                    with open(tmp_pkl, "wb") as pf:
                        pickle.dump(cached, pf, protocol=pickle.HIGHEST_PROTOCOL)
                    os.replace(str(tmp_pkl), str(mod_pkl_path))
                except Exception:
                    pass
                return cached
        except Exception:
            pass

    mods: Dict[str, Dict[str, Dict[str, Dict[str, str]]]] = {}
    bundles: Dict[str, List[str]] = {}
    uncensors: Dict[str, Dict[str, Any]] = {}
    with ThreadPoolExecutor(max_workers=12) as ex:
        for res in ex.map(_scan_one_zipmod, all_zms):
            if res is None:
                continue
            _zp, guid, zbundles, zcats, zuncensors = res
            for bpath, zfile in zbundles.items():
                lst = bundles.setdefault(bpath, [])
                if zfile not in lst:
                    lst.append(zfile)
            gmap = mods.setdefault(guid, {})
            for cno, cmap in zcats.items():
                gmap.setdefault(cno, {}).update(cmap)
            for uguid, uinfo in zuncensors.items():
                uncensors[uguid] = uinfo

    data = {"version": 6, "sig": sig, "mods": mods, "bundles": bundles, "uncensors": uncensors}
    cache_dir.mkdir(parents=True, exist_ok=True)
    with open(mod_cat_path, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False)
    try:
        data_pkl = dict(data)
        data_pkl["fallback_part_index"] = _ensure_fallback_part_index(data)
        tmp_pkl = mod_pkl_path.with_suffix(".tmp.pkl")
        with open(tmp_pkl, "wb") as pf:
            pickle.dump(data_pkl, pf, protocol=pickle.HIGHEST_PROTOCOL)
        os.replace(str(tmp_pkl), str(mod_pkl_path))
    except Exception:
        pass
    _MOD_CATALOG_CACHE = data
    _MODS_DIR_MTIME_NS = cur_mtime
    return data


def _normalize_ab_rel(ab_rel: str) -> str:
    norm = ab_rel.replace("\\", "/").lstrip("/")
    if norm.startswith("abdata/"):
        norm = norm[7:]
    return norm


def _get_mm_base_bytes(mm_base: Optional[Path]) -> Optional[bytes]:
    global _MM_BASE_BYTES, _MM_BASE_PATH_STR
    if mm_base is None:
        return None
    ps = str(mm_base)
    if _MM_BASE_BYTES is not None and _MM_BASE_PATH_STR == ps:
        return _MM_BASE_BYTES
    if not mm_base.exists():
        return None
    try:
        data = mm_base.read_bytes()
        _MM_BASE_BYTES = data
        _MM_BASE_PATH_STR = ps
        return data
    except OSError:
        return None


def _get_thread_mm_base_cabs(mm_base: Optional[Path]) -> Dict[str, Any]:
    if mm_base is None:
        return {}
    ps = str(mm_base)
    cached_ps = getattr(_THREAD_ENV_LOCAL, "mm_base_ps", None)
    cached_cabs = getattr(_THREAD_ENV_LOCAL, "mm_base_cabs", None)
    if cached_cabs is not None and cached_ps == ps:
        return cached_cabs
    mm_bytes = _get_mm_base_bytes(mm_base)
    if mm_bytes is None:
        return {}
    try:
        mm_env = UnityPy.load(io.BytesIO(mm_bytes))
        cabs = dict(mm_env.cabs)
        _THREAD_ENV_LOCAL.mm_base_env = mm_env  # keep alive
        _THREAD_ENV_LOCAL.mm_base_cabs = cabs
        _THREAD_ENV_LOCAL.mm_base_ps = ps
        return cabs
    except Exception:
        return {}


def _attach_mm_base_if_needed(env, mm_base: Optional[Path]):
    """Attach cached mm_base CABs in O(1) only when the bundle actually references external CABs."""
    if mm_base is None or env is None:
        return
    needs_ext = False
    try:
        for f in env.files.values():
            sfs = f.files.values() if hasattr(f, "files") else (f,)
            for sf in sfs:
                for ext in getattr(sf, "externals", ()):
                    ep = getattr(ext, "path", "") or ""
                    if ep and "unity_builtin_extra" not in ep:
                        needs_ext = True
                        break
                if needs_ext:
                    break
            if needs_ext:
                break
    except Exception:
        needs_ext = True
    if not needs_ext:
        return
    cabs = _get_thread_mm_base_cabs(mm_base)
    for cname, cab_sf in cabs.items():
        if cname not in env.cabs:
            env.cabs[cname] = cab_sf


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
    _ensure_unitypy()
    norm = _normalize_ab_rel(ab_rel)
    zip_member = f"abdata/{norm}"
    seen_zips = set()

    def _thread_env_cache() -> Dict[Tuple[str, str], Any]:
        cache = getattr(_THREAD_ENV_LOCAL, "env_cache", None)
        if cache is None:
            cache = OrderedDict()
            _THREAD_ENV_LOCAL.env_cache = cache
        return cache

    def load_zip(zpath: str):
        if zpath in seen_zips or not os.path.exists(zpath):
            return None
        seen_zips.add(zpath)
        ckey = (zpath, norm)
        env_cache = _thread_env_cache()
        if ckey in env_cache:
            env_cache.move_to_end(ckey)
            env = env_cache[ckey]
            if mm_base is not None:
                _attach_mm_base_if_needed(env, mm_base)
            return env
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
            env = UnityPy.load(io.BytesIO(raw))
            if mm_base is not None:
                _attach_mm_base_if_needed(env, mm_base)
            if len(env_cache) >= 96:
                env_cache.popitem(last=False)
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
                env_cache.move_to_end(ckey)
                env = env_cache[ckey]
                if mm_base is not None:
                    _attach_mm_base_if_needed(env, mm_base)
                return env
            try:
                env = UnityPy.load(str(disk_path))
                if mm_base is not None:
                    _attach_mm_base_if_needed(env, mm_base)
                if len(env_cache) >= 96:
                    env_cache.popitem(last=False)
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


def _ensure_fallback_part_index(mod_catalog: Dict[str, Any]) -> Dict[Tuple[int, int], Tuple[str, Dict[str, Any]]]:
    global _FALLBACK_PART_INDEX, _FALLBACK_TEX_CACHE, _FALLBACK_CATALOG_ID
    cid = id(mod_catalog)
    if _FALLBACK_PART_INDEX is not None and _FALLBACK_CATALOG_ID == cid:
        return _FALLBACK_PART_INDEX
    with _CACHE_LOCK:
        if _FALLBACK_PART_INDEX is not None and _FALLBACK_CATALOG_ID == cid:
            return _FALLBACK_PART_INDEX
        best_map: Dict[Tuple[int, int], Tuple[Tuple[str, str], str, Dict[str, Any]]] = {}
        mods = mod_catalog.get("mods") or {}
        for mid, cats in mods.items():
            mid_lo = mid.lower()
            for c_key, imap in cats.items():
                if not c_key.isdigit():
                    continue
                cno = int(c_key)
                for i_key, row in imap.items():
                    main_ab = row.get("MainAB", "0")
                    main_data = row.get("MainData", "0")
                    if not main_ab or main_ab == "0" or not main_data or main_data in ("0", "p_dummy"):
                        continue
                    try:
                        iid = int(i_key)
                    except ValueError:
                        continue
                    zname = os.path.basename(row.get("zip", "")).lower()
                    rank = (zname, mid_lo)
                    k = (cno, iid)
                    prev = best_map.get(k)
                    if prev is None or rank < prev[0]:
                        best_map[k] = (rank, mid, row)
        _FALLBACK_PART_INDEX = {k: (v[1], v[2]) for k, v in best_map.items()}
        _FALLBACK_TEX_CACHE = {}
        _FALLBACK_CATALOG_ID = cid
        return _FALLBACK_PART_INDEX


def _find_mod_item_fallback(
    mod_catalog: Optional[Dict[str, Any]],
    cat_no: int,
    item_id: int,
    tex_col: Optional[str] = None,
) -> Optional[Tuple[str, Dict[str, Any]]]:
    if not mod_catalog:
        return None
    if tex_col is None:
        return _ensure_fallback_part_index(mod_catalog).get((cat_no, item_id))
    # Ensure cache invalidated if mod_catalog changed
    _ensure_fallback_part_index(mod_catalog)
    tkey = (cat_no, item_id, tex_col)
    if tkey in _FALLBACK_TEX_CACHE:
        return _FALLBACK_TEX_CACHE[tkey]
    mods = mod_catalog.get("mods") or {}
    c_key = str(cat_no)
    i_key = str(item_id)
    best: Optional[Tuple[Tuple[str, str], str, Dict[str, Any]]] = None
    for mid, cats in mods.items():
        row = cats.get(c_key, {}).get(i_key)
        if not row:
            continue
        ab_rel = row.get("MainAB", "0")
        if not ab_rel or ab_rel == "0":
            ab_rel = row.get("MainTexAB", "0")
        if not ab_rel or ab_rel == "0":
            ab_rel = row.get("ColorMaskAB", "0")
        tname = row.get(tex_col, "0")
        if not ab_rel or ab_rel == "0" or not tname or tname == "0":
            continue
        zname = os.path.basename(row.get("zip", "")).lower()
        rank = (zname, mid.lower())
        if best is None or rank < best[0]:
            best = (rank, mid, row)
    res = (best[1], best[2]) if best is not None else None
    _FALLBACK_TEX_CACHE[tkey] = res
    return res


def _plan_part_lookup(
    cache_dir: Path,
    catalog: Dict[str, Any],
    part_key: str,
    cat_no: int,
    item_id: int,
    mod_catalog: Optional[Dict[str, Any]],
    mod_ref: Optional[Dict[str, Any]],
    warn_list: Optional[List[str]],
    tag: str,
):
    """Resolve catalog row, canonical part_key, want_version, and fast cache hit without touching UnityPy."""
    def _warn(msg: str):
        if warn_list is not None:
            warn_list.append(msg)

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
        want_version = 13 if primary_zip else 12
    elif cat_no in (101, 102, 103, 104):
        want_version = 11 if primary_zip else 9
    elif cat_no >= 105:
        want_version = 11 if primary_zip else 9
    else:
        want_version = 10 if primary_zip else 8

    ckey = (str(cache_dir), part_key, want_version)
    with _CACHE_LOCK:
        cached_res = _PART_RESULT_CACHE.get(ckey)
    if cached_res is not None:
        if os.path.exists(cached_res["meta"]) and os.path.exists(cached_res["bin"]):
            return ("hit", cached_res)

    part_dir = cache_dir / "parts"
    meta_path = part_dir / f"{part_key}.json"
    bin_path = part_dir / f"{part_key}.bin"
    if os.path.exists(str(meta_path)) and os.path.exists(str(bin_path)):
        try:
            with open(meta_path, "r", encoding="utf-8") as f:
                head = f.read(64)
            if f'"version": {want_version}' in head:
                stale_glass = False
                if cat_no >= 120:
                    try:
                        with open(meta_path, "r", encoding="utf-8") as fg:
                            raw_meta = fg.read()
                        if "toon_glasses" in raw_meta and '"_GlassRamp"' not in raw_meta:
                            stale_glass = True
                    except Exception:
                        pass
                if not stale_glass:
                    res = {"key": part_key, "meta": str(meta_path), "bin": str(bin_path), "hide_bot": hide_bot}
                    with _CACHE_LOCK:
                        _PART_RESULT_CACHE[ckey] = res
                    return ("hit", res)
        except Exception:
            pass

    main_ab = row.get("MainAB", "0")
    main_data = row.get("MainData", "0")
    if not main_ab or main_ab == "0" or not main_data or main_data in ("0", "p_dummy"):
        return None

    return (
        "extract",
        {
            "row": row,
            "part_key": part_key,
            "cat_no": cat_no,
            "item_id": item_id,
            "primary_zip": primary_zip,
            "hide_bot": hide_bot,
            "not_bra": not_bra,
            "hide_shorts": hide_shorts,
            "hide_hair": hide_hair,
            "want_version": want_version,
            "ckey": ckey,
            "meta_path": meta_path,
            "bin_path": bin_path,
            "main_ab": main_ab,
            "main_data": main_data,
            "mod_ref": mod_ref,
            "bundle_key": (primary_zip or "", _normalize_ab_rel(main_ab)),
        },
    )


def _extract_planned_part(
    abdata: Path,
    cache_dir: Path,
    mod_catalog: Optional[Dict[str, Any]],
    plan: Dict[str, Any],
    warn_list: Optional[List[str]] = None,
    slot_label: str = "",
) -> Optional[Dict[str, Any]]:
    def _warn(msg: str):
        if warn_list is not None:
            warn_list.append(msg)

    row = plan["row"]
    part_key = plan["part_key"]
    cat_no = plan["cat_no"]
    item_id = plan["item_id"]
    primary_zip = plan["primary_zip"]
    hide_bot = plan["hide_bot"]
    not_bra = plan["not_bra"]
    hide_shorts = plan["hide_shorts"]
    hide_hair = plan["hide_hair"]
    want_version = plan["want_version"]
    ckey = plan["ckey"]
    meta_path = plan["meta_path"]
    bin_path = plan["bin_path"]
    main_ab = plan["main_ab"]
    main_data = plan["main_data"]
    mod_ref = plan["mod_ref"]
    tag = slot_label or part_key

    # Double-check cache in case another thread extracted it
    with _CACHE_LOCK:
        cached_res = _PART_RESULT_CACHE.get(ckey)
    if cached_res is not None and os.path.exists(cached_res["meta"]) and os.path.exists(cached_res["bin"]):
        return cached_res

    (cache_dir / "parts").mkdir(parents=True, exist_ok=True)
    tex_dir = (cache_dir / "textures" / "mods" / part_key) if primary_zip else (cache_dir / "textures")
    tex_dir.mkdir(parents=True, exist_ok=True)
    mm_base = abdata / "chara" / "mm_base.unity3d"
    env = None
    target_go = None
    for cand_env in iter_candidate_bundles(main_ab, abdata, mod_catalog, mm_base=mm_base, primary_zip=primary_zip):
        found_go = _find_go_in_env(cand_env, main_data)
        if found_go is not None:
            env = cand_env
            target_go = found_go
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
            cached_t = _find_cached_tex(tex_dir, tname)
            if cached_t:
                extra_tex_groups[grp_idx][slot_name] = cached_t
                continue
            search_env = env if (not tab or tab == "0" or tab == main_ab) else load_unitypy_bundle(tab, abdata, mod_catalog, primary_zip=primary_zip)
            found = find_texture_in_env(search_env, tname, tex_dir) if search_env is not None else None
            if not found and primary_zip:
                found = _extract_zip_loose_png(primary_zip, tab if (tab and tab != "0") else main_ab, tname, tex_dir)
            if found:
                extra_tex_groups[grp_idx][slot_name] = found
            else:
                _warn(f"missing_part_tex {tag} {slot_name}={tname} ab={tab or main_ab}")

    rend_nodes: List[Tuple[Any, Any, str, Any, Any]] = []
    part_bones, pid_to_idx, tr_to_name, mb_comps = collect_transform_tree_with_mbs(target_go, rend_nodes_out=rend_nodes)
    hair_length_targets: List[Dict[str, Any]] = []
    if cat_no in (101, 102, 103, 104):
        for _go, comp_pptr in mb_comps:
            try:
                mb = comp_pptr.read_typetree()
                if not isinstance(mb, dict) or "trfLength" not in mb or "baseLength" not in mb:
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
            tr_to_name=tr_to_name,
            rend_group=rend_group,
            extra_tex_groups=extra_tex_groups,
            precollected_renderers=rend_nodes,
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
        cached_oim = _find_cached_tex(tex_dir, oim_name)
        if cached_oim:
            over_inner_mask = cached_oim
        else:
            for oim_env in iter_candidate_bundles(oim_ab, abdata, mod_catalog, primary_zip=primary_zip):
                found_oim = find_texture_in_env(oim_env, oim_name, tex_dir)
                if found_oim:
                    over_inner_mask = found_oim
                    break

    over_bra_mask = None
    obm_ab = row.get("OverBraMaskAB", "0")
    obm_name = row.get("OverBraMask", "0")
    if obm_name and obm_name != "0":
        cached_obm = _find_cached_tex(tex_dir, obm_name)
        if cached_obm:
            over_bra_mask = cached_obm
        else:
            eff_obm_ab = obm_ab if (obm_ab and obm_ab != "0") else main_ab
            if eff_obm_ab and eff_obm_ab != "0":
                for obm_env in iter_candidate_bundles(eff_obm_ab, abdata, mod_catalog, primary_zip=primary_zip):
                    found_obm = find_texture_in_env(obm_env, obm_name, tex_dir)
                    if found_obm:
                        over_bra_mask = found_obm
                        break
                if not over_bra_mask and primary_zip:
                    over_bra_mask = _extract_zip_loose_png(primary_zip, eff_obm_ab, obm_name, tex_dir)

    part_dbs, part_colliders = extract_dynamic_bones_and_colliders(
        env, target_go, precollected=(tr_to_name, mb_comps)
    )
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
    abdata = abdata if abdata.is_absolute() else Path(abdata).resolve()
    cache_dir = cache_dir if cache_dir.is_absolute() else Path(cache_dir).resolve()
    tag = slot_label or part_key
    planned = _plan_part_lookup(cache_dir, catalog, part_key, cat_no, item_id, mod_catalog, mod_ref, warn_list, tag)
    if planned is None:
        return None
    status, payload = planned
    if status == "hit":
        return payload
    return _extract_planned_part(abdata, cache_dir, mod_catalog, payload, warn_list=warn_list, slot_label=tag)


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


def _plan_texture_lookup(
    cache_dir: Path,
    catalog: Dict[str, Any],
    cat_no: int,
    item_id: int,
    tex_col: str,
    mod_catalog: Optional[Dict[str, Any]],
    mod_ref: Optional[Dict[str, Any]],
    warn_list: Optional[List[str]],
    tag: str,
):
    def _warn(msg: str):
        if warn_list is not None:
            warn_list.append(msg)

    mid = str(mod_ref.get("mod_id", "")) if mod_ref else ""
    mslot = int(mod_ref.get("slot", -1)) if mod_ref else item_id
    mcno = int(mod_ref.get("category", cat_no)) if mod_ref else cat_no
    if mcno == 0:
        mcno = cat_no
    tcache_key = (str(cache_dir), mcno, mslot, tex_col, mid)
    with _CACHE_LOCK:
        if tcache_key in _TEX_ITEM_CACHE:
            cached_p = _TEX_ITEM_CACHE[tcache_key]
            if cached_p is None:
                return ("hit", None)
            if os.path.exists(cached_p):
                return ("hit", cached_p)

    primary_zip: Optional[str] = None
    eff_mid = mid
    if mod_ref:
        row = (
            (mod_catalog or {})
            .get("mods", {})
            .get(mid, {})
            .get(str(mcno), {})
            .get(str(mslot))
        )
        if not row:
            with _CACHE_LOCK:
                _TEX_ITEM_CACHE[tcache_key] = None
            _warn(f"missing_mod_tex {tag} mod={mid} cat={mcno} slot={mslot}")
            return ("hit", None)
        primary_zip = row.get("zip")
    else:
        row = catalog["categories"].get(str(cat_no), {}).get(str(item_id))
        if not row and item_id > 0:
            fb = _find_mod_item_fallback(mod_catalog, cat_no, item_id, tex_col=tex_col)
            if fb is not None:
                eff_mid, row = fb
                primary_zip = row.get("zip")
        if not row:
            with _CACHE_LOCK:
                _TEX_ITEM_CACHE[tcache_key] = None
            if item_id > 0:
                _warn(f"missing_tex_item {tag} cat={cat_no} id={item_id}")
            return ("hit", None)

    ab_rel = row.get("ThumbAB", "0") if tex_col == "ThumbTex" else "0"
    if not ab_rel or ab_rel == "0":
        ab_rel = row.get("MainAB", "0")
    if not ab_rel or ab_rel == "0":
        ab_rel = row.get("MainTexAB", "0")
    if not ab_rel or ab_rel == "0":
        ab_rel = row.get("ColorMaskAB", "0")
    tname = row.get(tex_col, "0")
    if not ab_rel or ab_rel == "0" or not tname or tname == "0":
        with _CACHE_LOCK:
            _TEX_ITEM_CACHE[tcache_key] = None
        return ("hit", None)
    tex_dir = (
        (cache_dir / "textures" / "mods" / mod_part_key(eff_mid, mcno, mslot))
        if (eff_mid and primary_zip)
        else (cache_dir / "textures")
    )
    force_png = tex_col == "ThumbTex"
    cached_p = _find_cached_tex(tex_dir, tname, force_png=force_png)
    if cached_p:
        with _CACHE_LOCK:
            _TEX_ITEM_CACHE[tcache_key] = cached_p
        return ("hit", cached_p)
    return (
        "extract",
        {
            "tcache_key": tcache_key,
            "ab_rel": ab_rel,
            "tname": tname,
            "tex_dir": tex_dir,
            "primary_zip": primary_zip,
            "tex_col": tex_col,
            "tag": tag,
            "force_png": force_png,
            "bundle_key": (primary_zip or "", _normalize_ab_rel(ab_rel)),
        },
    )


def _extract_planned_texture(
    abdata: Path,
    mod_catalog: Optional[Dict[str, Any]],
    plan: Dict[str, Any],
    warn_list: Optional[List[str]] = None,
) -> Optional[str]:
    tcache_key = plan["tcache_key"]
    ab_rel = plan["ab_rel"]
    tname = plan["tname"]
    tex_dir = plan["tex_dir"]
    primary_zip = plan["primary_zip"]
    tex_col = plan["tex_col"]
    tag = plan["tag"]
    force_png = bool(plan.get("force_png", False))

    cached_p = _find_cached_tex(tex_dir, tname, force_png=force_png)
    if cached_p:
        with _CACHE_LOCK:
            _TEX_ITEM_CACHE[tcache_key] = cached_p
        return cached_p
    for env in iter_candidate_bundles(ab_rel, abdata, mod_catalog, primary_zip=primary_zip):
        found = find_texture_in_env(env, tname, tex_dir, force_png=force_png)
        if found:
            with _CACHE_LOCK:
                _TEX_ITEM_CACHE[tcache_key] = found
            return found
    loose = _extract_zip_loose_png(primary_zip, ab_rel, tname, tex_dir)
    if loose:
        with _CACHE_LOCK:
            _TEX_ITEM_CACHE[tcache_key] = loose
        return loose
    with _CACHE_LOCK:
        _TEX_ITEM_CACHE[tcache_key] = None
    if warn_list is not None:
        warn_list.append(f"missing_tex_asset {tag} {tex_col}={tname} ab={ab_rel}")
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
    abdata = abdata if abdata.is_absolute() else Path(abdata).resolve()
    cache_dir = cache_dir if cache_dir.is_absolute() else Path(cache_dir).resolve()
    tag = slot_label or f"cat{cat_no}_{item_id}"
    status, payload = _plan_texture_lookup(
        cache_dir, catalog, cat_no, item_id, tex_col, mod_catalog, mod_ref, warn_list, tag
    )
    if status == "hit":
        return payload
    return _extract_planned_texture(abdata, mod_catalog, payload, warn_list=warn_list)


def extract_uncensor_body(
    abdata: Path,
    cache_dir: Path,
    mod_catalog: Dict[str, Any],
    requested_guid: Optional[str],
) -> Tuple[Optional[Dict[str, Any]], Optional[str], Optional[str]]:
    """Extract a KK_UncensorSelector female body mesh (`o_body_a` + additionalParts) and isolated textures."""
    req_g = (requested_guid or "").strip()
    if req_g.lower() == "vanilla":
        return None, None, None
    uncensors: Dict[str, Dict[str, Any]] = mod_catalog.get("uncensors", {}) or {}
    if not uncensors:
        return None, None, None

    entry = uncensors.get(req_g) if req_g else None
    if entry is None and req_g:
        # Case-insensitive GUID match
        req_lo = req_g.lower()
        for k, v in uncensors.items():
            if k.lower() == req_lo:
                entry = v
                break
    if entry is None:
        # Preferred default standard female uncensors (detailed vulva + butt/anus)
        for pref in ("SAC.innie", "anon.profundis", "SAC.innie2", "moderchan", "KK_LO", "SAC.slit"):
            if pref in uncensors:
                entry = uncensors[pref]
                break
        if entry is None:
            for k in sorted(uncensors.keys()):
                if "muscle" not in k.lower():
                    entry = uncensors[k]
                    break
        if entry is None:
            entry = next(iter(uncensors.values()))

    uguid = entry["guid"]
    slug = hashlib.sha1(uguid.encode("utf-8")).hexdigest()[:12]
    parts_dir = cache_dir / "parts"
    parts_dir.mkdir(parents=True, exist_ok=True)
    meta_path = parts_dir / f"uncensor_{slug}.json"
    bin_path = parts_dir / f"uncensor_{slug}.bin"
    tex_dir = cache_dir / "textures" / "uncensors" / slug
    tex_dir.mkdir(parents=True, exist_ok=True)

    main_tex_name = entry.get("main_tex") or "cf_body_00_t"
    mask_tex_name = entry.get("color_mask") or "cf_body_00_mc"

    if meta_path.exists() and bin_path.exists():
        try:
            with open(meta_path, "r", encoding="utf-8") as f:
                head = f.read(128)
            if '"version": 3' in head:
                return (
                    {"key": "body_uncensor", "meta": str(meta_path), "bin": str(bin_path), "hide_bot": False},
                    _find_cached_tex(tex_dir, main_tex_name),
                    _find_cached_tex(tex_dir, mask_tex_name),
                )
        except Exception:
            pass

    zpath = entry.get("zip", "")
    ab_rel = _normalize_ab_rel(entry.get("file", ""))
    zip_member = f"abdata/{ab_rel}"
    if not zpath or not os.path.exists(zpath):
        return None, None, None
    try:
        with zipfile.ZipFile(zpath) as zf:
            if zip_member not in zf.namelist():
                return None, None, None
            raw = zf.read(zip_member)
    except Exception:
        return None, None, None

    _ensure_unitypy()
    mm_base = abdata / "chara" / "mm_base.unity3d"
    env = UnityPy.load(io.BytesIO(raw))
    # Extract isolated body_t & body_mc strictly from the uncensor bundle itself (never mm_base!)
    found_t = find_texture_in_env(env, main_tex_name, tex_dir)
    found_mc = find_texture_in_env(env, mask_tex_name, tex_dir)

    _attach_mm_base_if_needed(env, mm_base)
    asset_name = entry.get("asset") or "p_cf_body_00"
    body_root = _find_go_in_env(env, asset_name)
    if body_root is None:
        return None, None, None

    allowed = {"o_body_a"}
    for ap in entry.get("additional_parts", []):
        if ap:
            allowed.add(ap)

    with open(bin_path, "wb") as bf:
        meshes = extract_gameobject_meshes(
            env,
            body_root,
            bf,
            tex_dir,
            [],
            extract_blendshapes=False,
            allowed_names=allowed,
        )
    if not meshes:
        return None, None, None

    meta = {
        "version": 3,
        "key": "body_uncensor",
        "name": entry.get("name", uguid),
        "cat_no": 0,
        "item_id": 0,
        "kind": 0,
        "state_type": 0,
        "guid": uguid,
        "bones": [],
        "meshes": meshes,
        "dynamic_bones": [],
        "colliders": [],
        "hair_length_targets": [],
        "hide_bot": False,
        "hide_bra": False,
        "hide_shorts": False,
    }
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f)

    return (
        {"key": "body_uncensor", "meta": str(meta_path), "bin": str(bin_path), "hide_bot": False},
        found_t or _find_cached_tex(tex_dir, main_tex_name),
        found_mc or _find_cached_tex(tex_dir, mask_tex_name),
    )


def _shutdown_sub_workers():
    with _SUB_WORKERS_LOCK:
        for w in _SUB_WORKERS:
            try:
                p = w.get("proc")
                if p is not None and p.poll() is None:
                    if p.stdin:
                        try:
                            p.stdin.close()
                        except Exception:
                            pass
                    p.terminate()
            except Exception:
                pass
        _SUB_WORKERS.clear()


atexit.register(_shutdown_sub_workers)


def _start_sub_workers(abdata: Path, cache_dir: Path, count: int = 4):
    global _SUB_WORKERS_STARTED
    if not _IS_SERVER_PROCESS:
        return
    with _SUB_WORKERS_LOCK:
        if _SUB_WORKERS_STARTED:
            return
        _SUB_WORKERS_STARTED = True
        script = str(Path(__file__).resolve())
        creation_flags = 0x08000000 if os.name == "nt" else 0
        env = os.environ.copy()
        env["PYTHONIOENCODING"] = "utf-8"
        for wid in range(count):
            ready_ev = threading.Event()
            w: Dict[str, Any] = {
                "id": wid,
                "proc": None,
                "ready_ev": ready_ev,
                "alive": False,
                "lock": threading.Lock(),
            }
            try:
                p = subprocess.Popen(
                    [
                        sys.executable,
                        script,
                        "--abdata",
                        str(abdata),
                        "--cache",
                        str(cache_dir),
                        "--mode",
                        "worker",
                    ],
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    bufsize=1,
                    env=env,
                    creationflags=creation_flags,
                )
                w["proc"] = p
                w["alive"] = True

                def _wait_ready(worker_rec=w, proc=p):
                    try:
                        line = proc.stdout.readline()
                        if line and '"ready"' in line:
                            worker_rec["ready_ev"].set()
                            return
                    except Exception:
                        pass
                    worker_rec["alive"] = False
                    worker_rec["ready_ev"].set()

                threading.Thread(target=_wait_ready, daemon=True).start()
                _SUB_WORKERS.append(w)
            except Exception:
                pass


def _worker_call_group(
    w: Dict[str, Any],
    payload: Dict[str, Any],
) -> Optional[Dict[str, Any]]:
    if not w.get("alive"):
        return None
    w["ready_ev"].wait(timeout=15.0)
    if not w.get("alive"):
        return None
    proc = w.get("proc")
    if proc is None or proc.poll() is not None:
        w["alive"] = False
        return None
    with w["lock"]:
        try:
            proc.stdin.write(json.dumps(payload) + "\n")
            proc.stdin.flush()
            resp_line = proc.stdout.readline()
            if not resp_line:
                w["alive"] = False
                return None
            return json.loads(resp_line)
        except Exception:
            w["alive"] = False
            return None


def _get_uncensor_list(mod_catalog: Dict[str, Any]) -> List[Dict[str, str]]:
    global _UNCENSOR_LIST_CACHE
    cid = id(mod_catalog)
    if _UNCENSOR_LIST_CACHE is not None and _UNCENSOR_LIST_CACHE[0] == cid:
        return _UNCENSOR_LIST_CACHE[1]
    ul = sorted(
        [{"guid": g, "name": u.get("name", g)} for g, u in (mod_catalog.get("uncensors", {}) or {}).items()],
        key=lambda x: x["name"].lower(),
    )
    _UNCENSOR_LIST_CACHE = (cid, ul)
    return ul


def handle_extract_card(abdata: Path, cache_dir: Path, req: Dict[str, Any]) -> Dict[str, Any]:
    abdata = abdata if abdata.is_absolute() else Path(abdata).resolve()
    cache_dir = cache_dir if cache_dir.is_absolute() else Path(cache_dir).resolve()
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
    tex_out: Dict[str, str] = {}

    # 1) Fast cache check & deduplication for all parts (O(1) on warm cache, zero thread pool overhead!)
    unique_part_plans: Dict[Any, Tuple[Dict[str, Any], List[str]]] = {}
    for out_k, pk, cno, iid, mref in part_jobs:
        try:
            planned = _plan_part_lookup(cache_dir, catalog, pk, cno, iid, mod_catalog, mref, warnings, out_k)
        except Exception as e:
            warnings.append(f"part_error {out_k} cat={cno} id={iid}: {e}")
            continue
        if planned is None:
            continue
        status, payload = planned
        if status == "hit":
            parts_out[out_k] = payload
        else:
            ck = payload["ckey"]
            if ck in unique_part_plans:
                unique_part_plans[ck][1].append(out_k)
            else:
                unique_part_plans[ck] = (payload, [out_k])

    # 2) Fast cache check & deduplication for all face, body, pattern & emblem textures
    tex_specs: List[Tuple[str, int, int, str, Optional[Dict[str, Any]]]] = []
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
        tex_specs.append((key, cno, int(tid), col, face_mods.get(mod_key)))

    pat_mods = req.get("pattern_mods", {})
    for pid in req.get("patterns", []):
        pid = int(pid)
        if pid > 0:
            tex_specs.append((f"pattern_{pid}", 430, pid, "MainTex", pat_mods.get(str(pid))))

    emb_mods = req.get("emblem_mods", {})
    for eid in req.get("emblems", []):
        eid = int(eid)
        if eid > 0:
            tex_specs.append((f"emblem_{eid}", 431, eid, "MainTex", emb_mods.get(str(eid))))

    unique_tex_plans: Dict[Any, Tuple[Dict[str, Any], List[str]]] = {}
    for key, cno, tid, col, mref in tex_specs:
        status, payload = _plan_texture_lookup(
            cache_dir, catalog, cno, tid, col, mod_catalog, mref, warnings, key
        )
        if status == "hit":
            if payload:
                tex_out[key] = payload
        else:
            tk = payload["tcache_key"]
            if tk in unique_tex_plans:
                unique_tex_plans[tk][1].append(key)
            else:
                unique_tex_plans[tk] = (payload, [key])

    # 3) Group all uncached parts & textures by bundle so each .unity3d is loaded ONCE per worker,
    #    and run bundle groups + uncensor body concurrently across server + persistent child worker processes!
    bundle_groups: Dict[Tuple[str, str], List[Tuple[str, Dict[str, Any], List[str], Any]]] = {}
    for plan, slot_list in unique_part_plans.values():
        # Store compact RPC spec alongside full plan so child worker processes can execute with tiny JSON
        rpc_spec = (slot_list, plan["part_key"], plan["cat_no"], plan["item_id"], plan["mod_ref"], plan["ckey"])
        bundle_groups.setdefault(plan["bundle_key"], []).append(("part", plan, slot_list, rpc_spec))
    for plan, key_list in unique_tex_plans.values():
        rpc_spec = (key_list, plan["tcache_key"][1], plan["tcache_key"][2], plan["tex_col"], plan["tcache_key"][4], plan["tcache_key"])
        bundle_groups.setdefault(plan["bundle_key"], []).append(("tex", plan, key_list, rpc_spec))

    unc_req_guid = req.get("uncensor_body")
    need_parallel = len(bundle_groups) > 0

    def _run_bundle_group_local(items):
        gw: List[str] = []
        gparts: List[Tuple[List[str], Dict[str, Any], Any]] = []
        gtexs: List[Tuple[List[str], str, Any]] = []
        for kind, plan, targets, _rpc in items:
            if kind == "part":
                try:
                    res = _extract_planned_part(abdata, cache_dir, mod_catalog, plan, warn_list=gw, slot_label=targets[0])
                    if res:
                        gparts.append((targets, res, plan["ckey"]))
                except Exception as e:
                    gw.append(f"part_error {targets[0]} cat={plan['cat_no']} id={plan['item_id']}: {e}")
            else:
                try:
                    found = _extract_planned_texture(abdata, mod_catalog, plan, warn_list=gw)
                    if found:
                        gtexs.append((targets, found, plan["tcache_key"]))
                except Exception as e:
                    gw.append(f"tex_error {targets[0]}: {e}")
        return gparts, gtexs, gw

    def _run_uncensor_local():
        try:
            return extract_uncensor_body(abdata, cache_dir, mod_catalog, unc_req_guid), None
        except Exception as e:
            return (None, None, None), f"uncensor_error: {e}"

    if need_parallel:
        # Sort larger groups first (Longest Processing Time first scheduling), keeping bundle_key for worker affinity
        sorted_items = sorted(bundle_groups.items(), key=lambda kv: len(kv[1]), reverse=True)
        use_mp = _IS_SERVER_PROCESS
        if use_mp:
            _start_sub_workers(abdata, cache_dir)
            with _SUB_WORKERS_LOCK:
                workers_snap = [w for w in _SUB_WORKERS if w.get("alive")]
        else:
            workers_snap = []

        if workers_snap:
            alive_ids = {w["id"] for w in workers_snap}
            # Per-worker affinity queues so big bundles (co_top_00, co_bot_00, zipmods) stay hot in ONE worker's RAM!
            aff_queues: Dict[int, List[Tuple[str, Any, Any]]] = {w["id"]: [] for w in workers_snap}
            shared_tasks: List[Tuple[str, Any, Any]] = [("uncensor", None, unc_req_guid)]
            for bkey, grp in sorted_items:
                pref_wid = _BUNDLE_WORKER_AFFINITY.get(bkey)
                if pref_wid is not None and pref_wid in alive_ids:
                    aff_queues[pref_wid].append(("group", bkey, grp))
                else:
                    shared_tasks.append(("group", bkey, grp))
            q_idx = [0]
            q_lock = threading.Lock()
            res_lock = threading.Lock()
            u_result: List[Any] = [(None, None, None), None]

            def _next_task(wid: Optional[int]):
                with q_lock:
                    if wid is not None:
                        aq = aff_queues.get(wid)
                        if aq:
                            return aq.pop(0)
                    if q_idx[0] < len(shared_tasks):
                        t = shared_tasks[q_idx[0]]
                        q_idx[0] += 1
                        return t
                    # Work-steal from another worker's affinity queue only if it still has >1 item left
                    for other_id, aq in aff_queues.items():
                        if len(aq) > 1:
                            return aq.pop()
                    return None

            def _apply_group_res(gparts, gtexs, gw):
                with res_lock:
                    warnings.extend(gw)
                    for targets, res, ck in gparts:
                        if ck is not None:
                            with _CACHE_LOCK:
                                _PART_RESULT_CACHE[ck] = res
                        for ok_k in targets:
                            parts_out[ok_k] = res
                    for targets, found, tk in gtexs:
                        if tk is not None:
                            with _CACHE_LOCK:
                                _TEX_ITEM_CACHE[tk] = found
                        for tkey in targets:
                            tex_out[tkey] = found

            def _local_stealer():
                _ensure_unitypy()
                while True:
                    t = _next_task(None)
                    if t is None:
                        break
                    tkind, _bkey, tdata = t
                    if tkind == "uncensor":
                        r_val, r_err = _run_uncensor_local()
                        with res_lock:
                            u_result[0] = r_val
                            u_result[1] = r_err
                    else:
                        gp, gt, gw = _run_bundle_group_local(tdata)
                        _apply_group_res(gp, gt, gw)

            def _remote_stealer(w_rec):
                w_rec["ready_ev"].wait(timeout=20.0)
                if not w_rec.get("alive"):
                    return
                wid = w_rec["id"]
                while True:
                    t = _next_task(wid)
                    if t is None:
                        break
                    tkind, bkey, tdata = t
                    if tkind == "uncensor":
                        resp = _worker_call_group(w_rec, {"action": "uncensor", "guid": tdata})
                        if resp is not None and resp.get("ok"):
                            with res_lock:
                                u_result[0] = (resp.get("part"), resp.get("tex_t"), resp.get("tex_mc"))
                                u_result[1] = resp.get("error")
                        else:
                            _ensure_unitypy()
                            r_val, r_err = _run_uncensor_local()
                            with res_lock:
                                u_result[0] = r_val
                                u_result[1] = r_err
                            return
                    else:
                        part_rpcs = []
                        tex_rpcs = []
                        ckey_by_slot: Dict[str, Any] = {}
                        tkey_by_slot: Dict[str, Any] = {}
                        for kind, plan, targets, rpc in tdata:
                            if kind == "part":
                                part_rpcs.append({
                                    "slots": targets,
                                    "part_key": plan["part_key"],
                                    "cat_no": plan["cat_no"],
                                    "item_id": plan["item_id"],
                                    "mod_ref": plan["mod_ref"],
                                })
                                ckey_by_slot[targets[0]] = plan["ckey"]
                            else:
                                tex_rpcs.append({
                                    "keys": targets,
                                    "cat_no": plan["tcache_key"][1],
                                    "item_id": plan["tcache_key"][2],
                                    "tex_col": plan["tex_col"],
                                    "mod_ref": {"mod_id": plan["tcache_key"][4], "slot": plan["tcache_key"][2], "category": plan["tcache_key"][1]} if plan["tcache_key"][4] else None,
                                })
                                tkey_by_slot[targets[0]] = plan["tcache_key"]
                        resp = _worker_call_group(w_rec, {"action": "bundle_group", "parts": part_rpcs, "texs": tex_rpcs})
                        if resp is not None and resp.get("ok"):
                            if bkey is not None:
                                _BUNDLE_WORKER_AFFINITY[bkey] = wid
                            gp = [(it["slots"], it["res"], ckey_by_slot.get(it["slots"][0])) for it in resp.get("parts", [])]
                            gt = [(it["keys"], it["path"], tkey_by_slot.get(it["keys"][0])) for it in resp.get("texs", [])]
                            _apply_group_res(gp, gt, resp.get("warnings", []))
                        else:
                            _ensure_unitypy()
                            gp, gt, gw = _run_bundle_group_local(tdata)
                            _apply_group_res(gp, gt, gw)
                            return

            # Never stall the server process on a 3-second `import UnityPy` while sub-workers are alive!
            use_local = UnityPy is not None and len(sorted_items) > len(workers_snap)
            threads = [threading.Thread(target=_local_stealer)] if use_local else []
            for w_rec in workers_snap:
                threads.append(threading.Thread(target=_remote_stealer, args=(w_rec,)))
            for th in threads:
                th.start()
            for th in threads:
                th.join()
            # Drain any leftover affinity items if a worker died mid-batch
            leftover = []
            for aq in aff_queues.values():
                leftover.extend(aq)
            while q_idx[0] < len(shared_tasks):
                leftover.append(shared_tasks[q_idx[0]])
                q_idx[0] += 1
            if leftover:
                _ensure_unitypy()
                for tkind, _bkey, tdata in leftover:
                    if tkind == "uncensor":
                        r_val, r_err = _run_uncensor_local()
                        u_result[0], u_result[1] = r_val, r_err
                    else:
                        gp, gt, gw = _run_bundle_group_local(tdata)
                        _apply_group_res(gp, gt, gw)
            (u_part, u_tex_t, u_tex_mc), u_err = u_result[0], u_result[1]
            if u_err:
                warnings.append(u_err)
        else:
            _ensure_unitypy()
            ex = _get_executor()
            unc_fut = ex.submit(_run_uncensor_local)
            group_futs = [ex.submit(_run_bundle_group_local, g) for _bk, g in sorted_items]
            for fut in group_futs:
                gparts, gtexs, gw = fut.result()
                warnings.extend(gw)
                for targets, res, _ck in gparts:
                    for ok_k in targets:
                        parts_out[ok_k] = res
                for targets, found, _tk in gtexs:
                    for tk in targets:
                        tex_out[tk] = found
            (u_part, u_tex_t, u_tex_mc), u_err = unc_fut.result()
            if u_err:
                warnings.append(u_err)
    else:
        (u_part, u_tex_t, u_tex_mc), u_err = _run_uncensor_local()
        if u_err:
            warnings.append(u_err)

    if u_part:
        parts_out["body_uncensor"] = u_part
    if u_tex_t:
        tex_out["body_uncensor_t"] = u_tex_t
    if u_tex_mc:
        tex_out["body_uncensor_mc"] = u_tex_mc

    uncensor_list = _get_uncensor_list(mod_catalog)

    return {
        "ok": True,
        "base": base,
        "catalog": str(cache_dir / "catalog.json"),
        "parts": parts_out,
        "textures": tex_out,
        "uncensors": uncensor_list,
        "warnings": warnings,
    }


ANIM_CATALOG_VERSION = 3
ANIM_CLIP_VERSION = 1
_ENV_CACHE: Dict[str, Any] = {}


def get_cached_env(path: Path):
    _ensure_unitypy()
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


def _anim_cache_signature(abdata: Path, cache_dir: Path) -> Tuple[Any, ...]:
    pose_root = abdata.parent / "UserData" / "studio" / "pose"
    pose_sig: List[Tuple[str, int]] = []
    if pose_root.exists():
        stack = [str(pose_root)]
        while stack:
            d = stack.pop()
            try:
                st = os.stat(d)
                pose_sig.append((d, st.st_mtime_ns))
                with os.scandir(d) as it:
                    for e in it:
                        if e.is_dir(follow_symlinks=False):
                            stack.append(e.path)
            except OSError:
                pass
    pose_sig.sort()

    tr_sig: List[Tuple[str, int, int]] = []
    t_root = abdata.parent / "BepInEx" / "Translation"
    for p in (
        Path(__file__).resolve().parent.parent / "assets" / "anim_translations.txt",
        cache_dir / "anim_translations_custom.txt",
    ):
        try:
            st = p.stat()
            tr_sig.append((str(p), st.st_mtime_ns, st.st_size))
        except OSError:
            pass
    for sub in ("ru", "en"):
        td = t_root / sub / "Text"
        if td.exists():
            try:
                st = td.stat()
                tr_sig.append((str(td), st.st_mtime_ns, 0))
            except OSError:
                pass
    return (ANIM_CATALOG_VERSION, tuple(pose_sig), tuple(tr_sig))


def ensure_anim_catalog(abdata: Path, cache_dir: Path) -> Dict[str, Any]:
    global _ANIM_CATALOG_CACHE, _ANIM_TRANSLATED_CACHE
    sig = _anim_cache_signature(abdata, cache_dir)
    if _ANIM_TRANSLATED_CACHE is not None and _ANIM_TRANSLATED_CACHE[0] == sig:
        return _ANIM_TRANSLATED_CACHE[1]

    tr_cache_path = cache_dir / "anim_catalog_translated_v3.pkl"
    if tr_cache_path.exists():
        try:
            with open(tr_cache_path, "rb") as f:
                saved = pickle.load(f)
            if isinstance(saved, tuple) and len(saved) == 2 and saved[0] == sig:
                _ANIM_TRANSLATED_CACHE = saved
                return saved[1]
        except Exception:
            pass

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

    result = {
        "version": ANIM_CATALOG_VERSION,
        "animations": translated_anims,
        "studio_bones": _ANIM_CATALOG_CACHE.get("studio_bones", {}),
        "poses": translated_poses,
    }
    _ANIM_TRANSLATED_CACHE = (sig, result)
    try:
        cache_dir.mkdir(parents=True, exist_ok=True)
        tmp_p = tr_cache_path.with_suffix(".tmp.pkl")
        with open(tmp_p, "wb") as f:
            pickle.dump(_ANIM_TRANSLATED_CACHE, f, protocol=pickle.HIGHEST_PROTOCOL)
        os.replace(str(tmp_p), str(tr_cache_path))
    except Exception:
        pass
    return result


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
    idx = _get_env_index(env)
    clips = idx["anim_clips"]
    if clips is None:
        clips = []
        for o in _iter_env_objects_by_class(env, 74, "AnimationClip"):
            try:
                rd = o.read()
                nm = getattr(rd, "m_Name", "") or ""
                clips.append((nm, rd))
            except Exception:
                pass
        clips.sort(key=lambda pair: (1 if ("test" in pair[0].lower() or "color" in pair[0].lower()) else 0, pair[0]))
        idx["anim_clips"] = clips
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
    parser.add_argument("--mode", choices=["index", "extract_card", "server", "worker"], required=True)
    parser.add_argument("--request", help="JSON file or inline JSON for extract_card")
    args = parser.parse_args()

    abdata = Path(args.abdata).resolve()
    cache_dir = Path(args.cache).resolve()

    if args.mode == "worker":
        _ensure_unitypy()
        catalog = ensure_catalog(abdata, cache_dir)
        # Fast-load mod_catalog from pickle or json (already validated by parent server)
        mod_catalog = None
        mpkl = cache_dir / "mod_catalog.pkl"
        if mpkl.exists():
            try:
                with open(mpkl, "rb") as f:
                    mod_catalog = pickle.load(f)
            except Exception:
                mod_catalog = None
        if mod_catalog is None:
            mjson = cache_dir / "mod_catalog.json"
            if mjson.exists():
                try:
                    with open(mjson, "r", encoding="utf-8") as f:
                        mod_catalog = json.load(f)
                except Exception:
                    mod_catalog = None
        if mod_catalog is None:
            mod_catalog = ensure_mod_catalog(abdata, cache_dir)
        print(json.dumps({"ready": True}), flush=True)
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
                act = req.get("action")
                if act == "uncensor":
                    u_part, u_t, u_mc = extract_uncensor_body(abdata, cache_dir, mod_catalog, req.get("guid"))
                    print(json.dumps({"ok": True, "part": u_part, "tex_t": u_t, "tex_mc": u_mc, "error": None}), flush=True)
                elif act == "bundle_group":
                    gw: List[str] = []
                    out_parts = []
                    out_texs = []
                    for pspec in req.get("parts", []):
                        slots = pspec["slots"]
                        try:
                            res = resolve_part(
                                abdata,
                                cache_dir,
                                catalog,
                                pspec["part_key"],
                                int(pspec["cat_no"]),
                                int(pspec["item_id"]),
                                mod_catalog,
                                pspec.get("mod_ref"),
                                warn_list=gw,
                                slot_label=slots[0],
                            )
                            if res:
                                out_parts.append({"slots": slots, "res": res})
                        except Exception as e:
                            gw.append(f"part_error {slots[0]} cat={pspec['cat_no']} id={pspec['item_id']}: {e}")
                    for tspec in req.get("texs", []):
                        keys = tspec["keys"]
                        try:
                            found = resolve_texture_item(
                                abdata,
                                cache_dir,
                                catalog,
                                int(tspec["cat_no"]),
                                int(tspec["item_id"]),
                                str(tspec["tex_col"]),
                                mod_catalog,
                                tspec.get("mod_ref"),
                                warn_list=gw,
                                slot_label=keys[0],
                            )
                            if found:
                                out_texs.append({"keys": keys, "path": found})
                        except Exception as e:
                            gw.append(f"tex_error {keys[0]}: {e}")
                    print(json.dumps({"ok": True, "parts": out_parts, "texs": out_texs, "warnings": gw}), flush=True)
                else:
                    print(json.dumps({"ok": False, "error": f"unknown worker action: {act}"}), flush=True)
            except Exception as e:
                print(json.dumps({"ok": False, "error": str(e)}), flush=True)
        return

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
        global _IS_SERVER_PROCESS
        _IS_SERVER_PROCESS = True
        # Keep catalog & base preloaded and serve line-delimited JSON requests
        ensure_catalog(abdata, cache_dir)
        ensure_base_female(abdata, cache_dir)
        unitypy_prewarmed = False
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
                if not unitypy_prewarmed and req.get("action") == "list_animations":
                    unitypy_prewarmed = True
                    # Pre-warm isolated child worker processes AFTER startup card + animations list are served.
                    # Do NOT import UnityPy in a thread inside the server process — Python's import lock/GIL
                    # stalls warm cache-hit card requests for ~700 ms while UnityPy initializes.
                    _start_sub_workers(abdata, cache_dir)
            except Exception as e:
                act = req.get("action") if isinstance(locals().get("req"), dict) else None
                sq = req.get("seq", 0) if isinstance(locals().get("req"), dict) else 0
                print(json.dumps({"ok": False, "action": act, "seq": sq, "error": str(e)}), flush=True)


if __name__ == "__main__":
    main()

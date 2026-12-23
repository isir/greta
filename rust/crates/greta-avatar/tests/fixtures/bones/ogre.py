"""Reads Ogre's binary meshes (1.40) and skeletons (1.10): a second reader, against which the one in Rust is checked.

The lengths of the blocks are wrong in places (a submesh says less than it holds, a bone leaves out its name), so this
goes by their kinds."""

import struct
from dataclasses import dataclass, field

import numpy as np

SUBMESH, OPERATION, ASSIGNMENT, TEXTURE_ALIAS = 0x4000, 0x4010, 0x4100, 0x4200
GEOMETRY, DECLARATION, BUFFER = 0x5000, 0x5100, 0x5200
BONE, BONE_PARENT = 0x2000, 0x3000
POSITION, NORMAL, PICTURE = 1, 4, 7
# A bone without a size: the header of its block, handle, place and rotation.
PLAIN_BONE = 6 + 2 + 12 + 16


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, form):
        values = struct.unpack_from("<" + form, self.data, self.at)
        self.at += struct.calcsize("<" + form)
        return values if len(values) > 1 else values[0]

    def text(self):
        end = self.data.index(b"\n", self.at)
        text = self.data[self.at : end].decode("latin1")
        self.at = end + 1
        return text

    def next_kind(self):
        return struct.unpack_from("<H", self.data, self.at)[0] if self.at + 6 <= len(self.data) else None

    def block(self):
        start = self.at
        kind, length = self.take("HI")
        return kind, start + length


@dataclass
class Bone:
    name: str
    place: tuple
    turn: tuple  # x y z w
    size: tuple = (1.0, 1.0, 1.0)
    parent: int | None = None


@dataclass
class Part:
    material: str
    triangles: np.ndarray
    places: np.ndarray = field(default_factory=lambda: np.empty(0))
    normals: np.ndarray = field(default_factory=lambda: np.empty(0))
    picture: np.ndarray = field(default_factory=lambda: np.empty(0))
    weights: list = field(default_factory=list)  # (vertex, bone, weight)


def _geometry(reader, end):
    count, elements, buffers = reader.take("I"), [], {}
    while reader.at < end:
        kind, block_end = reader.block()
        if kind == DECLARATION:
            while reader.at < block_end:
                _, element_end = reader.block()
                elements.append(reader.take("5H"))
                reader.at = element_end
        elif kind == BUFFER:
            number, size = reader.take("2H")
            _, data_end = reader.block()
            buffers[number] = size, reader.data[reader.at : reader.at + size * count]
            reader.at = data_end
        reader.at = block_end

    def values(wanted):
        for source, form, semantic, offset, _ in elements:
            if semantic == wanted:
                size, raw = buffers[source]
                rows = np.frombuffer(raw, "u1").reshape(count, size)[:, offset : offset + 4 * (form + 1)]
                return np.ascontiguousarray(rows).view("<f4").reshape(count, form + 1)
        raise ValueError(f"no element {wanted}")

    return values(POSITION), values(NORMAL), values(PICTURE)


def read_mesh(path):
    reader, parts = Reader(path.read_bytes()), []
    reader.take("H")
    reader.text()
    reader.block()
    reader.take("B")
    while reader.next_kind() is not None:
        kind, end = reader.block()
        if kind != SUBMESH:
            reader.at = end
            continue
        material, _, count, wide = reader.text(), reader.take("B"), reader.take("I"), reader.take("B")
        indices = np.frombuffer(reader.data, "<u4" if wide else "<u2", count, reader.at)
        reader.at += indices.nbytes
        part = Part(material, indices.astype(np.int64).reshape(-1, 3))
        while reader.next_kind() in (GEOMETRY, OPERATION, ASSIGNMENT, TEXTURE_ALIAS):
            kind, end = reader.block()
            if kind == GEOMETRY:
                part.places, part.normals, part.picture = _geometry(reader, end)
            elif kind == ASSIGNMENT:
                part.weights.append(reader.take("IHf"))
            reader.at = end
        parts.append(part)
    return parts


def read_skeleton(path):
    """The bones in the order of their handles, which run from 0."""
    reader, bones = Reader(path.read_bytes()), {}
    reader.take("H")
    reader.text()
    while reader.next_kind() is not None:
        start = reader.at
        kind, end = reader.block()
        if kind == BONE:
            name, handle, place, turn = reader.text(), reader.take("H"), reader.take("3f"), reader.take("4f")
            bones[handle] = Bone(name, place, turn)
            if end - start > PLAIN_BONE:  # the length leaves out the name
                bones[handle].size = reader.take("3f")
            continue
        if kind == BONE_PARENT:
            child, parent = reader.take("2H")
            bones[child].parent = parent
        reader.at = end
    if sorted(bones) != list(range(len(bones))):
        raise ValueError(f"{path}: the handles are not 0 to {len(bones) - 1}")
    return [bones[handle] for handle in range(len(bones))]

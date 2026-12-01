"""Reads native desktop video responses for capture fixtures without text-decoding payloads."""
import json
import struct


def read_exact(source, size):
    """Handles arbitrary OS pipe fragmentation and rejects incomplete responses."""
    data = bytearray()
    while len(data) < size:
        chunk = source.read(size - len(data))
        if not chunk:
            raise EOFError("Truncated native video response")
        data.extend(chunk)
    return bytes(data)


def read_response(source):
    """Decodes metadata and AU bytes while checking the native protocol's allocation bounds."""
    magic, kind, length = struct.unpack("<4sII", read_exact(source, 12))
    if magic != b"ODV2":
        raise ValueError("Invalid native video protocol")
    if kind == 0:
        if length > 65536:
            raise ValueError("Control response exceeds limit")
        return json.loads(read_exact(source, length))
    if kind == 2:
        if not 64 <= length <= 64 + 256 * 256 * 8:
            raise ValueError("Invalid cursor size")
        width, height, epoch, thermal, count = struct.unpack("<IIQII", read_exact(source, 24))
        revision, x, y, cw, ch, hx, hy, visible, size = struct.unpack("<QiiIIIIII", read_exact(source, 40))
        if count or visible > 1 or cw > 256 or ch > 256 or size != length - 64 or (size and (size != cw * ch * 8 or hx >= cw or hy >= ch)):
            raise ValueError("Invalid cursor metadata")
        data = read_exact(source, size)
        return dict(result=dict(packets=[], sourceWidth=width, sourceHeight=height, epoch=epoch, thermalStatus=thermal,
                                cursor=dict(revision=revision, x=x, y=y, width=cw, height=ch, hotspotX=hx, hotspotY=hy,
                                            visible=bool(visible), rgba=data[:size // 2], invert=data[size // 2:])))
    if kind != 1 or not 24 <= length <= 8 * 1024 * 1024 + 24 + 24:
        raise ValueError("Invalid native video response kind or size")
    width, height, epoch, thermal, count = struct.unpack("<IIQII", read_exact(source, 24))
    remaining, total = length - 24, 0
    if count > 1 or count * 24 > remaining:
        raise ValueError("Invalid native video packet count")
    packets = []
    for _ in range(count):
        if remaining < 24:
            raise ValueError("Truncated native video packet header")
        sequence, pts, flags, size = struct.unpack("<QQII", read_exact(source, 24))
        remaining -= 24
        if flags > 1 or size == 0 or size > remaining or total + size > 8 * 1024 * 1024:
            raise ValueError("Invalid native video packet size or flags")
        packets.append(dict(data=read_exact(source, size), sequence=sequence, ptsUs=pts, keyFrame=flags == 1))
        remaining -= size
        total += size
    if remaining:
        raise ValueError("Unexpected native video trailing bytes")
    return dict(result=dict(packets=packets, sourceWidth=width, sourceHeight=height,
                            epoch=epoch, thermalStatus=thermal))

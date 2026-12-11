"""Bind MDK's application-name lookup to the FVP owner instead of the broken NDK API."""
import struct
import sys
from pathlib import Path

SYSTEM_LOOKUP = b"OH_NativeBundle_GetCurrentApplicationInfo"
OWNER_LOOKUP = b"FV_NativeBundle_GetCurrentApplicationInfo"


# Computes the ELF System V symbol hash used by the existing dynamic table.
def elf_hash(name):
    value = 0
    for byte in name:
        value = (value << 4) + byte
        high = value & 0xF0000000
        value = (value ^ (high >> 24)) & ~high
    return value


# Retargets one undefined import without changing code, relocations or license checks.
def prepare(source, destination):
    data = bytearray(Path(source).read_bytes())
    if data[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError("MDK must be a little-endian ELF64 library")
    section_offset = struct.unpack_from("<Q", data, 40)[0]
    section_size, section_count = struct.unpack_from("<HH", data, 58)
    if section_size != 64 or section_count == 0:
        raise ValueError("MDK section headers are unavailable")
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, section_offset + index * 64)
                for index in range(section_count)]
    symbols = [section for section in sections if section[1] == 11]
    if len(symbols) != 1 or symbols[0][9] != 24:
        raise ValueError("MDK must contain one ELF64 dynamic symbol table")
    symbols = symbols[0]
    strings = sections[symbols[6]]
    names = []
    imported = []
    for index in range(symbols[5] // 24):
        name_offset, _, _, section, _, _ = struct.unpack_from("<IBBHQQ", data, symbols[4] + index * 24)
        start = strings[4] + name_offset
        end = data.index(0, start, strings[4] + strings[5])
        name = bytes(data[start:end])
        names.append(name)
        if name == SYSTEM_LOOKUP:
            if section != 0:
                raise ValueError("The MDK bundle lookup must be an undefined import")
            imported.append((index, start, end))
    if len(imported) != 1 or OWNER_LOOKUP in names:
        raise ValueError("The expected unmodified MDK bundle import was not found exactly once")
    index, start, end = imported[0]
    if len(SYSTEM_LOOKUP) != len(OWNER_LOOKUP):
        raise ValueError("The replacement import must preserve the ELF layout")
    data[start:end] = OWNER_LOOKUP
    names[index] = OWNER_LOOKUP
    for section in sections:
        if section[1] == 0x6FFFFFF6 and section[6] == sections.index(symbols):
            first_hashed = struct.unpack_from("<I", data, section[4] + 4)[0]
            if index >= first_hashed:
                raise ValueError("The undefined MDK import unexpectedly participates in GNU hashing")
        if section[1] != 5 or section[6] != sections.index(symbols):
            continue
        buckets_count, chains_count = struct.unpack_from("<II", data, section[4])
        if not buckets_count or chains_count != len(names) or section[5] != 8 + 4 * (buckets_count + chains_count):
            raise ValueError("The MDK System V hash table is invalid")
        buckets, chains = [0] * buckets_count, [0] * chains_count
        for symbol in range(1, len(names)):
            bucket = elf_hash(names[symbol]) % buckets_count
            chains[symbol] = buckets[bucket]
            buckets[bucket] = symbol
        struct.pack_into(f"<{buckets_count + chains_count}I", data, section[4] + 8, *buckets, *chains)
    output = Path(destination)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(data)


if __name__ == "__main__":
    prepare(*sys.argv[1:])

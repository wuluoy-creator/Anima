import re
import struct
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_STORED, ZipFile

machines = {"arm64-v8a": 183, "x86_64": 62}
required_libraries = {"libflutter.so", "libanima_bridge.so"}

with ZipFile(sys.argv[1]) as apk, TemporaryDirectory() as tmp:
    libraries = {}
    for entry in apk.infolist():
        match = re.fullmatch(r"lib/([^/]+)/([^/]+\.so)", entry.filename)
        if match:
            abi, name = match.groups()
            libraries.setdefault(abi, {})[name] = entry
    if libraries.keys() != machines.keys():
        sys.exit(f"Unexpected native ABIs: {sorted(libraries)}")
    scratch = Path(tmp) / "library.so"
    for abi, abi_libraries in sorted(libraries.items()):
        if not required_libraries.issubset(abi_libraries):
            sys.exit(f"Missing native library for {abi}")
        for name, entry in sorted(abi_libraries.items()):
            if entry.compress_type != ZIP_STORED:
                sys.exit(f"{entry.filename}: expected an uncompressed library")
            binary = apk.read(entry)
            if len(binary) < 64 or not binary.startswith(b"\x7fELF\x02\x01"):
                sys.exit(f"{entry.filename}: expected a 64-bit little-endian ELF binary")
            if struct.unpack_from("<H", binary, 18)[0] != machines[abi]:
                sys.exit(f"{entry.filename}: wrong ELF machine for its ABI")
            scratch.write_bytes(binary)
            headers = subprocess.check_output(["readelf", "-lW", scratch], text=True)
            segments = [line.split() for line in headers.splitlines() if line.split()[:1] == ["LOAD"]]
            alignments = [int(segment[-1], 0) for segment in segments]
            if not alignments or any(
                align < 16_384 or (int(segment[1], 16) - int(segment[2], 16)) % 16_384
                for segment, align in zip(segments, alignments, strict=True)
            ):
                sys.exit(f"{entry.filename}: expected every LOAD segment aligned to at least 16 KB")
            print(f"{abi}/{name}: LOAD alignment {', '.join(map(str, alignments))} bytes")

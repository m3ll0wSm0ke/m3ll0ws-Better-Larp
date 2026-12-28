#!/usr/bin/env python3
"""Print how the freshly built programs differ from the ones in the previous release zip.

  python -I compare.py --base Better-Larp-2.0.9.zip --larp larp.exe --launcher larp-launcher.exe
"""
import argparse, struct, zipfile


def cstr(data, at):
    return data[at:data.index(b"\0", at)].decode("ascii", "replace").lower()


def look(data):
    """Size, linker, sections, and the libraries a 64-bit Windows program needs."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    count, opt_size = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
    opt = pe + 24
    if data[:2] != b"MZ" or struct.unpack_from("<H", data, opt)[0] != 0x20B:
        raise SystemExit("not a 64-bit Windows program")
    sections = []
    for i in range(count):
        s = opt + opt_size + 40 * i
        name = data[s:s + 8].rstrip(b"\0").decode("ascii", "replace")
        vsize, va, rsize, raw = struct.unpack_from("<IIII", data, s + 8)
        sections.append((name, vsize, va, rsize, raw))

    def at(rva):
        for _, vsize, va, rsize, raw in sections:
            if va <= rva < va + max(vsize, rsize):
                return rva - va + raw
        raise SystemExit(f"address {rva:#x} is in no section")

    libs = set()
    for index, step, field in ((1, 20, 12), (13, 32, 4)):  # imports, delayed imports
        rva = struct.unpack_from("<I", data, opt + 112 + 8 * index)[0]
        p = at(rva) if rva else None
        while p is not None and struct.unpack_from("<I", data, p + field)[0]:
            libs.add(cstr(data, at(struct.unpack_from("<I", data, p + field)[0])))
            p += step
    return {
        "size": len(data),
        "linker": f"{data[opt + 2]}.{data[opt + 3]}",
        "sections": {n: v for n, v, *_ in sections},
        "libs": libs,
        "rust": b"48a229ceaefd4985c50990b14116b6d856af0985" in data,
    }


def main():
    p = argparse.ArgumentParser()
    for a in ("base", "larp", "launcher"):
        p.add_argument("--" + a, required=True)
    a = p.parse_args()
    with zipfile.ZipFile(a.base) as z:
        pairs = [("engine", z.read("bin/larp.exe"), open(a.larp, "rb").read()),
                 ("launcher", z.read("larp-launcher.exe"), open(a.launcher, "rb").read())]
    for name, old, new in pairs:
        o, n = look(old), look(new)
        code_o, code_n = o["sections"].get(".text", 0), n["sections"].get(".text", 0)
        # Notices show on the run's page.
        print(f"::notice title={name}::size {o['size']} -> {n['size']}, code {code_o} -> {code_n} "
              f"({(code_n / code_o - 1) * 100:+.2f}%), linker {o['linker']} -> {n['linker']}, "
              f"same Rust {o['rust'] and n['rust']}, libraries added {sorted(n['libs'] - o['libs'])}, "
              f"gone {sorted(o['libs'] - n['libs'])}")


main()

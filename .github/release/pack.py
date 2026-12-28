#!/usr/bin/env python3
"""Pack Better Larp from the previous release zip plus freshly built programs.

  python -I pack.py --base Better-Larp-2.0.9.zip --larp larp.exe --launcher larp-launcher.exe \
      --changelog changelog-entry.txt --version 2.0.10 --id 1.20.10 --commit <sha> --out Better-Larp-2.0.10.zip

Everything not built from the public source (artwork, runtimes, multiplayer) is carried over byte for byte.
"""
import argparse, hashlib, json, re, sys, zipfile

SUMS = "bin/SHA256SUMS.txt"


def one(text, old, new):
    if text.count(old) != 1:
        sys.exit(f"expected exactly one {old!r}, found {text.count(old)}")
    return text.replace(old, new)


def check(files):
    """Every file but the sums themselves is listed, with the right hash, and nothing else is."""
    listed = {}
    for line in files[SUMS].decode().splitlines():
        digest, name = line.split("  ", 1)
        listed[name] = digest
    if set(listed) != set(files) - {SUMS}:
        sys.exit(f"sums and files differ: {sorted(set(listed) ^ (set(files) - {SUMS}))}")
    for name, digest in listed.items():
        if hashlib.sha256(files[name]).hexdigest() != digest:
            sys.exit(f"wrong hash: {name}")


def read(path):
    with zipfile.ZipFile(path) as z:
        return {i.filename: z.read(i) for i in z.infolist() if not i.is_dir()}


def main():
    p = argparse.ArgumentParser()
    for a in ("base", "larp", "launcher", "changelog", "version", "id", "commit", "out"):
        p.add_argument("--" + a, required=True)
    a = p.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", a.commit):
        sys.exit("--commit needs the full commit id")
    files = read(a.base)
    check(files)
    order = list(files)
    old = json.loads(files["bin/version.json"])["version"]
    old_shown = re.search(r"Better Larp (\S+) for Windows", files["bin/BUILD.txt"].decode())[1]
    if a.id == old or a.version == old_shown:
        sys.exit("the new version is the same as the base")

    larp, launcher = open(a.larp, "rb").read(), open(a.launcher, "rb").read()
    for name, exe in (("larp", larp), ("launcher", launcher)):
        if exe[:2] != b"MZ" or len(exe) < 5_000_000:
            sys.exit(f"{name}: not a finished Windows program")
    if a.id.encode() not in launcher:
        sys.exit(f"the launcher does not carry version {a.id}")
    files["bin/larp.exe"] = larp
    files["Better-Larp-Launcher.exe"] = files["larp-launcher.exe"] = launcher

    build = files["bin/BUILD.txt"].decode()
    build = one(build, f"Better Larp {old_shown} ", f"Better Larp {a.version} ")
    build = one(build, f"id={old}\n", f"id={a.id}\n")
    build = re.sub(r"(?m)^commit=.*$", f"commit={a.commit}", build)
    files["bin/BUILD.txt"] = build.encode()
    files["bin/version.json"] = one(files["bin/version.json"].decode(), f'"version": "{old}"', f'"version": "{a.id}"').encode()
    readme = one(files["README.txt"].decode(), f"Better Larp {old_shown}\n", f"Better Larp {a.version}\n")
    files["README.txt"] = one(readme, f"tag v{old}\n", f"tag v{a.id}\n").encode()

    entry = open(a.changelog, encoding="utf-8").read().strip().replace("\r\n", "\n")
    if not entry.startswith(f"## {a.version}\n"):
        sys.exit("the changelog entry is for another version")
    log = files["CHANGELOG.txt"].decode()
    files["CHANGELOG.txt"] = one(log, f"## {old_shown}\n", f"{entry}\n\n## {old_shown}\n").encode()

    names = sorted(n for n in files if n != SUMS)
    was = [l.split("  ", 1)[1] for l in files[SUMS].decode().splitlines()]
    names = was if sorted(was) == names else names
    files[SUMS] = "".join(f"{hashlib.sha256(files[n]).hexdigest()}  {n}\n" for n in names).encode()
    check(files)
    with zipfile.ZipFile(a.out, "x", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for n in order:
            z.writestr(n, files[n])
    check(read(a.out))
    print(a.out, len(files), "files", hashlib.sha256(open(a.out, "rb").read()).hexdigest())


main()

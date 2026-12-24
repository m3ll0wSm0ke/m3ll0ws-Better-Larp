"""check_character.py FILE.blend OUT_FOLDER [--blender BLENDER.EXE] : looks at a Blender file before it becomes a character.
Prints one line of JSON: ok, problems, notes, numbers. When it is ok, OUT_FOLDER has the plain version (plain.npz, plain.json).

The file is only ever opened by a Blender of its own: scripts off, no network, the player's settings not used, with a limit on time and
memory. That stops scripts in the file. A file damaged on purpose to break Blender itself is a smaller risk, not none."""
import ctypes, json, os, subprocess, sys, tempfile, shutil
from ctypes import wintypes

MAX_FILE, SECONDS, MEMORY = 200 << 20, 100, 6 << 30
HERE = os.path.dirname(os.path.abspath(__file__))


def bad(*why):
    return {"ok": False, "problems": list(why), "notes": [], "numbers": {}}


def before(path):
    """What can be said without opening it."""
    if not os.path.isfile(path):
        return "The file is not there."
    if not path.lower().endswith(".blend"):
        return "This is not a Blender file (.blend)."
    size = os.path.getsize(path)
    if size > MAX_FILE:
        return f"The file is {size >> 20} MB; at most {MAX_FILE >> 20} MB work. Remove what the character does not need, or use a lighter version."
    with open(path, "rb") as f:
        head = f.read(12)
    if not (head.startswith(b"BLENDER") or head.startswith(b"\x28\xb5\x2f\xfd") or head.startswith(b"\x1f\x8b")):
        return "This is not a real Blender file, whatever its name says."
    return None


class _Basic(ctypes.Structure):
    _fields_ = [("a", ctypes.c_int64), ("b", ctypes.c_int64), ("flags", wintypes.DWORD), ("c", ctypes.c_size_t), ("d", ctypes.c_size_t), ("procs", wintypes.DWORD), ("e", ctypes.c_size_t), ("f", wintypes.DWORD), ("g", wintypes.DWORD)]


class _Limits(ctypes.Structure):
    _fields_ = [("basic", _Basic), ("io", ctypes.c_uint64 * 6), ("proc_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t), ("h", ctypes.c_size_t), ("i", ctypes.c_size_t)]


def job():
    """A Windows job: one process, a memory limit, and it ends with us."""
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateJobObjectW.restype = wintypes.HANDLE
    k.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    k.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    h = k.CreateJobObjectW(None, None)
    lim = _Limits()
    lim.basic.flags, lim.basic.procs, lim.job_memory = 0x2000 | 0x200 | 0x8, 1, MEMORY
    if not h or not k.SetInformationJobObject(h, 9, ctypes.byref(lim), ctypes.sizeof(lim)):
        return None, None
    return k, h


def check(path, out, blender):
    why = before(path)
    if why:
        return bad(why)
    if not os.path.isfile(blender):
        return bad("Blender was not found. It is needed to bring in a model of your own (blender.org, version 4.2 or newer).")
    os.makedirs(out, exist_ok=True)
    work = tempfile.mkdtemp(prefix="character-")
    try:
        env = {k: v for k, v in os.environ.items() if k.upper() in ("SYSTEMROOT", "WINDIR", "PATH", "SYSTEMDRIVE", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE")}
        env.update(TEMP=work, TMP=work, USERPROFILE=work, APPDATA=work, LOCALAPPDATA=work, BLENDER_USER_RESOURCES=work)
        # the options stand before the file's name: Blender takes them in order
        cmd = [blender, "--background", "--factory-startup", "--offline-mode", "--disable-autoexec", os.path.abspath(path), "--python-exit-code", "3",
               "--python", os.path.join(HERE, "read_character.py"), "--", work]
        k, h = job()
        if not h:
            return bad("The safety limits could not be set, so the file was not opened.")
        CREATE_SUSPENDED = 0x4
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env, cwd=work, creationflags=CREATE_SUSPENDED | subprocess.CREATE_NO_WINDOW)
        if not k.AssignProcessToJobObject(h, int(p._handle)):
            p.kill()
            return bad("The safety limits could not be set, so the file was not opened.")
        ctypes.WinDLL("ntdll").NtResumeProcess(wintypes.HANDLE(int(p._handle)))
        try:
            log = p.communicate(timeout=SECONDS)[0].decode("utf-8", "replace")
        except subprocess.TimeoutExpired:
            p.kill()
            p.communicate()
            return bad(f"The file took longer than {SECONDS} seconds to read. Use a lighter version of the model.")
        finally:
            k.CloseHandle(wintypes.HANDLE(h))
        if "--log" in sys.argv:
            sys.stderr.write(log[-3000:])
        try:
            with open(os.path.join(work, "result.json"), encoding="utf-8") as f:
                res = json.load(f)
        except (OSError, ValueError):
            return bad("Blender could not open the file. It may be damaged, or made by a newer Blender.")
        if res["ok"]:
            for n in ("plain.npz", "plain.json"):
                shutil.copyfile(os.path.join(work, n), os.path.join(out, n))
        return res
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    a = sys.argv[1:]
    exe = a[a.index("--blender") + 1] if "--blender" in a else r"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe"
    print(json.dumps(check(a[0], a[1], exe)))

"""test_character_import.py : makes the test files, checks them all, and says what came out as it should not have."""
import glob, os, subprocess, sys, tempfile, json
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_character as c
import numpy as np
B = r"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe"
SAYS = {"bad_norig": "no skeleton", "bad_bones": "left lower arm, right hand", "bad_weights": "do not hang on any bone", "bad_heavy": "triangles", "bad_small": "m tall", "bad_back": "wrong way",
        "bad_lying": "upright", "bad_linked": "other Blender files", "bad_fake": "not a real Blender file", "bad_broken": "could not open"}
with tempfile.TemporaryDirectory() as d:
    r = subprocess.run([B, "--background", "--factory-startup", "--python-exit-code", "3", "--python", os.path.join(c.HERE, "make_test_files.py"), "--", d], capture_output=True, text=True)
    assert r.returncode == 0, r.stdout[-1500:] + r.stderr[-1500:]
    files = sorted(glob.glob(d + "/*.blend")); assert len(files) == 14, files
    with ThreadPoolExecutor(3) as ex:
        res = list(ex.map(lambda f: c.check(f, f[:-6], B), files))
    wrong = 0
    for f, x in zip(files, res):
        n = os.path.basename(f)[:-6]; ok = x["ok"] == n.startswith("good") and SAYS.get(n, "") in " ".join(x["problems"]); left = os.path.exists(f[:-6] + "/plain.npz")
        ok = ok and left == x["ok"]
        if ok and left:
            with np.load(f[:-6] + "/plain.npz") as q: z = dict(q.items())
            j = json.load(open(f[:-6] + "/plain.json"))
            ok = z["T"].max() < len(z["P"]) and np.allclose(z["W"].sum(1), 1, atol=1e-4) and z["B"].max() < len(j["bones"]) and "SKEL_L_Forearm" in j["bones"] and "SKEL_R_Foot" in j["bones"] and len(z["T"]) == 17 * 12
        wrong += not ok; print("ok   " if ok else "WRONG", n, "|", "; ".join(x["problems"] + x["notes"])[:170], x["numbers"] if not ok else "")
    marks = lambda: [x for x in os.listdir(d) if x.startswith("CODE-RAN")]
    ran = [x for x in os.listdir(d) if x.startswith("CODE-RAN")]; print("WRONG code in a file ran" if ran else "ok    no code in a file ran")
    # the same file with scripts allowed (our own, harmless): it must run there, or the line above proves nothing
    subprocess.run([B, "--background", "--factory-startup", "--offline-mode", "--enable-autoexec", d + "/good_code.blend", "--python-expr", "import bpy; bpy.context.view_layer.update()"], capture_output=True)
    print("ok    and it does run when scripts are allowed:" if marks() else "WRONG the code never runs, so the test proves nothing", marks()); wrong += not marks()
print("FAILED" if wrong or ran else "all passed"); sys.exit(bool(wrong or ran))

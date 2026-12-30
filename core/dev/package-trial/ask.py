"""In a container: asks as the desktop app does (apps/desktop/src-tauri/src/packaged.rs), as a person who is no administrator
until they give the password. As on a desktop, another program shows the question (`pkttyagent`, on a terminal of their own).
Without one pkexec would ask by itself, which Ubuntu 24.04's polkit (124) loses: "No session for cookie"."""
import json, os, pty, pwd, re, shutil, subprocess, sys

RPM = shutil.which("rpm") is not None and shutil.which("dnf") is not None
KIND = "rpm" if RPM else "deb"
bad = []


def installed():
    return open("/usr/share/demido-trial/version").read().strip()


def left():
    return [n for n in os.listdir("/var/tmp") if n.startswith("demido-update")]


def ask(name, version, password="trial-password", change=False, go=True):
    """What came of it: how it ended, what it said, and what the person saw."""
    package = bytearray(open(f"/made/{name}.pkg", "rb").read())
    given = {"version": version, "signature": open(f"/made/{name}.pkg.sig").read().strip(), "kind": KIND, "bytes": len(package)}
    if change:
        package[len(package) // 2] ^= 1
    open("/tmp/in", "wb").write(json.dumps(given).encode() + b"\n" + bytes(package))
    os.chmod("/tmp/in", 0o644)
    # The terminal is the person's; what goes in and comes out of the command are pipes, as the app has them.
    inner = f"""
import os, subprocess, sys
ready, tell = os.pipe()
asks = subprocess.Popen(["pkttyagent", "--process", str(os.getpid()), "--notify-fd", str(tell)], pass_fds=[tell])
os.close(tell); os.read(ready, 1)
p = subprocess.Popen(["pkexec", "/usr/bin/demido", "install-update"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open("/tmp/err-{name}", "wb"))
try:
    p.stdin.write(open("/tmp/in", "rb").read()); p.stdin.flush()
except BrokenPipeError: pass
word = p.stdout.readline().decode().strip()
print("WORD", word, flush=True)
if word == "ready" and {go}:
    p.stdin.write(b"go\\n")
try: p.stdin.close()
except BrokenPipeError: pass
print("ENDED", p.wait(), flush=True)
asks.terminate(); asks.wait()
"""
    pid, terminal = pty.fork()
    if pid == 0:
        # Not with `su`: it gives a command it runs a session without a terminal, and then nobody can be asked.
        try:
            who = pwd.getpwnam("person")
            os.initgroups("person", who.pw_gid); os.setgid(who.pw_gid); os.setuid(who.pw_uid)
            os.chdir(who.pw_dir)
            os.execve(sys.executable, ["python3", "-c", inner], {"HOME": who.pw_dir, "USER": "person", "LOGNAME": "person", "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"})
        finally:
            os._exit(99)
    seen, asked, chosen = b"", 0, 0
    while True:
        try:
            more = os.read(terminal, 4096)
        except OSError:
            break
        if not more:
            break
        seen += more
        # Where there are several administrators, polkit asks first whose password it will be.
        which = re.search(rb"Choose identity to authenticate as [^:]*: *$", seen)
        if which and which.end() > chosen:
            chosen = which.end()
            mine = re.findall(rb"(\d+)\. [^\r\n]*\bperson\b", seen)
            os.write(terminal, (mine[-1] if mine else b"1") + b"\n")
        if seen.count(b"assword:") > asked:
            asked += 1
            os.write(terminal, b"\x03" if password is None else password.encode() + b"\n")
    os.waitpid(pid, 0)
    seen = seen.decode(errors="replace")
    ended = re.search(r"ENDED (-?\d+)", seen)
    said = open(f"/tmp/err-{name}", errors="replace").read().strip() if os.path.exists(f"/tmp/err-{name}") else ""
    subprocess.run(["rm", "-f", f"/tmp/err-{name}"])
    return (int(ended.group(1)) if ended else None, said, seen, asked)


def see(what, ok, more=""):
    print(("ok    " if ok else "WRONG ") + what + (f": {more}" if more and not ok else ""), flush=True)
    if not ok:
        bad.append(what)


see("the first is there", installed() == "0.1.0", installed())
code, said, seen, asked = ask("next", "0.2.0", password="not-it")
see("a wrong password installs nothing", code in (126, 127) and installed() == "0.1.0", f"{code} {said} {seen}")
see("the question is in Demido's words", "Demido Studio wants to install its update" in seen, seen)
code, said, seen, asked = ask("next", "0.2.0", change=True)
see("a package changed after it was signed is refused, before Demido is stopped", code == 1 and "changed after" in said and "WORD ready" not in seen and installed() == "0.1.0", f"{code} {said} {seen}")
code, said, seen, asked = ask("old", "0.0.9")
see("an older version is refused", code == 1 and "not newer" in said and installed() == "0.1.0", f"{code} {said} {seen}")
code, said, seen, asked = ask("next", "0.2.0", go=False)
see("an app that goes away installs nothing", code == 1 and installed() == "0.1.0", f"{code} {said} {seen}")
if "--no-net" not in sys.argv:
    code, said, seen, asked = ask("needs", "0.2.0")
    see("what a new version needs is fetched", code == 0 and installed() == "0.2.0" and shutil.which("figlet") is not None, f"{code} {said} {seen}")
    back = ["rpm", "-U", "--nosignature", "--oldpackage", "/tmp/first.rpm"] if RPM else ["dpkg", "-i", "/tmp/first.deb"]
    subprocess.run(back, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
code, said, seen, asked = ask("next", "0.2.0")
see("the update is installed, with the password given once", code == 0 and installed() == "0.2.0" and asked == 1, f"{code} {said} {seen}")
code, said, seen, asked = ask("next", "0.2.0")
see("nothing of the packages stays in /var/tmp", not left(), str(left()))
plain = subprocess.run(["rpm", "-U", "/made/next.pkg"], capture_output=True, text=True) if RPM else None
if plain is not None:
    print("note  rpm by itself, without Demido's way:", plain.stderr.strip() or f"ended {plain.returncode}")
sys.exit(1 if bad else 0)

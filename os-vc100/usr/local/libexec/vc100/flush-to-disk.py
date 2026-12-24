#!/usr/bin/env python3
import fcntl, os, shutil, sqlite3, sys

MEM = "/var/run/vc100-mem"
DISK = "/var/db/vc100"
certs_only = ("--certs-only" in sys.argv) or bool(os.environ.get("AC_PERSIST_DIR"))

if not os.path.isdir(MEM):
    sys.exit(0)
os.makedirs(DISK, mode=0o700, exist_ok=True)

src_db = os.path.join(MEM, "ac.db")
if (not certs_only) and os.path.isfile(src_db):
    with open(os.path.join(DISK, ".flush.lock"), "a") as lk:
        fcntl.flock(lk, fcntl.LOCK_EX)
        tmp_db = os.path.join(DISK, f"ac.db.flush.{os.getpid()}.tmp")
        dst_db = os.path.join(DISK, "ac.db")
        if os.path.exists(tmp_db):
            os.remove(tmp_db)
        src = sqlite3.connect(f"file:{src_db}?mode=ro", uri=True, timeout=15.0)
        dst = sqlite3.connect(tmp_db)
        try:
            src.backup(dst)
        finally:
            dst.close()
            src.close()
        os.chmod(tmp_db, 0o600)
        os.replace(tmp_db, dst_db)
        for suf in ("-wal", "-shm"):
            p = dst_db + suf
            if os.path.exists(p):
                os.remove(p)

for name in os.listdir(MEM):
    if name.endswith(".pem") or name.endswith(".key") or name.endswith(".crt"):
        s = os.path.join(MEM, name)
        d = os.path.join(DISK, name)
        t = d + ".tmp"
        if os.path.isfile(s):
            shutil.copy2(s, t)
            os.chmod(t, 0o600)
            os.replace(t, d)

# 保持磁盘目录属主为 nobody:nobody
import pwd, grp
uid = pwd.getpwnam("nobody").pw_uid
gid = grp.getgrnam("nobody").gr_gid
os.chown(DISK, uid, gid)
for name in os.listdir(DISK):
    p = os.path.join(DISK, name)
    if os.path.isfile(p):
        os.chown(p, uid, gid)
print("vc100 flushed to", DISK)

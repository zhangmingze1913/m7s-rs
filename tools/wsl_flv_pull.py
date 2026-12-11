#!/usr/bin/env python3
"""Minimal HTTP-FLV pull load for WSL loopback profiling.

Usage: wsl_flv_pull.py URL COUNT SECONDS
"""
import socket
import sys
import threading
import time

url = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8180/flv/live/src.flv"
count = int(sys.argv[2]) if len(sys.argv) > 2 else 100
seconds = float(sys.argv[3]) if len(sys.argv) > 3 else 20.0

hostport, path = url.replace("http://", "").split("/", 1)
host, port = hostport.split(":")
host = host.strip("[]")
port = int(port)
path = "/" + path
stop = threading.Event()
stats = {"ok": 0, "failed": 0, "bytes": 0}
lock = threading.Lock()


def worker(index):
    try:
        target_path = path.replace("%d", str(index))
        s = socket.create_connection((host, port), timeout=5)
        req = f"GET {target_path} HTTP/1.1\r\nHost: {hostport}\r\nConnection: keep-alive\r\n\r\n"
        s.sendall(req.encode())
        with lock:
            stats["ok"] += 1
        while not stop.is_set():
            data = s.recv(65536)
            if not data:
                break
            with lock:
                stats["bytes"] += len(data)
        s.close()
    except Exception:
        with lock:
            stats["failed"] += 1


threads = [
    threading.Thread(target=worker, args=(i,), daemon=True) for i in range(count)
]
for t in threads:
    t.start()
time.sleep(seconds)
stop.set()
for t in threads:
    t.join(timeout=2)
print(f"connected={stats['ok']} failed={stats['failed']} bytes={stats['bytes']}")

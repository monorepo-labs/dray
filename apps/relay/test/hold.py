#!/usr/bin/env python3
"""Opens connections to a server's relay address that each stop at one stage,
then waits and prints how long each was held open before the far end closed
it: what a flood holding a server's slots gets.

    hold.py HOST MODE [--count N] [--port 443] [--from 127.0.0.2-127.0.0.9]
            [--connect ADDR] [--token-file F] [--every 25] [--ca ca.pem]
            [--max 900] [--stubborn]

MODE is where each connection stops:

    silent   TCP alone, nothing sent
    hello    a ClientHello, then nothing
    tls      a whole TLS handshake, then nothing
    ws       TLS, the WebSocket upgrade and the token's hello, then nothing
    phone    as ws, then a `live_state` call every --every seconds, as a
             phone's keepalive does; prints each answer's time
    once     as ws, then closes: a phone reconnecting, `ok` when welcomed

--connect dials ADDR in place of HOST's own address, which still names the
server in the hello: a local relay reached from many loopback addresses.

Standard library only, and it reuses probe.py's framing.
"""

import argparse
import base64
import ipaddress
import json
import os
import socket
import ssl
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from probe import frame, now, read_text  # noqa: E402


def sources(spec):
    if not spec:
        return [None]
    first, _, last = spec.partition("-")
    lo, hi = int(ipaddress.ip_address(first)), int(ipaddress.ip_address(last or first))
    return [str(ipaddress.ip_address(i)) for i in range(lo, hi + 1)]


def connect(a, source):
    raw = socket.create_connection((a.connect or a.host, a.port), timeout=30, source_address=(source, 0) if source else None)
    raw.settimeout(None)
    return raw


def upgrade(sock, a, token):
    host = a.host if a.port == 443 else f"{a.host}:{a.port}"
    key = base64.b64encode(os.urandom(16)).decode()
    sock.sendall(
        (
            f"GET / HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        ).encode()
    )
    head = b""
    while b"\r\n\r\n" not in head:
        chunk = sock.recv(1)
        if not chunk:
            raise ConnectionError("closed during upgrade")
        head += chunk
    if not head.startswith(b"HTTP/1.1 101"):
        raise ConnectionError(head.split(b"\r\n")[0].decode())
    sock.sendall(frame(json.dumps({"v": 1, "token": token})))
    welcome = json.loads(read_text(sock))
    if welcome.get("v") != 1:
        raise ConnectionError(f"refused: {welcome}")


def wait_closed(sock, stubborn):
    """Blocks until the far end closes; answers why. A stubborn visitor
    ignores a FIN, as a flood would, and pokes a byte a second under any TLS
    until the socket is really gone."""
    try:
        while sock.recv(65536):
            pass
        if not stubborn:
            return "closed"
    except (ConnectionError, OSError, ssl.SSLError) as e:
        return type(e).__name__
    try:
        while True:
            time.sleep(1)
            socket.socket.send(sock, b"\0")
    except OSError as e:
        return f"FIN ignored, then {type(e).__name__}"


def one(i, a, source, token, ctx, results):
    t0 = time.monotonic()
    stage = "connect"
    try:
        raw = connect(a, source)
        if a.mode == "silent":
            stage = "silent"
            why = wait_closed(raw, a.stubborn)
        elif a.mode == "hello":
            # The hello alone: a memory BIO writes it without ever reading back.
            incoming, outgoing = ssl.MemoryBIO(), ssl.MemoryBIO()
            obj = ctx.wrap_bio(incoming, outgoing, server_hostname=a.host)
            try:
                obj.do_handshake()
            except ssl.SSLWantReadError:
                pass
            raw.sendall(outgoing.read())
            stage = "hello"
            why = wait_closed(raw, a.stubborn)
        else:
            if a.mode == "once":
                raw.settimeout(15)
            sock = ctx.wrap_socket(raw, server_hostname=a.host)
            stage = "tls"
            if a.mode in ("ws", "phone", "once"):
                upgrade(sock, a, token)
                stage = "ws"
            if a.mode == "once":
                sock.close()
                why = "ok"
            elif a.mode == "phone":
                stage = "phone"
                sock.settimeout(30)
                n = 0
                while time.monotonic() - t0 < a.max:
                    time.sleep(a.every)
                    n += 1
                    sent = time.monotonic()
                    sock.sendall(frame(json.dumps({"id": n, "cmd": "live_state", "args": {}})))
                    while json.loads(read_text(sock)).get("id") != n:
                        pass
                    print(
                        f"{now()} conn {i} live_state {n} answered in {(time.monotonic() - sent) * 1000:.0f}ms"
                        f" at {time.monotonic() - t0:.0f}s",
                        flush=True,
                    )
                why = "still up"
            else:
                why = wait_closed(sock, a.stubborn)
    except Exception as e:  # noqa: BLE001 — every failure is one result
        why = f"{type(e).__name__}: {e}"
    held = time.monotonic() - t0
    results.append((i, stage, held, why))
    print(f"{now()} conn {i} from {source or 'default'} stopped at {stage}: held {held:.1f}s, {why}", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("host")
    p.add_argument("mode", choices=["silent", "hello", "tls", "ws", "phone", "once"])
    p.add_argument("--connect", help="the address to dial, HOST staying the name")
    p.add_argument("--count", type=int, default=1)
    p.add_argument("--port", type=int, default=443)
    p.add_argument("--from", dest="source", help="a source address, or a range a-b to spread over")
    p.add_argument("--token-file")
    p.add_argument("--every", type=float, default=25.0)
    p.add_argument("--ca")
    p.add_argument("--max", type=float, default=900.0, help="seconds a phone keeps going")
    p.add_argument("--stubborn", action="store_true", help="ignore a FIN and keep the socket open")
    a = p.parse_args()
    token = open(a.token_file).read().strip() if a.token_file else ""
    ctx = ssl.create_default_context(cafile=a.ca) if a.ca else ssl.create_default_context()
    addrs = sources(a.source)
    results, threads = [], []
    for i in range(a.count):
        t = threading.Thread(target=one, args=(i, a, addrs[i % len(addrs)], token, ctx, results), daemon=True)
        t.start()
        threads.append(t)
    for t in threads:
        t.join()
    held = sorted(r[2] for r in results)
    if held:
        print(f"{now()} {len(held)} connections: held min {held[0]:.1f}s, median {held[len(held) // 2]:.1f}s, max {held[-1]:.1f}s")


if __name__ == "__main__":
    sys.exit(main())

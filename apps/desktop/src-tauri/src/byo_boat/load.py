# Asks this machine's own Dray server, on its local port, what `tend` asks it
# over its address, and prints the answers as one line of JSON: each live
# session's status, how many are settled, and the idle report. Run by the
# provider's exec where that address doesn't answer (#2396). Fails, printing
# nothing, where the server doesn't answer here either.
import base64, json, os, socket, struct, sys

token = open(os.path.expanduser("~/.dray/serve-token")).read().strip()
s = socket.create_connection(("127.0.0.1", int(os.environ["DRAY_PORT"])), 5)
s.settimeout(10)
key = base64.b64encode(os.urandom(16)).decode()
s.sendall(("GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
           "Sec-WebSocket-Key: " + key + "\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
f = s.makefile("rb")
while f.readline().strip():
    pass


def send(value):
    data, mask = json.dumps(value).encode(), os.urandom(4)
    size = bytes([0x80 | len(data)]) if len(data) < 126 else b"\xfe" + struct.pack(">H", len(data))
    s.sendall(b"\x81" + size + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))


def receive():
    text = b""
    while True:
        first, size = f.read(2)
        size &= 127
        if size > 125:
            size = struct.unpack(*((">H", f.read(2)) if size == 126 else (">Q", f.read(8))))[0]
        data, kind = f.read(size), first & 15
        if kind == 8:
            sys.exit(1)
        if kind < 2:
            text += data
            if first & 128:
                return json.loads(text)


def ask(id, cmd, args):
    send({"id": id, "cmd": cmd, "args": args})
    while True:
        frame = receive()
        if frame.get("id") == id:
            return frame


send({"v": int(os.environ["DRAY_PROTOCOL"]), "token": token, "deltas": False})
if "err" in receive():
    sys.exit(1)
live = ask(1, "list_session_index_items", {"archived": False})["ok"]
settled = ask(2, "list_session_index_items", {"archived": True})["ok"]
print(json.dumps({"live": [{"status": row.get("status")} for row in live], "settled": len(settled),
                  "report": ask(3, "machine_idle", None).get("ok")}))

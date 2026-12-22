# Carries dray-serve's port to where a provider's proxy can reach it, for
# Dray (#1993): dray-serve listens on 127.0.0.1 alone, and Agent37's port
# proxy reaches a VM from outside it. Listens on RELAY_PORT on every
# interface and passes each connection to 127.0.0.1:7317 untouched; the
# server's own token still guards it.
import asyncio
import os

RELAY_PORT = int(os.environ.get("DRAY_RELAY_PORT", "7318"))

# Dray's own tests run this against a fake machine that is the test host.
if os.environ.get("DRAY_RELAY_OFF"):
    raise SystemExit


async def pipe(reader, writer):
    try:
        while data := await reader.read(65536):
            writer.write(data)
            await writer.drain()
    except (ConnectionError, OSError):
        pass
    finally:
        writer.close()


async def handle(reader, writer):
    try:
        up_reader, up_writer = await asyncio.open_connection("127.0.0.1", 7317)
    except OSError:
        writer.close()
        return
    await asyncio.gather(pipe(reader, up_writer), pipe(up_reader, writer))


async def main():
    server = await asyncio.start_server(handle, "0.0.0.0", RELAY_PORT)
    async with server:
        await server.serve_forever()


asyncio.run(main())

"""The feeds' host and the downloads' host over TLS, from <site>/<host>/….

serve.py <site> <certs> <log>
"""
import http.server, os, ssl, sys

site, certs, log = sys.argv[1:]
log = open(log, "a", buffering=1)


class Host(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def translate_path(self, path):
        host = (self.headers.get("Host") or "none").split(":")[0]
        return site + "/" + host + os.path.normpath("/" + path.split("?")[0])

    def log_message(self, said, *args):
        log.write(f"{self.log_date_time_string()} {said % args}\n")


server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), Host)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(certs + "/site.crt", certs + "/site.key")
server.socket = tls.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
server.serve_forever()

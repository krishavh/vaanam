#!/usr/bin/env python3
"""fakeai.py PORT: a stand-in for the AI server in window checks. It answers by a word in the question, so a check needs no model."""
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
ANSWERS = [("remove the build", "rm -rf ./vaanam-fake-build"), ("say hello", "echo vaanam-voice-ran"), ("what is a kolam", "# A drawing of dots and one line, made with rice flour."),
           ("two lines", "echo one\necho two"), ("fail", None)]


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, d, code=200):
        b = json.dumps(d).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)

    def do_GET(self):
        self.send({"data": [{"id": "fake"}]})

    def do_POST(self):
        q = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode("utf-8", "replace").lower()
        try:
            said = [m for m in json.loads(q)["messages"] if m.get("role") == "user"][-1]["content"]
        except (ValueError, KeyError, IndexError):
            said = q
        hit = [a for w, a in ANSWERS if w in str(said)] or ["echo no-rule"]
        if hit[0] is None:
            return self.send({"error": {"message": "fake failure"}}, 500)
        if '"stream":true' in q.replace(" ", ""):
            self.send_response(200); self.send_header("Content-Type", "text/event-stream"); self.end_headers()
            self.wfile.write(("data: " + json.dumps({"choices": [{"delta": {"content": hit[0]}}]}) + "\n\ndata: [DONE]\n\n").encode())
        else:
            self.send({"choices": [{"message": {"role": "assistant", "content": hit[0]}, "finish_reason": "stop"}]})


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()

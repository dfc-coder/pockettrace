"""Generate a synthetic HTTP failure with Python auto-instrumentation."""

from threading import Thread

from flask import Flask
from werkzeug.serving import make_server
import requests

app = Flask(__name__)


@app.get("/demo/<item_id>")
def demo(item_id: str):
    return {"error": "synthetic failure"}, 500


server = make_server("127.0.0.1", 0, app)
thread = Thread(target=server.serve_forever)
thread.start()
try:
    response = requests.get(
        f"http://127.0.0.1:{server.server_port}/demo/example-item", timeout=5
    )
    assert response.status_code == 500
finally:
    server.shutdown()
    thread.join()
    server.server_close()

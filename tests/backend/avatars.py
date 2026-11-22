"""Exercise avatar ownership, validation and public offer projections on a disposable API."""

import json
import struct
import sys
import zlib
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4


def png(width, color):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, 1, 8, 2, 0, 0, 0))
        + chunk(b"tEXt", b"Comment\x00private camera note")
        + chunk(b"IDAT", zlib.compress(b"\x00" + color * width))
        + chunk(b"IEND", b"")
    )


def check_avatars(api_url):
    origin = api_url.rstrip("/")
    path = "/api/profile/avatar"
    mutation = {"Origin": origin, "X-CSH-Request": "1"}
    specialist = "local:specialist"
    observer = "local:observer"

    def request(method, route, status=200, *, headers=None, body=None):
        req = Request(origin + route, method=method, headers=headers or {}, data=body)
        try:
            response = urlopen(req, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            data = response.read()
            assert response.status == status, (method, route, response.status, data[:200])
            return response.headers, data

    def login(actor):
        headers, _ = request("POST", "/api/session/local", headers={**mutation, "Content-Type": "application/json"},
                             body=json.dumps({"id": actor}).encode())
        return {**mutation, "Cookie": headers["Set-Cookie"].split(";")[0], "X-CSH-Actor": actor}

    owner = login(specialist)
    other = login(observer)

    def check_projections(photo):
        session = json.loads(request("GET", "/api/session", headers=owner)[1])
        assert session["actor"]["avatarUrl"] == photo
        personas = {item["id"]: item["avatarUrl"] for item in session["localPersonas"]}
        assert personas[specialist] == photo and personas[observer] is None
        sample = json.loads(request("GET", "/api/offers/sample-data-quality")[1])
        assert sample["ownerAvatarUrl"] == photo
        for route, headers in [("/api/offers", {}), ("/api/offers/mine", owner)]:
            offers = json.loads(request("GET", route, headers=headers)[1])
            by_owner = [item for item in offers if item["ownerId"] == specialist]
            assert by_owner and all(item["ownerAvatarUrl"] == photo for item in by_owner)
        assert json.loads(request("GET", "/api/session", headers=other)[1])["actor"]["avatarUrl"] is None

    def write_offer(method, route, fields):
        headers = {**owner, "Content-Type": "application/json", "Idempotency-Key": uuid4().hex}
        return json.loads(request(method, route, headers=headers, body=json.dumps(fields).encode())[1])

    blue = png(3, bytes([32, 80, 240]))
    red = png(3, bytes([240, 32, 64]))
    upload = {**owner, "Content-Type": "image/png"}
    check_projections(None)
    request("PUT", path, 401, headers={**mutation, "X-CSH-Actor": specialist, "Content-Type": "image/png"}, body=blue)
    request("PUT", path, 403, headers={**upload, "Origin": "https://elsewhere.invalid"}, body=blue)
    try:
        first = json.loads(request("PUT", path, headers=upload, body=blue)[1])["avatarUrl"]
        check_projections(first)
        fields = {"title": "Avatar projection", "description": "Draft service", "specialty": "Data",
                  "hourlyRateMicroCcd": 32_000_000, "qualifications": [], "published": False}
        draft = write_offer("POST", "/api/offers", fields)
        assert draft["ownerAvatarUrl"] == first
        headers, image = request("GET", first)
        assert headers.get_content_type() == "image/webp" and image[:4] == b"RIFF" and image[8:12] == b"WEBP"
        assert b"private camera note" not in image
        request("PUT", path, 409, headers={**upload, "X-CSH-Actor": observer}, body=red)
        request("DELETE", path, 409, headers={**other, "X-CSH-Actor": specialist})
        request("PUT", path, 415, headers={**owner, "Content-Type": "image/svg+xml"}, body=b"<svg/>")
        request("PUT", path, 422, headers={**upload, "Content-Type": "image/jpeg"}, body=blue)
        request("PUT", path, 422, headers=upload, body=blue[:20])
        request("PUT", path, 422, headers=upload, body=png(8193, bytes([0, 0, 0])))
        request("PUT", path, 413, headers=upload, body=blue.ljust(5 * 1024 * 1024 + 1, b"\x00"))
        assert json.loads(request("DELETE", path, headers=other)[1]) == {"avatarUrl": None}
        check_projections(first)
        second = json.loads(request("PUT", path, headers=upload, body=red)[1])["avatarUrl"]
        assert first != second
        assert request("GET", second)[1] != image
        request("GET", first, 404)
        check_projections(second)
        updated = write_offer("PUT", "/api/offers/" + draft["id"], {**fields, "expectedRevision": draft["revision"]})
        assert updated["ownerAvatarUrl"] == second
    finally:
        assert json.loads(request("DELETE", path, headers=owner)[1]) == {"avatarUrl": None}
    request("GET", second, 404)
    check_projections(None)


if __name__ == "__main__":
    check_avatars(sys.argv[1])
    print("Avatar ownership, upload validation, replacement, removal and public projections passed.")

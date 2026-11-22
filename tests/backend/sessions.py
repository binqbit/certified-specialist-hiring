"""Exercise identity, revocation and account switches against a running local API."""

import hashlib
import json
import sys
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def check_sessions(api_url, sql=None):
    origin = api_url.rstrip("/")
    mutation = {"X-CSH-Request": "1", "Origin": origin}

    def call(path, expected, *, method="GET", body=None, headers=None):
        request = Request(
            origin + path, method=method,
            data=json.dumps(body).encode() if body is not None else None,
            headers={"Content-Type": "application/json", **(headers or {})},
        )
        try:
            response = urlopen(request, timeout=5)
        except HTTPError as error:
            response = error
        with response:
            assert response.status == expected, (method, path, response.status, expected)
            assert response.headers.get("Cache-Control") == "no-store", (method, path)
            return json.load(response), response.headers

    def login(actor_id, headers=None):
        view, response = call(
            "/api/session/local", 200, method="POST", body={"id": actor_id},
            headers={**mutation, **(headers or {})},
        )
        assert view["actor"]["id"] == actor_id
        cookie, *flags = response["Set-Cookie"].split("; ")
        assert {"Path=/api", "HttpOnly", "SameSite=Strict", "Max-Age=28800"} <= set(flags)
        assert cookie.startswith("csh_session=")
        assert len(bytes.fromhex(cookie.partition("=")[2])) == 32
        return cookie

    session = "/api/session"
    select = session + "/local"
    client = {"id": "local:client"}
    guest, _ = call(session, 200)
    assert guest["actor"] is None and guest["walletNetwork"] is None
    assert {p["id"] for p in guest["localPersonas"]} >= {"local:client", "local:specialist"}
    call("/api/briefs", 401, headers={"X-CSH-Actor": "local:client"})
    call(select, 403, method="POST", body=client)
    call(select, 403, method="POST", body=client, headers={**mutation, "Origin": "https://elsewhere.invalid"})
    call(select, 403, method="POST", body=client, headers={**mutation, "Sec-Fetch-Site": "cross-site"})
    call(select, 403, method="POST", body=client, headers={**mutation, "Host": "workspace.invalid", "Origin": "http://workspace.invalid"})
    call(select, 400, method="POST", body={"id": "wallet:testnet:invented"}, headers=mutation)
    call(select, 422, method="POST", body={**client, "name": "invented"}, headers=mutation)
    first = login("local:client")
    second_browser = login("local:client")
    assert first != second_browser
    view, _ = call(session, 200, headers={"Cookie": first})
    assert view["actor"]["id"] == "local:client"
    view, _ = call(session, 200, headers={"Cookie": first + "; " + first})
    assert view["actor"] is None

    switched = login("local:specialist", {"Cookie": first, "X-CSH-Actor": "local:client"})
    call("/api/briefs", 401, headers={"Cookie": first})
    call("/api/briefs", 409, headers={"Cookie": switched, "X-CSH-Actor": "local:client"})
    call("/api/briefs", 409, method="POST", body={}, headers={**mutation, "Cookie": switched})
    call(session, 409, method="DELETE", headers={**mutation, "Cookie": switched, "X-CSH-Actor": "local:client"})
    call("/api/briefs", 200, headers={"Cookie": switched, "X-CSH-Actor": "local:specialist"})
    view, response = call(session, 200, method="DELETE", headers={**mutation, "Cookie": switched, "X-CSH-Actor": "local:specialist"})
    assert view["actor"] is None
    assert "Max-Age=0" in response["Set-Cookie"].split("; ")
    call("/api/briefs", 401, headers={"Cookie": switched})
    call("/api/briefs", 200, headers={"Cookie": second_browser, "X-CSH-Actor": "local:client"})
    if sql is not None:
        # Use the digest to expire this particular test session even when there are other users.
        digest = hashlib.sha256(bytes.fromhex(second_browser.partition("=")[2])).hexdigest()
        assert sql(
            "UPDATE public.web_sessions SET expires_at=clock_timestamp()-interval '1 second' "
            f"WHERE token_hash=decode('{digest}','hex') RETURNING 1;"
        ) == "1"
        call("/api/briefs", 401, headers={"Cookie": second_browser})
    call(session, 200, method="DELETE", headers={**mutation, "Cookie": second_browser})


if __name__ == "__main__":
    check_sessions(sys.argv[1])
    print("Local sessions, isolation, expiry header, rotation and revocation passed.")

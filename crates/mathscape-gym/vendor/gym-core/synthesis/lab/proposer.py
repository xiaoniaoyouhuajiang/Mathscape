"""Untrusted proposals. A request contains exactly the public task and grammar."""
from dataclasses import dataclass
import http.client
import ipaddress
import os
from typing import Protocol
from urllib.parse import urlsplit

from ..experiment import digest, encode
from .core import Reject, inspect, need, prove, strict_json

RESPONSE_LIMIT = 64 * 1024


class Proposer(Protocol):
    def propose(self, request: dict) -> str:
        """Return JSON text. There is no executable code or proof channel."""
        ...


def request(public, k):
    need(type(k) is int and 1 <= k <= 8, "invalid_k")
    d, obj = inspect(public)
    grammar = {**d.GRAMMAR, "top_k": k,
               "output": 'Return only JSON {"candidates":[...]} with 1 to top_k ranked '
                         'action objects. No other keys, commentary, proof or code.'}
    return strict_json(encode({"public": obj.public(), "grammar": grammar}))


def judge(public, action):
    try:
        return {"status":"accepted", "record":prove(public, action)}
    except Reject as exc:
        return {"status":str(exc)}


def collect(client: Proposer, public, k):
    """The caller retains its own unmodified task. Every valid list entry costs a slot."""
    try:
        text = client.propose(request(public, k))
        need(isinstance(text,str), "invalid_response")
        need(len(text.encode()) <= RESPONSE_LIMIT, "oversize")
        obj = strict_json(text)
        need(type(obj) is dict and set(obj)=={"candidates"}, "invalid_envelope")
        items = obj["candidates"]
        need(type(items) is list and 1 <= len(items) <= k, "invalid_count")
    except Reject as exc:
        return {"request_error":str(exc), "trials":[]}
    except (OSError, http.client.HTTPException, UnicodeError):
        return {"request_error":"transport_error", "trials":[]}
    return {"request_error":None, "trials":[judge(public,a) for a in items]}


@dataclass
class Replay:
    """Frozen synthetic records keyed by the exact public request."""
    responses: dict

    def propose(self, payload):
        key = digest(encode(payload))
        need(key in self.responses, "record_missing")
        return self.responses[key]


class Local:
    """OpenAI-compatible chat over literal loopback HTTP. Explicit opt-in only."""

    def __init__(self):
        try:
            url = urlsplit(os.environ["SYNTH_BASE_URL"])
            model = os.environ["SYNTH_MODEL"]
            port = url.port
            host = ipaddress.ip_address(url.hostname or "")
        except (KeyError, ValueError) as exc:
            raise Reject("configure SYNTH_BASE_URL and SYNTH_MODEL for loopback") from exc
        need(url.scheme=="http" and host.is_loopback and "%" not in str(host)
             and port and not url.query and not url.fragment
             and url.path in ("", "/", "/v1", "/v1/")
             and url.username is None and url.password is None, "invalid_loopback")
        need(bool(model.strip()), "invalid_model")
        self.host, self.port, self.model = str(host), port, model
        self.key = os.environ.get("SYNTH_API_KEY")

    def propose(self, payload):
        body = {"model":self.model, "messages":[{"role":"user","content":encode(payload)}],
                "temperature":0.3, "max_tokens":512, "stream":False}
        headers = {"Content-Type":"application/json"}
        if self.key:
            headers["Authorization"] = f"Bearer {self.key}"
        conn = http.client.HTTPConnection(self.host, self.port, timeout=45)
        try:
            conn.request("POST", "/v1/chat/completions", encode(body).encode(), headers)
            response = conn.getresponse()
            need(response.status == 200, "http_status")
            raw = response.read(RESPONSE_LIMIT+1)
            need(len(raw) <= RESPONSE_LIMIT, "oversize")
            data = strict_json(raw)
            try:
                return data["choices"][0]["message"]["content"]
            except (KeyError, IndexError, TypeError) as exc:
                raise Reject("invalid_response") from exc
        finally:
            conn.close()

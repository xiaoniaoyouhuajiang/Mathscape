"""Direct certificate checks. No row reduction, sampler, hidden state, or solver."""
from .observation import Problem, dot, rational, vector


class InvalidCertificate(ValueError):
    pass


def require(ok, reason):
    if not ok:
        raise InvalidCertificate(reason)


def verify(p: Problem, cert: dict) -> None:
    """Raise on malformed or mathematically invalid certificates, even with -O."""
    require(isinstance(cert, dict), "expected certificate object")
    kind = cert.get("kind")
    keys = {"recoverable": {"kind", "x", "weights", "value"},
            "ambiguous": {"kind", "x", "other"},
            "inconsistent": {"kind", "weights"}}
    require(isinstance(kind, str) and set(cert) == keys.get(kind),
            "unexpected certificate kind or fields")
    try:
        _check(p, cert)
    except InvalidCertificate:
        raise
    except ValueError as exc:
        raise InvalidCertificate(str(exc)) from exc


def _check(p, cert):
    kind = cert["kind"]
    if kind != "inconsistent":
        x = vector(cert["x"], len(p.c))
        require(p.observe(x) == p.y, "first state violates readings")
    if kind == "ambiguous":
        other = vector(cert["other"], len(p.c))
        require(p.observe(other) == p.y, "second state violates readings")
        require(dot(p.c, x) != dot(p.c, other), "target values are equal")
        return
    w = vector(cert["weights"], len(p.y))
    combined = tuple(dot(w, col) for col in zip(*p.A))
    value = dot(w, p.y)
    if kind == "inconsistent":
        require(not any(combined) and value != 0, "not a contradiction")
    else:
        require(combined == p.c, "combination does not reproduce the target")
        require(value == rational(cert["value"]), "incorrect target value")

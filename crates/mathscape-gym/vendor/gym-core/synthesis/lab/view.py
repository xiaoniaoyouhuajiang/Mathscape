"""Small exact-expression formatters, shared by both sets of exercises."""
def term(k, name="", first=True):
    if not k:
        return ""
    sign = ("−" if first else " − ") if k < 0 else ("" if first else " + ")
    scale = "" if name and abs(k)==1 else str(abs(k))
    return sign + scale + name


def linear(k, name, b):
    return (term(k,name) + term(b, first=not k)) or "0"


def form(row, suffix=""):
    out = ""
    for j, c in enumerate(row):
        out += term(c, chr(97+j)+suffix, not out)
    return out or "0"


def signed(n):
    return f"({n})" if n < 0 else str(n)

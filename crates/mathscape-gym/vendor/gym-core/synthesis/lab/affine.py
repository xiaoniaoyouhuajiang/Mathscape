"""Exact affine sequences over Q. Public input L*x[n+1] = M*x[n] + B."""
from dataclasses import dataclass
from fractions import Fraction as Q

from ..experiment import encode
from .view import term, linear, signed
from .core import fields, need, number

TASK = "affine_orbit/v1"
GRAMMAR = {
    "actions": [{"op": "translate", "value": "rational fixed point s, y[n]=x[n]-s"},
                {"op": "drift", "value": "constant step d, y[n]=x[n]-n*d"}],
    "meaning": "L*x[n+1]=M*x[n]+B, x[0]=initial. Give integers or p/q strings.",
}


@dataclass(frozen=True)
class Orbit:
    L: int
    M: int
    B: int
    initial: int
    N: int

    @property
    def a(self):
        return Q(self.M, self.L)

    @property
    def b(self):
        return Q(self.B, self.L)

    def public(self):
        return {"task": TASK, "field": "Q", **vars(self)}


def parse(obj):
    fields(obj, "task", "field", "L", "M", "B", "initial", "N")
    need(obj["task"] == TASK and obj["field"] == "Q", "invalid_problem")
    args = [obj[k] for k in ("L", "M", "B", "initial", "N")]
    need(all(type(x) is int and abs(x) <= 10000 for x in args)
         and args[0] > 0 and 1 <= args[4] <= 64, "invalid_problem")
    return Orbit(*args)


def actions(p):
    if p.a != 1 or not p.b:
        yield {"op": "translate", "value": str(p.b/(1-p.a) if p.a != 1 else 0)}
    if p.a == 1:
        yield {"op": "drift", "value": str(p.b)}


def proposed(action):
    fields(action, "op", "value")
    need(action["op"] in ("translate", "drift"), "unknown_action")
    return action["op"], number(action["value"])


def construct(p, action):
    op, value = proposed(action)
    if op == "translate":
        need(p.a * value + p.b == value, "not_fixed")
        start = p.initial - value
        endpoint = start * p.a**p.N
        result = endpoint + value
        X = {"fixed": str(value)}
        T = {"from": "affine", "to": "geometric", "offset": str(value)}
    else:
        need(p.a == 1 and p.b == value, "wrong_drift")
        start = endpoint = Q(p.initial)
        result = endpoint + p.N * value
        X = {"step": str(value)}
        T = {"from": "affine", "to": "constant", "slope": str(value)}
    return {"X": X, "T": T,
            "target": {"start": str(start), "ratio": str(p.a), "end": str(endpoint)},
            "source": {"N": p.N, "value": str(result),
                       "fixed_point_exists": p.M != p.L or p.B == 0}}


def verify(p, action, proof):
    """Check conjugacy as an identity, then independently iterate the original law."""
    op, v = proposed(action)
    fields(proof, "X", "T", "target", "source")
    target, source = proof["target"], proof["source"]
    fields(target, "start", "ratio", "end")
    fields(source, "N", "value", "fixed_point_exists")
    translated = op == "translate"
    shift, slope = (v, Q(0)) if translated else (Q(0), v)
    key = "fixed" if translated else "step"
    dest = "geometric" if translated else "constant"
    param = "offset" if translated else "slope"
    need(proof["X"] == {key: str(v)}, "wrong_witness")
    need(proof["T"] == {"from": "affine", "to": dest, param: str(v)}, "invalid_transport")
    ratio = Q(p.M, p.L)
    # Substitute x_n=y_n+shift+n*slope and compare both constant and n terms.
    need((p.L-p.M)*slope == 0 and (p.L-p.M)*shift+p.L*slope == p.B
         and (translated or p.L == p.M), "invalid_transport")
    initial = p.initial - shift
    final = initial * ratio**p.N
    need(target == {"start": str(initial), "ratio": str(ratio), "end": str(final)},
         "invalid_target")
    actual = Q(p.initial)
    for _ in range(p.N):
        actual = (p.M * actual + p.B) / p.L
    expected = {"N": p.N, "value": str(actual),
                "fixed_point_exists": p.L != p.M or p.B == 0}
    need(final + shift + slope*p.N == actual and encode(source) == encode(expected),
         "invalid_rebuild")



def rule(p):
    return f"{term(p.L,'xₙ₊₁')} = {linear(p.M,'xₙ',p.B)}"


def statement(p):
    return (f"一台装置起初显示 x₀ = {p.initial}。每按一次按钮，读数按 "
            f"**{rule(p)}** 更新，n 从 0 开始。\n\n"
            f"请写出第 n 次后的读数，算出第 {p.N} 次的结果。"
            "如果可以重设起始值，能让读数一直保持不变吗？请说明理由。")


def hints(p, record):
    start = p.initial
    first = p.a * start + p.b
    t = record["action"]["value"]
    shared = [f"从 {start} 出发，你想先记下哪几次变化？",
              f"从 {start} 到 {first} 只按了一次。如果换个起点，哪些变化会跟着变？"]
    if p.a == 1:
        return shared + [f"在 {rule(p)} 的两边同时减去 {term(p.L,'xₙ')}，剩下什么？",
                         f"换一个起点时，每一步的差还会是 {p.b} 吗？",
                         f"把走过 n 步积累的变化扣掉。试写 yₙ = {linear(1,'xₙ',0)}{term(-p.b,'n',False)}。"]
    return shared + [f"假设按完还显示 s，{rule(p)} 会变成哪条关于 s 的等式？",
                     f"如果找到这样一个数 s，下一次到 s 的带符号距离会变为这次的几倍？",
                     f"试把 {t} 当作新的零点，在更新式两边都减去它对应的那条等式。"]


def review(pair):
    steady, drift = sorted(pair, key=lambda item: item["action"]["op"] != "translate")
    r, d = [parse(item["public"]) for item in (steady, drift)]
    a, b, v = r.a, r.b, r.b/(1-r.a)
    off = r.initial - v
    normalize = f"两边同时除以 {r.L} 后，" if r.L!=1 else ""
    const = steady["proof"]["source"]["value"]
    moving = drift["proof"]["source"]["value"]
    left, right = steady["id"], drift["id"]
    return f"""### 读数的零点能不能选得更好？　{left} 与 {right}

**R　先看装置做了什么。** 两次都从 {r.initial} 出发。{left} 的规则为 {rule(r)}，{right} 为 {rule(d)}。{normalize}前者每次乘 {a} 再加 {signed(b)}，后者每次只加 {signed(b)}。

**X　找到一个不会变的参照值。** 看 {left}。每次都多出常数 {b}，能不能找另一条满足相同规则的式子，把它减掉？如果按完仍显示 s，就有 s = {linear(a,'s',b)}。解得 s = {v}。它给我们选了一个新零点。

**T　改看相对零点的偏差。** 写成 yₙ = {linear(1,'xₙ',-v)}，回去时 xₙ = {linear(1,'yₙ',v)}。减去不动点满足的等式，常数项刚好抵消。

**D　沿新规则走。** y₀ = {off}，yₙ₊₁ = {term(a,'yₙ')}，所以 yₙ = {signed(off)} × {signed(a)}ⁿ。每步乘数都一样。

**回到原读数。** {left} 得到 xₙ = {signed(off)} × {signed(a)}ⁿ{term(v,first=False)}，因此 x 的第 {r.N} 项为 **{const}**。代 n = 0 得到 {r.initial}，再按一次得到 {a*r.initial+b}。

**只换一个系数，哪里断了？** 在 {right} 中若还想找固定零点，就要有 s = {linear(1,'s',b)}，这要求 {b} = 0，矛盾。任意常数平移都会留下这个增量。

**另一个 X 和 T。** 零点跟着时间移动，扣去走了 n 步累计的 {term(b,'n')}。于是 yₙ = xₙ{term(-b,'n',False)} 始终为 {d.initial}。加回去得到 xₙ = {d.initial}{term(b,'n',False)}，第 {d.N} 次是 **{moving}**。

**留给你改一道。** 如果还保留 {right} 的乘数，只改常数，怎样让每个起点都保持不动？
"""

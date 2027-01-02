"""A connected four-channel system with pairwise sum observations."""
from hashlib import sha256
from itertools import combinations, permutations

from .observation import Problem

N = 4
EDGES = tuple(combinations(range(N), 2))


def row(edge):
    return tuple(int(i in edge) for i in range(N))


def endpoints(r):
    ids = tuple(i for i, x in enumerate(r) if x == 1)
    if len(ids) != 2 or row(ids) != r:
        raise ValueError("expected a pair sum in four variables")
    return ids


def connected(edges):
    reached = {0}
    for _ in range(N - 1):
        for i, j in edges:
            if i in reached or j in reached:
                reached.update((i, j))
    return len(reached) == N


def graphs():
    for count in range(N - 1, len(EDGES) + 1):
        for edges in combinations(EDGES, count):
            if connected(edges):
                yield edges


def canonical(edges, target):
    """Quotient by simultaneous vertex relabeling. Keep the new edge marked."""
    def key(perm):
        def code(edge):
            i, j = sorted(perm[k] for k in edge)
            return f"{i}{j}"
        return ".".join(sorted(map(code, edges))) + "+" + code(target)
    return min(key(perm) for perm in permutations(range(N)))


def sample(seed, edges):
    # Keep readings fixed across all candidate extra sensors on this graph.
    # Use an explicit byte encoding so replay doesn't depend on Python's RNG.
    label = ".".join(f"{i}{j}" for i, j in edges)
    digest = sha256(f"pairs/v1/{seed}/{label}".encode()).digest()
    latent = tuple(10 + b % 81 for b in digest[:N])
    y = tuple(latent[i] + latent[j] for i, j in edges)
    for target in EDGES:
        if target not in edges:
            yield Problem(tuple(map(row, edges)), y, row(target)), latent


def pair_name(edge):
    return "+".join("abcd"[j] for j in edge)


def statement(p):
    lines = [
        "四个传感通道的固定偏差 a、b、c、d 是有理数，可正可负或为零。",
        "以下仪器各自精确测得两个通道的偏差之和。没有其他已知约束。",
        "",
    ]
    for r, value in zip(p.A, p.y):
        lines.append(f"- {pair_name(endpoints(r))} = {value}")
    goal = pair_name(endpoints(p.c))
    lines.extend(["", f"现在考虑增设一台测量 {goal} 的仪器。"
                  "仅凭已有读数，能否唯一确定它将报告的值？请说明依据。"])
    return "\n".join(lines)


def hints(p):
    existing = [endpoints(r) for r in p.A]
    if not connected(existing) or endpoints(p.c) in existing or len(set(existing)) != len(existing):
        raise ValueError("hints require a connected simple graph and an unobserved pair")
    goal = pair_name(endpoints(p.c))
    return [
        "你想先试什么？",
        f"如果只关心 {goal}，哪些东西可以暂时不求？",
        "两组偏差如果给出完全相同的旧读数，分别会受到哪些限制？",
        "把两个通道之间的一次测量画成一条线，沿线追踪一次改动。",
        "从一个通道增加 t 开始，沿每条线让相邻的改动互相抵消。",
    ]

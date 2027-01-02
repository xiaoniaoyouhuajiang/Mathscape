"""Narration is generated from checked quantities. Names first appear in frame four."""
from fractions import Fraction as Q

from ...domains.observation import dot, vector, wire
from ...discovery.transport import columns, transport
from .. import observation as obs, affine
from ..core import inspect, need
from ..view import form, linear, term, signed
from . import temporal as time
from .temporal import state

TITLES = ("痛点直击","构造因果","孪生反差翻转","事后命名","往二楼看一眼")


def lesson(pair,pain,why,flip,names,up,*,construction=None,contrast=None):
    ids = [z["id"] for z in pair]
    need(all(i in flip for i in ids),"missing_twin_ids")
    texts = [pain, why, flip, "　".join(f"{k} · {v}" for k,v in names.items()), up]
    sources = {z["id"]:{k:v for k,v in z["public"].items() if k not in ("task","field")}
               for z in pair}
    left,right = sources.values()
    different = {k:{ids[0]:left[k],ids[1]:right[k]} for k in left if left[k]!=right[k]}
    data = [{"questions":sources},construction or {},
            {"changed_fields":different,**(contrast or {})},{"roles":names},
            {"proof_files":{i:f"proofs/{i}.json" for i in ids}}]
    return {"ids":ids,"stages":[{"index":i+1,"title":title,"text":texts[i],"data":data[i]}
                               for i,title in enumerate(TITLES)]}


def unfold(pair):
    return tuple((z["id"],inspect(z["public"])[1]) for z in pair)


def signs(v):
    return "、".join(f"{chr(97+i)} = {linear(s,'t',u)}"
                     for i,(s,u) in enumerate(zip(*v)))


def machine(pair):
    (u,p),(v,q) = unfold(pair)
    a,b = p.a,p.b
    s = b/(1-a)
    first = p.a*p.initial+b
    off = p.initial-s
    r,z = [item["proof"]["source"]["value"] for item in pair]
    f = linear(a,"xₙ",b)
    g = linear(a,"s",b)
    return lesson(pair,
        f"从 {p.initial} 出发，按一下变成 {first}。每次先乘 {signed(a)} 再加 {signed(b)}，"
        f"直接往下写，前一次多出的 {signed(b)} 还会继续被乘。怎样让这一项自己消失？",
        f"倒过来想。要把 {signed(b)} 减掉，再找一台规则完全相同的机器。让它一直显示同一个数 s，"
        f"以后每一步都能直接拿它来减。它该从几开始？\n\n"
        f"第一台　xₙ₊₁ = {f}\n\n第二台　s = {g}，算得 s = {s}。\n\n"
        f"两式上下相减，{signed(b)} 和 {signed(b)} 刚好抵消，得到 "
        f"{linear(1,'xₙ₊₁',-s)} = {signed(a)} × ({linear(1,'xₙ',-s)})。"
        f"两台的读数差从 {off} 开始，每次只乘 {signed(a)}。最后把 {signed(s)} 加回去。",
        f"{u} → {v} 只把右边乘 xₙ 的数从 {p.M} 换成 {q.M}。"
        f"{u} 有 xₙ = {signed(off)} × {signed(a)}ⁿ{term(s,first=False)}，"
        f"所以按 {p.N} 次是 {r}。{v} 却要求 s = {linear(1,'s',b)}，"
        f"即 0 = {b}。找不到站着不动的第二台，但每次都多 {signed(b)}，"
        f"扣去累计的 {term(b,'n')} 就一直等于 {p.initial}。"
        f"因此 xₙ = {p.initial}{term(b,'n',False)}，按 {p.N} 次是 {z}。",
        {"R":"原来的仿射递推","D":"相同常数相减后抵消",
         "T":f"平移 yₙ = {linear(1,'xₙ',-s)}，再加回 {signed(s)}",
         "X":f"按需求造出的不动点 s = {s}，另一侧用随时间移动的参照"},
        f"把读数和 1 并排写成列向量。更新矩阵是 [[{a}, {b}], [0, 1]]。"
        f"改看 x−s 后它相似于 diag({a}, 1)。另一侧两个对角数都是 1，"
        f"右上角 {b} 非零，对应一个二阶 Jordan 块。连按 n 次，右上角变成 {term(b,'n')}。",
        construction={"reference":str(s),"same_tail":str(b),"initial_gap":str(off)},
        contrast={"before":p.M,"after":q.M,"answers":[r,z]})


def static_review(pair):
    (u,p),(v,q) = unfold(pair)
    ops = pair[0]["action"]["steps"]
    i,j,k = ops[0]
    dst,_ = transport(p,ops)
    h,x = obs.common_forms(dst)
    w,g = dot(p.A[-1],h),dot(p.A[-1],x)
    z = dot(q.A[-1],x)
    t = (p.y[-1]-g)/w
    target = dot(p.c,x)+t*dot(p.c,h)
    skip = sorted(set(columns(p.A[i]))-set(columns(dst.A[i])))
    names = "、".join(chr(97+j) for j in skip)
    other = tuple(a+b for a,b in zip(x,h))
    need(q.observe(x)==q.observe(other)==q.y and dot(q.c,x)!=dot(q.c,other),"bad_counterexample")
    need(str(target)==pair[0]["proof"]["source"]["value"],"bad_target")
    common = [f"{form(r)} = {d}" for r,d in zip(dst.A[:-1],dst.y[:-1])]
    return lesson(pair,
        f"想知道 {form(p.c)}，第 {i+1} 行却把 {form(p.A[i])} 三个量拧在一起。"
        "能不能让每行只牵着两个量，知道一个就能顺着找另一个？",
        f"想消掉 {names}，第 {j+1} 行刚好也有它。{obs.move(ops[0])}。"
        f"等号右边也要跟着算，{p.y[i]} + ({k}) × ({p.y[j]}) = {dst.y[i]}。"
        "被借用的那一行仍在，随时可以做回去。\n\n先盖住最后一行，只用下面这些关系。"
        f"\n\n{'，'.join(common)}。\n\n暂时写 a = t，顺着连线就有 {signs((h,x))}。"
        "最后一行要做的，就是看 t 还能不能随便换。",
        f"{u} 与 {v} 只换最后一行。{u} 的 {form(p.A[-1])} = {p.y[-1]} "
        f"要求 {linear(w,'t',g)} = {p.y[-1]}，所以 t = {t}，{form(p.c)} = {target}。"
        f"{v} 换成 {form(q.A[-1])} = {q.y[-1]}，只剩 {z} = {z}。\n\n"
        f"别急着说“好像不够”。直接代 0 和 1，得到 {state(x)} 和 {state(other)}。"
        f"两组都给出 {state(q.y)}，目标却是 {dot(q.c,x)} 和 {dot(q.c,other)}。",
        {"R":"先看整行，再看两点间的约束","D":"沿边代入并核对左右两边",
         "T":"可逆行变换把原式改写成局部图","X":f"两组答案的差 {state(h)} 是零空间见证"},
        f"变化量沿求和边变号，沿相减边同号。纯求和图上的奇环会迫使变化为零。"
        f"这里还要看边的符号。{u} 的末行会变化 {w}，{v} 的末行变化 0。这也是可观性的起点。",
        construction={"operation":ops[0],"rows":common,"slope":wire(h),"constant":wire(x)},
        contrast={"states":[wire(x),wire(other)],
                  "edges":{i["id"]:i["proof"]["T"]["constraints"] for i in pair},
                  "graph_mermaid":obs.diagram(pair).split('```')[1].removeprefix("mermaid\n")})


def foundations(kind,pair):
    (u,p),(v,q) = unfold(pair)
    if kind=="index":
        a,b = [z["extra"]["values_from_0"] for z in pair]
        return lesson(pair,
            f"屏幕刚亮就有一个数。按 {p.N} 次时，是在看从左数第几个数？",
            f"把按钮次数写在读数上面。先写 0 对着 {p.initial}，第一次按完才写 1。"
            f"因此按 {p.N} 次要写出含起点在内的 {p.N+1} 个数。",
            f"{u} → {v} 只把每次多出的数从 0 改为 {q.B}。{u} 从任何数出发都不动，"
            f"按 {p.N-1} 和 {p.N} 次都是 {a[-1]}。{v} 每次多 {signed(q.B)}，"
            f"依次显示 {'、'.join(b)}，最后两次是 {b[-2]}、{b[-1]}。任何起点都留不住。",
            {"R":"从 0 编号的递推","D":"每按一次下标加一","T":"扣去 n 步累计的变化再还原",
             "X":"固定参照值在一侧处处可选，另一侧只能改用移动参照"},
            "a=1 时，b=0 对应单位矩阵。b≠0 时是非平凡的 Jordan 块。两个矩阵的特征值相同，反复作用却不同。",
            contrast={"times":list(range(p.N+1)),"values":[a,b]})
    r,s,t = p.y[:3]
    val = r-s+t
    x = (Q(0),r,s-r,val)
    h = (1,-1,1,-1)
    y = tuple(i+j for i,j in zip(x,h))
    expr = f"第一行减第二行再加第三行，左边只剩 a + d，右边是 {r} − {s} + {t} = {val}。"
    if kind=="combination":
        need(all(c["kind"]=="ambiguous" for c in pair[0]["extra"]["coordinates"]),"coordinate")
        return lesson(pair,
            "四个数都抓不准，两个数的和就一定抓不准吗？",
            f"把 a 先填 0，再填 1，顺着三行算下去，得到 {state(x)}、{state(y)}。"
            f"四个位置全变了。要让中间两个数消掉，可以把它们各加一次又减一次。{expr}",
            f"{u} → {v} 没动任何读数，只把 a + d 改问 a + c。前者总是 {val}。"
            f"后者在刚才两组里分别为 {dot(q.c,x)}、{dot(q.c,y)}，相差 2。",
            {"R":"从单个未知量转向目标组合","D":"把三条记录组合起来",
             "T":"把能否恢复改写为能否用原行拼出目标","X":"权重 (1,−1,1) 和变化 (1,−1,1,−1)"},
            "目标落在行空间时，它会消去零空间中的每个扰动。这是行空间与零空间的对偶关系。",
            construction={"states":[wire(x),wire(y)]})
    need(pair[1]["proof"]["source"]["kind"]=="inconsistent","expected_conflict")
    if kind=="redundancy":
        need(p.observe(x)==p.observe(y)==p.y,"bad_redundancy")
        return lesson(pair,
            "最后一行看起来能从前面拼出来，可以直接划掉吗？",
            f"左边拼得出，还要看右边愿不愿意。{expr} 第四行只有也报 {val} 才能划掉。",
            f"{u} → {v} 只把第四行右边的 {val} 改到 {q.y[-1]}。"
            f"{u} 可以填 {state(x)} 或 {state(y)}，所以四个数并不唯一。"
            f"{v} 同时要求 a + d 等于两个不同的数，连一组都填不出来。",
            {"R":"同时看系数矩阵和右端","D":"用同样权重检查左右两边",
             "T":"把第四行减去前三行拼出的等式","X":"制造左边为零的组合，检查右边是否也为零"},
            "冗余与矛盾的区别落在增广矩阵上。若 wᵀA=0 而 wᵀy≠0，就是一份不可解证书。")
    need(all(c["kind"]=="recoverable" for c in pair[0]["extra"]["coordinates"]),"full_rank")
    sol = pair[0]["proof"]["source"]["x"]
    return lesson(pair,
        "前四条已经把每个数都定住了，再来一条就一定也能满足吗？",
        f"用第一行减第二行再加第四行，得到 2a = {r} − {s} + {p.y[3]}。"
        f"算出 a 后沿前三行逐个填，唯一的一组是 {state(sol)}。这套填法对前四个读数换成任何有理数都行。",
        f"{u} → {v} 只多第五行。{expr} 第五行却要 {q.y[-1]}，所以 {v} 无解。"
        "多写一条不会让前四行允许第二组答案，但可以把原来唯一的一组也排除。",
        {"R":"方阵与瘦高矩阵","D":"先求唯一候选，再代入新行","T":"把相容性转成右端必须满足的等式",
         "X":"由前三行拼出的第五行预测"},
        "4×4 满秩表示双射，每个右端恰有一个原像。5×4 列满秩只保证单射，每个右端至多有一个原像。")
def time_review(pair):
    good,bad = sorted(pair,key=lambda z:z["action"]["op"]!="weights")
    (u,p),(v,q) = unfold((good,bad))
    reads = time.stack(p)
    m = len(p.A)
    last = len(p.y)-1
    w = vector(good["action"]["vector"],len(reads.y))
    used = [(i,2*a) for i,a in enumerate(w) if a]
    need(all(abs(f)==1 for _,f in used),"unexpected_scale")
    def combine(values):
        return "".join(((" − " if pos else "−") if f<0 else (" + " if pos else ""))+str(values[i])
                       for pos,(i,f) in enumerate(used))
    right = combine(reads.y)
    lhs = combine([f"({form(row)})" for row in reads.A])
    h = vector(bad["action"]["h"],4)
    proof = bad["proof"]["source"]
    x,z = (vector(proof[k],4) for k in ("x","other"))
    before = good["extra"]["prefixes"][-2]
    r = good["proof"]["source"]["value"]
    def law(s):
        return state([form(row) for row in s.P])
    def table(s):
        stack = time.stack(s)
        return [{"t":k,"sums":[form(v) for v in stack.A[k*m:(k+1)*m]],
                 "readings":wire(y)} for k,y in enumerate(s.y)]
    data = {u:table(p), v:table(q)}
    changes = time.observe(p,h)
    j = next(i for i,y in enumerate(changes) if any(y))
    return lesson([good,bad],
        f"两台机器连每轮的读数都一样。要找的是最初的 a。多按一次，究竟是多知道了一件事，还是把旧话又说了一遍？",
        "给四个起始位置贴上 a、b、c、d。先只挪标签，不急着填数字。"
        f"第一台按一下排成 {law(p)}，所以第一格和第二格的和现在读到 {data[u][1]['sums'][0]}。"
        "把每一轮都写回最初的字母。要只留下 a，试着让别的字母一加一减刚好消失。\n\n"
        "再试着瞒过仪器。让 a 少 1，为了不改变 a + b，b 就得多 1。"
        "让 c、d 也一少一多，这样连 b + c 都不变。"
        f"得到 {state(h)}。看看挪过位置以后，这种抵消还能不能保持。",
        f"{u} 和 {v} 只把按钮从 {law(p)} 换成 {law(q)}。"
        f"{u} 在第 {j} 轮就能看出这组差，读数会相差 {state(changes[j])}。"
        f"到第 {last} 轮，2a = {lhs} = {right}，所以 a = {r}。"
        f"再早一轮还不够，例如起点 {state(before['x'])} 和 {state(before['other'])} 在那之前的所有读数都相同。\n\n"
        f"{v} 可以从 {state(x)} 或 {state(z)} 开始。这两组的读数都依次为"
        f"{'、'.join(map(state,q.y))}。每按一次，差从 {state(h)} 变成 {state(time.mv(q.P,h))}，"
        "恰好整体反号。再按一次又回来。无论按多少次，每对读数的变化都抵消，但最初的 a 不同。",
        {"R":"逐轮读数与起始状态","D":"同一位置的更新规则反复使用",
         "T":"把各轮读数叠成 A、AP、AP² 等作用在同一个起点上的方程，再组合回 a",
         "X":"能消去其他字母的权重，以及一直藏在零空间里的特征向量 h"},
        "这就是线性系统的可观性问题。Ah=0 且 Ph=−h，故 APᵗh=(−1)ᵗAh=0。"
        "目标在这个方向上有变化，任何未来读数都不能恢复它。有限轮看不见本身不够推出这句话。",
        construction={"timelines":data}, contrast={"h":wire(h),"change":list(map(wire,changes)),
        "initials":[wire(x),wire(z)],"observations":proof["observations"],"weights":wire(w)})


def review(kind,pair):
    if kind=="time":
        return time.review(pair)
    if kind=="observation":
        return static_review(pair)
    if kind=="affine":
        return machine(pair)
    return foundations(kind,pair)


def hints(kind,item):
    d,p = inspect(item["public"])
    if kind=="time":
        return d.hints(p,item)
    if kind=="affine":
        return [f"先从 {p.initial} 按一次，哪个数每次都会多出来？",
                f"两台机器都按 {affine.rule(p)} 更新。两边上下相减，会消掉哪一段？",
                "如果第二台按完仍是原来的数，就不用每次再算它。能找到这样的起点吗？",
                "把更新前后的读数都写成 s，看这个等式能不能成立。",
                f"若找到 s，就看第一台与 s 的差。若每次只多 {signed(p.b)}，试着扣掉走过 n 步累计的变化。"]
    if kind=="index":
        return [f"屏幕刚亮时的 {p.initial} 对应按了几次？","把按键次数和屏幕读数上下对齐。",
                f"先算 0、1、2 三列，每次读数相差 {p.B}。",
                f"从 0 到 {p.N}，一共要写几列？","把起点换成另一个数。按一次，差会改变吗？"]
    if kind=="tall" and len(p.y)==4:
        return ["第四行的两个字母在哪里还出现过？",
                "第一行减第二行，哪一个字母消掉了？",
                "你已经有了 a − c。第四行告诉你 a + c。合起来能单独留下谁？",
                f"把第一行减第二行再加第四行，得到 2a = {p.y[0]} − {p.y[1]} + {p.y[3]}。",
                "知道 a 后，按前三行的顺序依次算 b、c、d。想一想每步还有别的选择吗？"]
    if kind=="tall":
        return ["先只看前四行。它们容许多少种填法？",
                "第五行是检查之前的答案，还是会让你多出一种填法？",
                "算出第一行减第二行再加第三行，左右两边都算。",
                f"比一比这个结果和第五行的 a + d = {p.y[-1]}。",
                "如果同一对数的和要同时等于两个不同的值，能不能通过重选起点解决？"]
    if kind=="redundancy":
        return [f"先盖住第 {len(p.y)} 行。能提前猜出它应该报多少吗？",
                "第二行里的两个字母，还分别在哪两行出现？",
                "用第一行减第二行，再加第三行。两边一起算。",
                f"算出的右边与最后一行的 {p.y[-1]} 一样吗？",
                "如果一样，分别取 a=0 和 a=1，逐行检查。若不同，能有一组同时满足吗？"]
    if kind=="combination":
        return [f"只问 {form(p.c)}，需要知道每个数吗？","先给 a 填一个数，按顺序补齐另外三个。",
                "把 a 改成另一个数，再算一次。", "试 a=0 和 a=1。看目标跟着变不变。",
                "两次相同还不能保证每次相同。试着把三行相加减，直接留下目标。"]
    hints = obs.hints(p,item)
    hints[-1] += " 先代 0 和 1 比一比。"
    return hints

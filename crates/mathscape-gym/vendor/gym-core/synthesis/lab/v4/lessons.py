"""Five-stage anti-preconception causal reviews for Direction B (duality & tightness).

Zero academic terminology is allowed before Stage 4 (事后命名).
"""
from fractions import Fraction as Q

from ..core import need

TITLES = ("痛点直击", "构造因果", "孪生反差翻转", "事后命名", "往二楼/三楼看一眼")


def tup(xs):
    return "（" + "，".join(str(x) for x in xs) + "）"


def frame_pack(pair, pain, why, flip, names, up, *, construction=None, contrast=None):
    ids = [z["id"] for z in pair]
    need(all(i in flip for i in ids), "missing_twin_ids")
    texts = [pain, why, flip, "　".join(f"{k} · {v}" for k, v in names.items()), up]
    sources = {
        z["id"]: {k: v for k, v in z["public"].items() if k not in ("task", "field", "skin", "goal")}
        for z in pair
    }
    left, right = sources.values()
    different = {k: {ids[0]: left[k], ids[1]: right[k]} for k in left if left[k] != right[k]}
    data = [
        {"questions": sources},
        construction or {},
        {"changed_fields": different, **(contrast or {})},
        {"roles": names},
        {"proof_files": {i: f"proofs/{i}.json" for i in ids}},
    ]
    return {
        "ids": ids,
        "stages": [
            {"index": i + 1, "title": title, "text": texts[i], "data": data[i]}
            for i, title in enumerate(TITLES)
        ],
    }


def quant_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    p_hi = pair[0]["public"]["prices"][2]
    p_lo = pair[1]["public"]["prices"][2]
    delta = str(Q(p_hi) - Q(p_lo))
    q_vec = pair[0]["action"]["q"]
    w_vec = pair[1]["action"]["w"]
    gains = pair[1]["proof"]["source"]["state_payoffs"]
    cost = pair[1]["proof"]["source"]["cost"]
    return frame_pack(
        pair,
        "明天有 4 种可能结果，今天却只有 3 份合约。"
        "未知权重比等式还多一个，根本解不出唯一一套结果权重——这是不是说明第 3 份合约的报价只要看着差不多就行？",
        "别急着硬猜 4 个正数权重，反过来拿前两份合约去拼第 3 份合约的明日兑付！\n\n"
        "买 2 份第 1 号花 2，卖空 1 份第 2 号收 3/2，今天净花 1/2；"
        "明天在 4 种结果下依次拿到 2×(1,1,1,1) − (3,2,1,0) ＝ (-1, 0, 1, 2)。"
        "拿它和第 3 号合约 (1, 0, 1, 2) 对照：后三种结果一模一样，唯独第 1 种结果第 3 号还要多拿 2！"
        "只要第 1 种结果还留有一丝正权重，第 3 号合约今天就绝不能卖到 1/2 或更低。",
        f"{u} → {v} 只把第 3 份合约报价从 {p_hi} 下调了 {delta} 到 {p_lo}。\n\n"
        f"{u} 多出的这 {delta} 刚好给第 1 种结果留出正权重 {q_vec[0]}，"
        f"配出全正权重 {tup(q_vec)}，三份报价全部对齐：任何买卖搭配想在某一种结果下多赚，就必定在另一种结果下亏钱。\n\n"
        f"{v} 一旦退到 {p_lo}，按份数 {tup(w_vec)} 下单（卖空 2 份第 1 号，各买 1 份第 2 号与第 3 号），"
        f"今天净支出为 {cost}，明天在 4 种结果下依次兑付 {tup(gains)}——后三种结果分毫不亏，第 1 种结果白捡 2！",
        {
            "R": "单期多状态不完全市场合约支付矩阵 D 与当前报价向量 p",
            "D": "组合不等式与定价方程两边同乘互锁：pᵀw = qᵀ(Dᵀw)",
            "T": "Farkas / Stiemke 择一对偶：把“找不到严格正状态价格核 q > 0”等价转换为“构造非负支付零成本套利仓位 w”",
            "X": f"一侧是严格正风险中性状态价格测度 q = {tup(q_vec)}，另一侧是复制锁定的套利组合 w = {tup(w_vec)}",
        },
        "这就是量化金融的资产定价基本定理（FTAP）：市场不完全（状态数 S > 资产数 m）时，风险中性测度虽不唯一，"
        "却把新衍生品的无套利价格夹在严格区间内。报价一旦触碰区间边界（1/2），第 1 状态的隐含概率被迫归零，"
        "Farkas 对偶立刻把消失的正概率翻转为一张零成本无风险套利单。",
        construction={"replicating_benchmark": ["-1", "0", "1", "2"], "benchmark_cost": "1/2"},
        contrast={"price_drop": delta, "weights": q_vec, "positions": w_vec, "outcomes": gains},
    )


def network_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    target = pair[0]["public"]["target"]
    br_hi = pair[0]["public"]["edges"][2][2]
    br_lo = pair[1]["public"]["edges"][2][2]
    flow_vec = pair[0]["action"]["f"]
    cut_nodes = pair[1]["action"]["S"]
    cut_cap = pair[1]["proof"]["source"]["cut_capacity"]
    return frame_pack(
        pair,
        f"起点发出的两根管道上限加起来是 {target}，终点收到的两根管道上限加起来也是 {target}。"
        f"只把中间那根横跨连接管缩窄一点，为什么总运量就会卡在 {target} 以下？",
        f"先看节点 1：从起点灌进来的管道上限足有 {pair[0]['public']['edges'][0][2]}，"
        f"可它直接通往终点的管道上限只有 {pair[0]['public']['edges'][3][2]}，多出来的货必须借 1 → 2 这根横管转给节点 2。\n\n"
        "怎样不用穷举所有分流方案，一口咬死谁也运不够？"
        "直接在图上画一个圈，把起点 0 和节点 1 圈在里头，把节点 2 和终点 3 留在外头："
        "由于中间节点不凭空产货，每一份抵达终点的货都至少要从圈里跨到圈外一次！",
        f"{u} → {v} 只把中间横管 1 → 2 的上限从 {br_hi} 改成 {br_lo}。\n\n"
        f"{u} 按五根管道依次输送 {tup(flow_vec)}，每个中间节点进出平衡，稳稳送达 {target}。\n\n"
        f"{v} 里把 {cut_nodes} 划进圈内：从圈内指向圈外的管道只有 0 → 2、1 → 2、1 → 3 三根，"
        f"上限总和变成 {cut_cap}，严格小于 {target}！无论怎么调配分流，总运量永远跨不过 {cut_cap} 这道咽喉。",
        {
            "R": "带容量上限与节点流量守恒的有向输送网络",
            "D": "跨割净流量恒等式：源点净流出 ≡ 正向跨界流量 − 反向回流流量 ≤ 正向割容量",
            "T": "线性规划强对偶 / 最大流最小割定理：将“不存在满足目标的可行流 f”转为“指示势给出容量上界证明”",
            "X": f"一侧是守恒可行流 f = {tup(flow_vec)}，另一侧是阻塞最小割节点集 S = {cut_nodes}（Farkas 0-1 对偶乘子）",
        },
        f"把本组 {u}/{v} 与上一组 D01/D02 并排对照：给圈内节点赋势 1、圈外赋势 0，守恒等式与管道上限线性相加后，"
        "所有内部流量变量恰好全部抵消，只剩“总流量 ≤ 割容量”！"
        "网络最小割指示集 S 与量化套利组合 w 在代数底层完全同构——它们都是同一个 Farkas 择一引理（Ax ≤ b 无解 ⇔ ∃ y ≥ 0, yᵀA = 0, yᵀb < 0）在不同皮肤下的显影。",
        construction={"enclosed_nodes": cut_nodes},
        contrast={"flow": flow_vec, "boundary_limit": cut_cap, "goal_amount": target},
    )


def conflict_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    eq_u = pair[0]["action"]["equality_point"]
    gap_v = pair[1]["proof"]["source"]["gap"]
    tb = pair[1]["proof"].get("traceback") or {}
    used_steps = tb.get("used_steps") or []
    c_step = tb.get("conflict_step")
    recentered = pair[1]["extra"]["recentered_tight_proof"]
    true_min = pair[1]["extra"]["true_minimum"]
    true_pt = recentered["action"]["equality_point"]

    # Extract actual shift parameter and recentered SOS term directly from the certified problem/action.
    lhs_v = pair[1]["public"]["lhs"]
    shift_str = lhs_v.rsplit("a - ", 1)[-1].split(")", 1)[0].strip()
    shift_val = Q(shift_str)
    sos_term = pair[1]["action"]["terms"][0]
    sos_poly = sos_term["poly"].replace("*", "")
    sos_formula = f"({sos_term['weight']})({sos_poly})² + {gap_v}"
    step1_pt = used_steps[0]["sample_equal"] if used_steps else ["1", "1"]
    unreachable = [s["step"] for s in used_steps if not s.get("individually_tight")]

    if c_step is not None and not unreachable:
        step2_pt = used_steps[c_step - 1]["sample_equal"]
        return frame_pack(
            pair,
            "两题已知 a + b ＝ 2，左边都是“前两项平方和”加上“后一个括号的平方”，右边都写着 2。"
            "明明拆开的两小块各自都能取到最小值，为什么合在一起，有一道题却永远摸不到 2？",
            "把两步缩小分开记账：第一步用 a + b ＝ 2 托住 a² + b² ≥ 2，想不留余量必须让 a ＝ b ＝ 1；"
            "第二步把后面那个平方括号直接舍掉（≥ 0），想不留余量必须让括号里自己等于 0。\n\n"
            "如果两步想等于 0 所需的是同一组数字，总下界 2 就能严丝合缝踩实；"
            f"可要是第一步非要 a ＝ 1，第二步非要 a ＝ {shift_str}，同一个字母没法分身，两步的余量就绝不可能同时归零！"
            "此时把 b ＝ 2 − a 代入合并成一个新平方括号，才能露出底下真正垫高了多少。",
            f"{u} → {v} 只把后一个平方括号里的常数从 1 改成 {shift_str}。\n\n"
            f"{u} 里 a − 1 ＝ 0 与 a ＝ b 刚好在 {tup(eq_u)} 会师，两块余量同时归零，左边稳稳取到 2。\n\n"
            f"{v} 里第一步要在 {tup(step1_pt)} 取等，第 {c_step} 步却要在 {tup(step2_pt)} 取等，两处条件正面撞车！"
            f"消去 a 后配方得到 {sos_formula}（即在 {tup(true_pt)} 处才取到真正的最低值 {true_min}），"
            f"左边比 2 永远多垫着一层死活消不掉的正差值 {gap_v}。",
            {
                "R": "带线性等式约束的多项式不等式紧性（Tightness）判定",
                "D": "在有理多项式环 Q[a,b] 中模去理想生成元 (a + b − 2) 并做精确配平方展开",
                "T": "从分步独立放缩切换为联合消元重配方，并用放缩回溯（Relaxation Traceback）剪除冗余支路、定位首个等号冲突步",
                "X": f"精确平方和（SOS）证书与严格正间隙 gap = {gap_v}（及重定心取等点 {tup(true_pt)}）",
            },
            f"“每一步放缩都紧，串起来却变松”是分析放缩与凸优化松弛最常见的结构陷阱。"
            f"证明记录中的 traceback 自动剪除了未参与主链的旁支引理，并在第 {c_step} 步标出取等集交集为空的冲突点——"
            "对应半正定松弛（SDP Relaxation）中的严格松弛间隙（Integrality / Relaxation Gap）。",
            construction={"step1_point": step1_pt},
            contrast={"extra_cushion": gap_v, "true_floor": true_min, "true_minimizer": true_pt,
                      "conflict_step": c_step},
        )

    bad_step = unreachable[0] if unreachable else 2
    b_needed = str(Q(2) - shift_val)
    return frame_pack(
        pair,
        "两题已知 a + b ＝ 2 且两个数都非负，左边都是“前两项平方和”加上“后一个括号的平方”，右边都写着 2。"
        "看起来把后面那个平方括号直接舍掉似乎就能摸到 2，为什么有一道题连后半块自己都压不到 0？",
        "把两步缩小分开记账，同时盯紧“两个数都不小于 0”这条前提：第一步用 a + b ＝ 2 托住 a² + b² ≥ 2，"
        f"想不留余量需要 {tup(step1_pt)}；第二步想把后面的 (a − {shift_str})² 压成 0，需要 a ＝ {shift_str}。\n\n"
        f"可在 a + b ＝ 2 且 a、b 非负的前提下，a 最多只能取到 2——若硬取 a ＝ {shift_str}，b 会被迫变成 {b_needed}（负数），"
        f"直接出界！也就是说，第 {bad_step} 步单独在允许范围内就永远摸不到 0。"
        "把 b ＝ 2 − a 代入合并成一个新平方括号，才能露出底下真正垫高了多少。",
        f"{u} → {v} 只把后一个平方括号里的常数从 1 改成 {shift_str}。\n\n"
        f"{u} 里 a − 1 ＝ 0 与 a ＝ b 刚好在 {tup(eq_u)} 会师，两块余量同时归零，左边稳稳取到 2。\n\n"
        f"{v} 里第 {bad_step} 步想让 (a − {shift_str})² ＝ 0 需要 a ＝ {shift_str}、b ＝ {b_needed}，超出了非负范围，"
        f"单步本身就无法取等！消去 a 后配方得到 {sos_formula}（在 {tup(true_pt)} 处才取到真正的最低值 {true_min}），"
        f"左边比 2 永远多垫着一层死活消不掉的正差值 {gap_v}。",
        {
            "R": "带线性等式与非负边界约束的多项式不等式紧性（Tightness）判定",
            "D": "在有理多项式环 Q[a,b] 中模去理想生成元 (a + b − 2) 并结合非负域核验单步取等可达性",
            "T": "先检验各放缩步在可行域上的单步取等可达性，再切换为联合消元重配方定位严格间隙",
            "X": f"精确平方和（SOS）证书与严格正间隙 gap = {gap_v}（及重定心取等点 {tup(true_pt)}）",
        },
        f"放缩链变松有两种本质不同的原因：一种是每步各自可取等却在交集处撞车，另一种像本变式 {v} 这样，"
        f"第 {bad_step} 步在可行域（a, b ≥ 0, a + b = 2）上单独就无法取等（individually_tight = False）。"
        "证明记录中的 traceback 剪除了旁支引理并区分了“单步不可达”与“多步等号撞车”，对应凸优化松弛中显式边界引起的严格松弛间隙。",
        construction={"step1_point": step1_pt, "unreachable_steps": unreachable},
        contrast={"extra_cushion": gap_v, "true_floor": true_min, "true_minimizer": true_pt,
                  "conflict_step": None, "unreachable_steps": unreachable},
    )


def probe_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    eq_u = pair[0]["action"]["equality_point"]
    ce_pt = pair[1]["action"]["point"]
    lv = pair[1]["proof"]["source"]["lhs_value"]
    rv = pair[1]["proof"]["source"]["rhs_value"]
    traps = pair[1]["extra"]["deceptive_passing_points"]
    return frame_pack(
        pair,
        "遇到高次式子比大小，随手试了 （1，1）、（2，2）、（1，0）、（0，1），左边全都大于或等于右边！"
        "四个常见位置全过关，能不能放心宣布它恒成立？",
        "别只盯大数字和单边角，试着把两个数同时缩小成原来的 1/2！\n\n"
        "右边是三个字母相乘的项（a²b 与 ab²），各缩一半就会变成原来的 1/8；"
        "如果左边全都是四个字母相乘的项（a⁴、b⁴、a²b²），各缩一半就会猛跌成原来的 1/16——"
        "缩小的速度比右边快了一倍，到了 1/2 附近左边就会兜不住底！"
        "要想在小于 1 的地段也稳稳托住右边，左边必须掺进一项只含两个字母相乘的“低空托底项”。",
        f"{u} → {v} 只把左边最后一项从 2*a*b 换成 2*a^2*b^2。两题在 {', '.join(tup(p) for p in traps)} 处统统成立！\n\n"
        f"{u} 靠 2ab 在小数区托底：左减右恰好拆成 (a² − (1/2)ab − (1/2)b²)² + (3/4)(ab − b²)² "
        f"+ ab(a − 1)² + ab(b − 1)²，四块全非负，且在 {tup(eq_u)} 处精准取等。\n\n"
        f"{v} 把 2ab 换成了四次项 2a²b²，一旦代入 {tup(ce_pt)}，左边跌到 {lv}，右边却是 {rv}（{lv} < {rv}），一击推翻！",
        {
            "R": "非负象限 R_≥0 上跨次数多项式不等式的真伪与紧性辨析",
            "D": "在 Q[a,b] 中做带非负生成元（1 与 ab）的平方和展开及精确有理点代入证伪",
            "T": "齐次性/量纲缩放探针（x ↦ λx, λ → 0⁺ 与 λ → +∞）先行扫描次数失配，再转入半正定 Gram 矩阵 LDLᵀ 分解",
            "X": f"一侧是带 ab 权重的四平方 Positivstellensatz/SOS 证书，另一侧是小尺度有理反例点 {tup(ce_pt)}",
        },
        "三楼分析与偏微分方程估计（如 Sobolev / Gagliardo-Nirenberg 不等式）做题前第一件事就是跑缩放探针（Scaling Test）："
        "无约束下最低次数与最高次数必须锁住目标次数（插值凸包），否则 λ → 0⁺ 或 λ → +∞ 必有一端崩塌；"
        "而在满足次数包络时，非负域上的 Positivstellensatz / Lasserre SOS 层级给出了纯代数可核验的精确平方和证书。",
        construction={"small_scale_test": ["1/2", "1/2"]},
        contrast={"refuting_point": ce_pt, "left_at_point": lv, "right_at_point": rv},
    )


def review(pair):
    q = pair[0]["public"]
    if q.get("skin") == "arbitrage":
        return quant_review(pair)
    if q.get("skin") == "flow":
        return network_review(pair)
    if q["assumptions"]:
        return conflict_review(pair)
    return probe_review(pair)

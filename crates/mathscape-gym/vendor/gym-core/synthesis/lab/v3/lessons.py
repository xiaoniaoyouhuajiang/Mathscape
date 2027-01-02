"""Five-stage anti-preconception causal reviews for 2F/3F matrix dynamics.

Academic terminology is strictly withheld until Stage 4 (事后命名).
"""
from fractions import Fraction as Q

from ...domains.observation import wire
from ..core import inspect, need
from . import matrix as mat

TITLES = ("痛点直击", "构造因果", "孪生反差翻转", "事后命名", "往二楼/三楼看一眼")


def col(v):
    return "（" + "，".join(wire(v)) + "）"


def frame_pack(pair, pain, why, flip, names, up, *, construction=None, contrast=None):
    ids = [z["id"] for z in pair]
    need(all(i in flip for i in ids), "missing_twin_ids")
    texts = [pain, why, flip, "　".join(f"{k} · {v}" for k, v in names.items()), up]
    sources = {z["id"]: {k: v for k, v in z["public"].items() if k not in ("task", "field")}
               for z in pair}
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


def jordan_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    p, q = mat.parse(pair[0]["public"]), mat.parse(pair[1]["public"])
    c_val = q.M[0][1]
    t_u = mat.tr(mat.mat(pair[0]["action"]["T"], 3))
    path_u = pair[0]["extra"]["trajectory_4"]
    path_v = pair[1]["extra"]["trajectory_4"]
    need(pair[0]["proof"]["source"]["kind"] == "diagonal" and
         pair[1]["proof"]["source"]["kind"] == "jordan", "expected_jordan_flip")
    return frame_pack(
        pair,
        "每按一次，三格里的数互相加减混洗。想算出连按 n 次后的各格结果，"
        "能不能先挑出三列互不替补的起点，让每一列按完只整体乘同一个倍数，彼此彻底拆开？",
        "先把第三格锁成 0，只看前两格。第一格填 1、其余填 0，按一次变成 （2，0，0），整列恰好翻倍。"
        "再把第三格设为 1，想找一列按完保持原样的起点：第三格一直是 1，"
        "倒推前两格填 （1，-1，-1）（或整体反号），按一次果然丝毫未变。\n\n"
        "现在三列里已经有了两列，只差最后一列：把目光放到第二格，看能不能再找出一列按一次也恰好整体翻倍的起点。",
        f"{u} → {v} 只把第一行第二格从 0 改成 {c_val}。"
        f"{u} 里取 （0，1，0），按一次变成 {col(path_u[1])}，三列起点 "
        f"{'、'.join(col(c) for c in t_u)} 各自只乘 1、2、2，任何起点拆成这三份后连按 n 次都各走各的。\n\n"
        f"{v} 里若硬要整列纯粹乘 2，算出来第二格和第三格都只能填 0，根本凑不够三列各自独立缩放的起点！"
        f"从 （0，1，0） 出发，每按一次第二格自己翻倍成 2ⁿ，同时顺手往第一格塞进 {c_val} 倍的上一轮第二格数值，"
        f"连按 n 次后第一格多出 {c_val if c_val != 1 else ''}n·2ⁿ⁻¹ 这一项，前四步依次为 "
        f"{' → '.join(col(r) for r in path_v)}。",
        {
            "R": "耦合的三维线性演化 xₙ₊₁ = M xₙ",
            "D": "在解耦基下按各自幂次 λⁿ 或二项耦合项 nλⁿ⁻¹ 推进",
            "T": "可逆基变换 x = T z，化为对角形或上三角 Jordan 标准形 J = T⁻¹ M T 后再由 T zₙ 带回原坐标",
            "X": "特征向量基与广义特征向量链 (M − 2I)v₂ = v₁（补齐几何重数缺口）",
        },
        "两台系统的特征多项式同为 (λ − 1)(λ − 2)²，特征值 2 的代数重数都是 2。"
        f"{u} 的几何重数为 2，可相似对角化；{v} 的几何重数塌缩为 1，退化出二阶 Jordan 块。"
        "这就是线性微分/差分方程重根共振项 nλⁿ⁻¹ 与马尔可夫链混合速率阶次突变的代数根源。",
        construction={"anchor_columns": [ wire(t_u[0]), wire(t_u[1]) ], "probe": ["0", "1", "0"]},
        contrast={"trajectories": {u: path_u, v: path_v}},
    )


def transient_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    p, q = mat.parse(pair[0]["public"]), mat.parse(pair[1]["public"])
    burst = q.M[0][1]
    sq_u = pair[0]["extra"]["euclidean_squares"]
    sq_v = pair[1]["extra"]["euclidean_squares"]
    path_v = pair[1]["extra"]["trajectory"]
    ratio = pair[1]["proof"]["source"]["ratio"]
    k = pair[1]["action"]["k"]
    diag_w = pair[1]["extra"]["diagonal_rescue"]["action"]["P"][1][1]
    return frame_pack(
        pair,
        "两格每按一次，第一格自己缩成原来的 3/4，第二格自己缩成原来的 1/2。"
        "既然长期按下去两格终归趋向零，中途两格的平方和会不会也一定一步比一步小？",
        "把起点选在 （0，1），专门盯住第二格往第一格输送的那一笔数。"
        "要是两格各缩各的、互不往来，平方和自然每步缩水。\n\n"
        "可一旦第二格在缩水前先往第一格灌进一大笔倍数，第一格接盘后只按 3/4 慢慢退潮，"
        "而第二格下一步还会继续往里续添——在第二格彻底枯竭之前，第一格攒出的洪峰就会把平方和先顶高上百倍，随后才慢慢归零。",
        f"{u} → {v} 只把第一行第二格从 0 改成 {burst}。两台机器长期按下去都会趋向零。"
        f"{u} 每按一次，平方和固定减少 (7/16)x₁² + (3/4)x₂²，从 （0，1） 出发平方和依次为 "
        f"{' → '.join(sq_u[:4])}，每步严格变小。\n\n"
        f"{v} 同样从 （0，1） 出发，第 1 步跳到 {col(path_v[1])}（平方和 {sq_v[1]}），"
        f"第 {k} 步冲到 {col(path_v[k])}，平方和高达起点的 {ratio} 倍（超过 {q.tau} 倍），"
        f"之后才按 {' → '.join(sq_v[k+1:6])} 一路回落趋零！"
        f"若把第二格尚未倾泻的蓄水量提前算进总账，改按 x₁² + {diag_w}x₂² 计分，{v} 每按一次就又立刻变回严格递减。",
        {
            "R": "谱半径 ρ(M) = 3/4 < 1 的渐近稳定离散线性动力系统",
            "D": "Sylvester 顺序主子式精确核验 I − MᵀM ≻ 0，或精确有理轨迹追踪 + Schur 稳定性判据",
            "T": "从标准欧氏范数 ‖x‖₂² 切换至加权能量度量 xᵀPx，消除坐标倾斜造成的伪暴涨",
            "X": f"触发瞬态放大的输入方向 x₀ = (0, 1)ᵀ 与峰值步数 k = {k}（放大比 {ratio}）",
        },
        "这是深度学习与量化风控最典型的三楼盲区：特征值与谱半径 ρ(M) < 1 只决定无穷远渐近归零，绝不保证有限步欧氏范数单调！"
        f"{v} 是非正规矩阵（MᵀM ≠ MMᵀ），特征向量高度倾斜，伪谱大幅探出单位圆——"
        "对应循环神经网络在稳定谱半径下的梯度瞬态爆炸、流体亚临界转捩，以及均值回归组合收敛前的爆仓回撤。",
        construction={"probe": ["0", "1"]},
        contrast={"square_sums": {u: sq_u[:6], v: sq_v[:6]}, "peak_step": k, "peak_ratio": ratio},
    )


def metric_review(pair):
    u, v = pair[0]["id"], pair[1]["id"]
    p, q = mat.parse(pair[0]["public"]), mat.parse(pair[1]["public"])
    cascade = q.M[0][1]
    sq_u = pair[0]["extra"]["euclidean_squares"]
    sq_v = pair[1]["extra"]["euclidean_squares"]
    sc_u = pair[0]["extra"]["scored_values"]
    sc_v = pair[1]["extra"]["scored_values"]
    path_v = pair[1]["extra"]["trajectory_6"]
    P_u = pair[0]["action"]["P"]
    P_v = pair[1]["action"]["P"]
    return frame_pack(
        pair,
        f"三格各自每步减半，可后一格总往前面猛灌 {q.M[1][2]} 倍余量。"
        f"从 （0，0，1） 出发，原平方和按一下就从 1 跳到 {sq_u[1]}。"
        "怎样配出一套只含平方与两两乘积的正数打分式，让任何非零起点每按一次分数都铁定下降？",
        "为什么直接算眼下的平方和会先涨后跌？因为它漏算了后一格即将倾泻到前一格的库存。\n\n"
        "倒过来立规矩：干脆把某个起点从第 0 步起、往后所有步的平方和全部加总，当成它现在的总分！"
        "既然长期总会归零，这笔总账是个有限正数；更妙的是，按一次按钮后，新总分正好比旧总分少掉眼下第 0 步的平方和 "
        "x₁² + x₂² + x₃²！连系数都不用猜，直接列等式“旧分减新分 ＝ x₁² + x₂² + x₃²”，就能把每一项系数一次性精确解出。",
        f"{u} → {v} 只把第一行第二格从 0 改成 {cascade}。"
        f"{u} 只有第三格灌向第二格（一级传递），从 （0，0，1） 出发原平方和最高到第 1 步的 {sq_u[1]}；"
        f"解出的总分表第一行是 （{'，'.join(P_u[0])}），第一格与后两格互不牵连，总分依次按 "
        f"{' → '.join(sc_u[:4])} 严格下降。\n\n"
        f"{v} 接通了“第三格 → 第二格 → 第一格”两级接力，原平方和在第 2 步 {col(path_v[2])} 暴涨到 {sq_v[2]} 倍！"
        f"尽管原表第一行第三格明明是 0（第三格一步之内并不直接碰第一格），解出的总分表却自动长出了非零隔代交叉项 {P_v[0][2]} x₁x₃，"
        f"把两步之后的接力洪峰提前计入当前总分（{' → '.join(sc_v[:4])}），每按一次严格扣减 x₁² + x₂² + x₃² > 0。",
        {
            "R": "欧氏范数下发生两级瞬态暴涨的三维非正规渐近稳定系统",
            "D": "离散 Lyapunov 方程 P − MᵀPM = I 精确有理求解与 Sylvester 顺序主子式正定核验（P ≻ 0）",
            "T": "平方根度量坐标变换 y = Rx（P = RᵀR），在新视角下将非单调暴涨系统化归为严格欧氏收缩 ‖yₙ₊₁‖₂ < ‖yₙ‖₂",
            "X": "全轨道累计能量势函数 V(x) = ∑ₜ₌₀^∞ ‖Mᵗx‖₂² = xᵀPx（辅助打分构造）",
        },
        "离散 Lyapunov 定理给出了 ρ(M) < 1 ⇔ ∃ P ≻ 0, P − MᵀPM ≻ 0 的充要刻画："
        "瞬态暴涨并未破坏稳定性，只是说明标准欧氏球面与系统真实的不变椭球 xᵀPx ≤ c 严重错位。"
        "在现代控制论、强化学习价值函数（Bellman 不动点）与非凸/加速优化收敛证明中，"
        "“把未来累计损耗定义为当前势函数 X”正是将非单调耦合过程化归为每步严格下降的通用母法。",
        construction={"loss_target": "x₁² + x₂² + x₃²", "probe": ["0", "0", "1"]},
        contrast={
            "square_sums": {u: sq_u[:4], v: sq_v[:4]},
            "scores": {u: sc_u[:4], v: sc_v[:4]},
            "indirect_coupling": {u: P_u[0][2], v: P_v[0][2]},
        },
    )


def review(pair):
    goal = pair[0]["public"]["goal"]
    if goal == "basis":
        return jordan_review(pair)
    if goal == "energy":
        return transient_review(pair)
    return metric_review(pair)

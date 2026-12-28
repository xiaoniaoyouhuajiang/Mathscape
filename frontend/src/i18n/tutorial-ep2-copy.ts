/**
 * Localized narrative, type explanations, and card copy for Tutorial Episode 2
 * ("教程（二）：退化边界与换一种表示" / "Tutorial (2): Degenerate Boundaries & Changing Representations").
 *
 * Lives under `src/i18n/` and resolves dynamically against `getLocale()` so both
 * `zh-CN` and `en` work seamlessly on runtime locale switches.
 */
import { getLocale } from "./core";

const EP2_ZH = {
  meta: {
    title: "教程（二）：退化边界与换一种表示",
    jiaFile: "星港母函数讲义.md",
    yiFile: "灯塔母函数初步.md",
    jiaBook: "《星港母函数讲义》§2.1",
    yiBook: "《灯塔母函数初步》§1.3",
    jiaShort: "星港",
    yiShort: "灯塔",
    provenanceReal: "真实",
    provenanceDerived: "派生",
    provenanceDemo: "演示",
    recapLegendNote: "绿框＝别的材料里见过（线上写清漏掉的退化分支或实收敛域限制）",
  },
  typeNotes: {
    representationCore: {
      name: "表示核",
      code: "RepresentationCore",
      plain: "把一个数学概念落到具体的承载空间（carrier）与许可算子（operations）上，例如用系数函数 $\\mathbb{N} \\to R$ 承载数列，或用形式幂级数环 $R[[X]]$ 承载母函数。",
    },
    representationBinding: {
      name: "表示绑定",
      code: "RepresentationBinding",
      plain: "把一本书的约定卡（局部符号表）连到共享表示核上，逐个说明原书符号对应哪个共享表达式、首项怎么补齐、剥离了什么分析条件。",
    },
    branches: {
      name: "内聚多分支与守卫",
      code: "guards + branches",
      plain: "把同一条定理的常规情形（如 $x \\neq 1$）与退化边界（如 $x = 1$）收进同一个精确说法里，用守卫划分标明互斥完备，不把地图拆成细碎节点。",
    },
    exclusions: {
      name: "排除边界",
      code: "exclusions",
      plain: "明确记录使公式无定义或级数发散的禁区（如 $x = 1$ 代入分母为零的分式、$|x| \\ge 1$ 实级数发散），绝不把禁区伪装成定理的另一条结论分支。",
    },
  },
  tagNotes: {
    newConvention: {
      tag: "新约定",
      text: "阶段二的约定卡升级了「局部符号表」：把这节里的每个核心记号、角色和取值空间都登记清楚，后面的表示绑定才能逐号对照。",
    },
    seenElsewhere: {
      tag: "别的材料里见过",
      text: "就算两本书一条写了退化边界、一条漏了退化边界，学习视图也能认出它们讲的是同一条求和公式，并直接标出漏掉了哪一支。",
    },
  },
  shots: {
    intro: {
      title: "同叫「母函数」，看的不是同一个东西",
      caption: "一门讲形式符号串，一门讲收敛区间上的实函数",
      narration: "欢迎来到教程第二集。这次我们打开两本讲母函数的书：《星港母函数讲义》把母函数看作只比系数的形式幂级数；《灯塔母函数初步》却要求它在实开区间 $(-r, r)$ 内绝对收敛。连同后面的等比求和退化边界，地图怎样把它们连起来而不混淆前提？",
      cardTitle: "阶段二要解决的两件事",
      lines: [
        "《星港母函数讲义》：形式幂级数 $A(x) \\in R[[x]]$，只按系数相等，不谈实数代入收敛",
        "《灯塔母函数初步》：开区间 $(-r, r)$ 上绝对收敛的实函数 $g(t) = \\sum_{m=1}^{\\infty} b_m t^m$",
        "同一个概念「普通母函数」可以落到不同的承载表示核上；同一条求和公式也要分清常规分支与退化边界",
      ],
    },
    spans: {
      title: "先读两本书的原话",
      caption: "原文片段：形式幂级数、有限等比和与收敛边界",
      narration: "先看两本书这一节的原话。留意三处差别：第一，数列从第 0 项还是第 1 项起算；第二，母函数要不要收敛半径 $r > 0$；第三，有限等比求和有没有把公比等于 $1$ 的退化情形写出来。",
      cardTitle: "两本书各一节的原文（Markdown + TeX）",
    },
    localSymbols: {
      title: "约定卡升级：局部符号表",
      caption: "把每本书的记号、角色和定义域先立好档案",
      narration: "切出两节的定义后，两张约定卡先登场。和第一集相比，约定卡里多了一张「局部符号表」：星港登记了 $a_n$、$A(x)$ 和提取系数的算子 $[x^n]$；灯塔登记了从 1 起算的 $b_m$、实函数 $g(t)$ 和收敛半径 $r > 0$。",
      cardTitle: "两张约定卡与局部符号表",
      lines: [
        "星港约定卡：$(a_n)_{n \\ge 0}$ 从第 0 项起算，$A(x) \\in R[[x]]$ 不讨论实数收敛性",
        "灯塔约定卡：$(b_m)_{m \\ge 1}$ 从第 1 项起算，$g(t)$ 定义在开区间 $(-r, r)$ 上",
      ],
    },
    repSeq: {
      title: "第一个表示核：统一数列的承载空间",
      caption: "表示核（六边形）：把 0 起算和 1 起算放进同一个函数空间",
      narration: "两本书还没开始算母函数，底层数列的下标就已经不一样了。地图放上第一个六边形「数列表示核 $\\mathbb{N} \\to R$」，再用两条紫色点划线把两本书的约定卡绑上去：星港从 0 起算直连 $f(n)$；灯塔从 1 起算，在线上注明首项补零 $f(0) = 0$。",
      cardTitle: "数列表示核与两条表示绑定",
      lines: [
        "星港 $a_n \\mapsto f(n)$（$n \\ge 0$ 直接恒等对应）",
        "灯塔 $b_m \\mapsto f(m)$（$m \\ge 1$），显式补齐首项 $f(0) = 0$",
      ],
    },
    repFps: {
      title: "第二个表示核：剥离收敛半径，挂上欠账",
      caption: "升格为形式幂级数时，分析前提不能悄悄丢掉",
      narration: "接着放上第二个六边形「形式幂级数表示核 $R[[X]]$」，自带提取系数 $\\mathrm{coeff}$ 和卷积乘法 $\\mathrm{mul}$。灯塔的实函数 $g(t)$ 绑上来时剥离了 $(-r, r)$ 绝对收敛条件——地图不允许悄悄丢前提，所以把一笔收敛半径的账直接挂在这条绑定线上。",
      cardTitle: "形式幂级数表示核与收敛半径挂账",
      mathlibLine: "对照名称：[mathlib]({url}) 里的 `PowerSeries`（只作命名参照，不代表哪本书更正统）",
    },
    branches: {
      title: "内聚多分支：$x \\neq 1$ 与 $x = 1$ 合住一处",
      caption: "同一个精确说法里写清守卫划分、退化分支与分母禁区",
      narration: "再看有限等比级数求和。如果把 $x \\neq 1$ 和 $x = 1$ 拆成两个孤立节点，地图很快就会碎成一地零件。阶段二把它们收进同一个「有限几何级数求和公式」里：两条守卫互斥且穷尽，$x = 1$ 标为退化边界，在 $x = 1$ 处硬代分式则记入无定义排除项。",
      cardTitle: "一条定理，两支守卫，一处无定义排除",
      evalRegularLabel: "常规分支（x = 2 ≠ 1）",
      evalRegularFormula: "$1 + 2 + 4 + 8 = 15 = \\frac{1 - 2^4}{1 - 2}$",
      evalRegularNote: "走分式闭合式 fraction_form",
      evalDegenerateLabel: "退化边界（x = 1）",
      evalDegenerateFormula: "$1 + 1 + 1 + 1 = 4 = N$",
      evalDegenerateNote: "分式 $\\frac{1 - 1^4}{1 - 1} = \\frac{0}{0}$ 无定义，必须切入退化分支 constant_sum",
    },
    branchAlign: {
      title: "分支感知对齐：谁漏了退化边界，一眼看清",
      caption: "对齐线精确指向覆盖了哪几条分支",
      narration: "有了内部的多分支结构，两本书连上来的对齐线就能精确点名分支了：星港定理 2.1.2 同时覆盖分式分支与退化常数分支，关系是「说的就是它」；灯塔命题 1.3.2 开头写了 $t \\neq 1$，只覆盖常规分式分支，因此是「特例」，线上标明漏写了 $t = 1$ 时和为 $N$。",
      cardTitle: "按分支核对两本书的覆盖范围",
      jiaCoverFmt: "星港定理 2.1.2 → `expresses`（覆盖分支：{branches}）",
      yiCoverFmt: "灯塔命题 1.3.2 → `specializes`（仅覆盖：{branches}；缺少：{lost}）",
    },
    revision: {
      title: "漏填分支覆盖时的审核提醒与修订",
      caption: "v1 笼统写成「说的就是它」→ 提醒未声明分支 → v2 缩窄为「特例」",
      narration: "如果 agent 一开始大意了，把灯塔命题 1.3.2 笼统标成「说的就是它」又没填覆盖分支，系统会自动亮起「未声明分支覆盖」审核提醒。你在审核页点「反馈给 agent」指出灯塔漏了 $t = 1$，v2 就会缩窄为只指向常规分式分支的「特例」。",
      cardTitle: "对齐线的分支修订记录（v1 → v2）",
      v1Note: "目标定理含两条分支，v1 写成完整表达且未填 target_branches，触发「未声明分支覆盖」审核提醒",
      v2Note: "v2 明确 target_branches = [fraction_form]，取代 v1，旧提案留档备查",
      why: "只写 $t \\neq 1$ 分式并不涵盖 $t = 1$ 时和等于 $N$ 的退化边界；缩窄到具体分支后，下游引用才不会在 $t = 1$ 处除零出错。",
    },
    exclusions: {
      title: "形式逆元 vs 实数发散禁区：禁区不是第二分支",
      caption: "形式环里无条件相乘为 1；实变数 $|x| \\ge 1$ 发散属于排除边界",
      narration: "最后看无穷等比级数。在形式幂级数环 $R[[X]]$ 里，$(1 - X)\\sum_{n=0}^{\\infty} X^n = 1$ 逐项相乘恒成立；但代回实数时 $|x| \\ge 1$ 级数发散。注意：发散是没有合法的实数级数和，必须记在「排除边界」里，绝不能写成一条所谓的“等于发散”的结论分支。",
      cardTitle: "形式恒等式与实变数发散禁区",
      jiaCorLine: "星港推论 2.1.3 → `expresses`：陈述 $R[[x]]$ 形式逆元，并显式排除实数 $|x| \\ge 1$ 求值",
      yiRemLine: "灯塔注 1.3.3 → `overlaps_with`：只谈 $|t| < 1$ 实级数极限，受收敛半径挂账约束",
    },
    recap: {
      title: "全图回顾：两个表示核就位，等待跨表示运输",
      caption: "读《灯塔母函数初步》时的学习视图与下一阶段预告",
      narration: "全图拼好了！现在打开《灯塔母函数初步》的学习视图：命题 1.3.2 和注 1.3.3 都标着「别的材料里见过」，并精准提醒一处漏了 $t = 1$ 退化分支、一处限于 $|t| < 1$ 实收敛域，外加绑定线上的 1 笔收敛半径账。两个六边形表示核已经就位，下一阶段就可以在它们之间架设双向运输边了。",
      cardTitle: "读《灯塔母函数初步》时的学习视图",
    },
  },
} as const;

type Ep2Copy = typeof EP2_ZH;

const EP2_EN: {
  meta: Record<keyof Ep2Copy["meta"], string>;
  typeNotes: Record<keyof Ep2Copy["typeNotes"], { name: string; code: string; plain: string }>;
  tagNotes: Record<keyof Ep2Copy["tagNotes"], { tag: string; text: string }>;
  shots: {
    intro: { title: string; caption: string; narration: string; cardTitle: string; lines: readonly string[] };
    spans: { title: string; caption: string; narration: string; cardTitle: string };
    localSymbols: { title: string; caption: string; narration: string; cardTitle: string; lines: readonly string[] };
    repSeq: { title: string; caption: string; narration: string; cardTitle: string; lines: readonly string[] };
    repFps: { title: string; caption: string; narration: string; cardTitle: string; mathlibLine: string };
    branches: {
      title: string; caption: string; narration: string; cardTitle: string;
      evalRegularLabel: string; evalRegularFormula: string; evalRegularNote: string;
      evalDegenerateLabel: string; evalDegenerateFormula: string; evalDegenerateNote: string;
    };
    branchAlign: { title: string; caption: string; narration: string; cardTitle: string; jiaCoverFmt: string; yiCoverFmt: string };
    revision: { title: string; caption: string; narration: string; cardTitle: string; v1Note: string; v2Note: string; why: string };
    exclusions: { title: string; caption: string; narration: string; cardTitle: string; jiaCorLine: string; yiRemLine: string };
    recap: { title: string; caption: string; narration: string; cardTitle: string };
  };
} = {
  meta: {
    title: "Tutorial (2): Degenerate Boundaries & Changing Representations",
    jiaFile: "starport-gf-notes.md",
    yiFile: "lighthouse-gf-intro.md",
    jiaBook: "Starport Generating Functions §2.1",
    yiBook: "Lighthouse Generating Functions §1.3",
    jiaShort: "Starport",
    yiShort: "Lighthouse",
    provenanceReal: "Real",
    provenanceDerived: "Derived",
    provenanceDemo: "Demo",
    recapLegendNote: "Green border = seen elsewhere (edges specify omitted degenerate branch or real convergence radius)",
  },
  typeNotes: {
    representationCore: {
      name: "Representation core",
      code: "RepresentationCore",
      plain: "Grounds a mathematical concept in a concrete carrier and allowed operations—e.g. sequences $\\mathbb{N} \\to R$ or formal power series $R[[X]]$.",
    },
    representationBinding: {
      name: "Representation binding",
      code: "RepresentationBinding",
      plain: "Connects a book's convention card (local symbol table) to a shared representation core, stating symbol mappings, index adaptations, and dropped analytic assumptions.",
    },
    branches: {
      name: "Cohesive branches & guards",
      code: "guards + branches",
      plain: "Keeps a theorem's regular case (e.g. $x \\neq 1$) and degenerate boundary (e.g. $x = 1$) inside one declaration with an explicit guard partition instead of fragmenting the map.",
    },
    exclusions: {
      name: "Exclusions",
      code: "exclusions",
      plain: "Records undefined or divergent regions explicitly (e.g. dividing by zero at $x = 1$, or real divergence for $|x| \\ge 1$) instead of pretending they are valid theorem branches.",
    },
  },
  tagNotes: {
    newConvention: {
      tag: "New convention",
      text: "Convention cards include a Local Symbol Table recording each symbol's role and domain so representation bindings can map them one by one.",
    },
    seenElsewhere: {
      tag: "Seen in another material",
      text: "Even when one book states the degenerate case and the other omits it, the learning view recognizes the shared formula and flags the missing branch.",
    },
  },
  shots: {
    intro: {
      title: "Same name \"generating function\", different carriers",
      caption: "Formal coefficient streams vs. convergent real functions",
      narration: "Welcome to Episode 2. Here Starport treats generating functions as formal power series comparing coefficients only, whereas Lighthouse requires absolute convergence on $(-r, r)$. How does the map link both—plus degenerate geometric sums—without mixing assumptions?",
      cardTitle: "Two problems solved here",
      lines: [
        "Starport: formal power series $A(x) \\in R[[x]]$, compared purely by coefficients with no real convergence requirement",
        "Lighthouse: real function $g(t) = \\sum_{m=1}^{\\infty} b_m t^m$ absolutely convergent on $(-r, r)$",
        "One shared concept can inhabit multiple representation cores, and one theorem can hold both regular and degenerate branches",
      ],
    },
    spans: {
      title: "Read both passages first",
      caption: "Source spans: formal power series, finite geometric sums, and convergence boundaries",
      narration: "Notice three differences in the two excerpts: whether sequences start at 0 or 1, whether a convergence radius $r > 0$ is required, and whether the finite geometric sum handles the $x = 1$ degenerate case.",
      cardTitle: "Original excerpts from both books (Markdown + TeX)",
    },
    localSymbols: {
      title: "Upgraded convention card: local symbol table",
      caption: "Cataloging each book's symbols, roles, and domains first",
      narration: "After extracting definitions, both convention cards appear with Local Symbol Tables: Starport registers $a_n$, $A(x)$, and $[x^n]$; Lighthouse registers 1-based $b_m$, real $g(t)$, and radius $r > 0$.",
      cardTitle: "Two convention cards & local symbol tables",
      lines: [
        "Starport: $(a_n)_{n \\ge 0}$ is 0-based; $A(x) \\in R[[x]]$ makes no real convergence claim",
        "Lighthouse: $(b_m)_{m \\ge 1}$ is 1-based; $g(t)$ is defined on $(-r, r)$",
      ],
    },
    repSeq: {
      title: "First representation core: unified sequence carrier",
      caption: "Representation core (hexagon): placing 0-based and 1-based sequences in one space",
      narration: "Before forming generating functions, the sequences already differ in origin. The map introduces the Sequence Representation Core $\\mathbb{N} \\to R$ and binds both convention cards: Starport maps directly, while Lighthouse pads $f(0) = 0$ explicitly.",
      cardTitle: "Sequence core & two representation bindings",
      lines: [
        "Starport: $a_n \\mapsto f(n)$ ($n \\ge 0$, identity correspondence)",
        "Lighthouse: $b_m \\mapsto f(m)$ ($m \\ge 1$), explicitly padding $f(0) = 0$",
      ],
    },
    repFps: {
      title: "Second representation core: stripping convergence, attaching an open check",
      caption: "Promoting to formal power series without silently dropping analytic hypotheses",
      narration: "Next comes the Formal Power Series core $R[[X]]$ with $\\mathrm{coeff}$ and convolution $\\mathrm{mul}$. Binding Lighthouse's analytic $g(t)$ drops absolute convergence on $(-r, r)$, so the map attaches an open check directly to that binding edge.",
      cardTitle: "Formal power series core & convergence check",
      mathlibLine: "Baseline name: `PowerSeries` in [mathlib]({url}) (naming reference only; neither book is treated as more canonical)",
    },
    branches: {
      title: "Cohesive branches: $x \\neq 1$ and $x = 1$ in one declaration",
      caption: "Guard partition, degenerate branch, and undefined denominator exclusion together",
      narration: "Splitting $x \\neq 1$ and $x = 1$ into separate nodes fragments the map. Instead, both live in one finite geometric sum declaration with mutually exclusive, exhaustive guards, tagging $x = 1$ as degenerate and marking $0/0$ as excluded.",
      cardTitle: "One theorem, two guarded branches, one undefined exclusion",
      evalRegularLabel: "Regular branch (x = 2 ≠ 1)",
      evalRegularFormula: "$1 + 2 + 4 + 8 = 15 = \\frac{1 - 2^4}{1 - 2}$",
      evalRegularNote: "Uses closed fraction branch fraction_form",
      evalDegenerateLabel: "Degenerate boundary (x = 1)",
      evalDegenerateFormula: "$1 + 1 + 1 + 1 = 4 = N$",
      evalDegenerateNote: "Fraction $\\frac{1 - 1^4}{1 - 1} = \\frac{0}{0}$ is undefined; must enter degenerate branch constant_sum",
    },
    branchAlign: {
      title: "Branch-aware alignment: see missing boundaries immediately",
      caption: "Alignments name the exact branches each book covers",
      narration: "With internal branches in place, alignments point to exact branches: Starport Thm. 2.1.2 covers both branches (`expresses`), while Lighthouse Prop. 1.3.2 assumes $t \\neq 1$ and covers only the fraction branch (`specializes`), flagging the missing $t = 1$ case.",
      cardTitle: "Comparing branch coverage across books",
      jiaCoverFmt: "Starport Thm. 2.1.2 → `expresses` (branches: {branches})",
      yiCoverFmt: "Lighthouse Prop. 1.3.2 → `specializes` (only: {branches}; omits: {lost})",
    },
    revision: {
      title: "Review warning & revision when branch coverage is omitted",
      caption: "v1 broadly marked expresses → branch-coverage check fires → v2 narrows to specializes",
      narration: "If the agent first marks Lighthouse Prop. 1.3.2 broadly as expresses without listing target_branches, the branch-coverage check fires. After you send feedback noting $t = 1$ is missing, v2 narrows to specializes targeting only fraction_form.",
      cardTitle: "Branch-aware alignment revision (v1 → v2)",
      v1Note: "Target theorem has two branches, yet v1 used expresses without target_branches, triggering the branch-coverage warning",
      v2Note: "v2 specifies target_branches = [fraction_form], superseding v1 while preserving history",
      why: "The $t \\neq 1$ fraction omits the $t = 1$ sum equal to $N$; narrowing to the exact branch prevents downstream division-by-zero mistakes.",
    },
    exclusions: {
      title: "Formal inverse vs. real divergence: exclusions are not branches",
      caption: "Unconditional in $R[[X]]$; real divergence for $|x| \\ge 1$ is an exclusion",
      narration: "Finally, consider the infinite geometric series. In $R[[X]]$, $(1 - X)\\sum_{n=0}^{\\infty} X^n = 1$ holds unconditionally, while real evaluation diverges for $|x| \\ge 1$. Divergence has no real sum—it belongs in Exclusions, never as a conclusion branch.",
      cardTitle: "Formal identity & real divergence exclusion",
      jiaCorLine: "Starport Cor. 2.1.3 → `expresses`: formal inverse in $R[[x]]$, explicitly excluding real evaluation for $|x| \\ge 1$",
      yiRemLine: "Lighthouse Rem. 1.3.3 → `overlaps_with`: real limit for $|t| < 1$ only, gated by the convergence-radius check",
    },
    recap: {
      title: "Recap: two representation cores ready for cross-representation transport",
      caption: "Learning view for Lighthouse and preview of transports",
      narration: "Everything fits together! Opening Lighthouse's learning view marks Prop. 1.3.2 and Rem. 1.3.3 as Seen elsewhere, pinpointing the missing $t = 1$ branch, the $|t| < 1$ domain restriction, and the attached convergence check—ready for transport edges between both cores.",
      cardTitle: "Learning view for Lighthouse Generating Functions",
    },
  },
};

export function getEp2Copy() {
  return getLocale() === "en" ? EP2_EN : EP2_ZH;
}

function liveProxy<T extends object>(getter: () => T): T {
  return new Proxy({} as T, {
    get(_target, prop) {
      return Reflect.get(getter(), prop);
    },
    ownKeys() {
      return Reflect.ownKeys(getter());
    },
    getOwnPropertyDescriptor(_target, prop) {
      const desc = Object.getOwnPropertyDescriptor(getter(), prop);
      return desc ? { ...desc, configurable: true } : undefined;
    },
  });
}

export const EP2_META = liveProxy(() => getEp2Copy().meta);
export const EP2_TYPE_NOTES = liveProxy(() => getEp2Copy().typeNotes);
export const EP2_TAG_NOTES = liveProxy(() => getEp2Copy().tagNotes);
export const EP2_SHOTS = liveProxy(() => getEp2Copy().shots);

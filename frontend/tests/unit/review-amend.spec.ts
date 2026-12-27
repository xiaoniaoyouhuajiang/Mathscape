import { describe, expect, it } from "vitest";
import { setLocale } from "../../src/i18n";
import { amendOptionLabel, applyFormValuesToItem, extractEditableFields } from "../../src/review/amend-dialog";
import { fieldLabel } from "../../src/semantic/semantic-diff";
import {
  buildAskPiReviewQuote,
  diagnosticLabel,
  formatProposedBy,
  hasSubstantiveAmendment,
  proposalContributionSummary,
  rawItemForAtom,
  reviewAtomsOf,
  substantiveAmendmentsForSelection,
  userAmendmentForAtom,
  type PendingChangeSet,
} from "../../src/review/proposal-model";
import { agentReviewBadgeDisplay, ownershipBadgeDisplay } from "../../src/semantic/labels";

function makeProposal(overrides: Partial<PendingChangeSet> = {}): PendingChangeSet {
  return {
    changeSetId: "mathscape:change-set/r4-test",
    version: 2,
    state: "staged",
    investigationId: "sandbox:test",
    roundId: "r-1",
    proposedBy: "user:amend",
    createdAt: "2026-12-20T00:00:00Z",
    proposalFingerprint: "fp-2",
    baseCommit: null,
    proposal: {
      rationale: "test",
      proposed_objects: [
        {
          local_ref: "ent_1",
          kind: "semantic_entity",
          op: "create",
          payload: {
            plain_label: "Gauss Elimination",
            description: "Row reduction to upper triangular form",
            declaration: {
              statement: { text: "A = LU" },
            },
          },
        },
        {
          local_ref: "ent_edit",
          kind: "semantic_entity",
          op: "edit",
          target_id: "mathscape:semantic-entity/existing-1",
          changes: {
            plain_label: { action: "set", value: "Old label" },
          },
        },
      ],
      proposed_relations: [
        {
          local_ref: "rel_1",
          kind: "source_relation",
          op: "create",
          relation: "proves",
          source: "$new:u1",
          target: "$new:u2",
          evidence_spans: ["$new:s1"],
        },
      ],
    },
    result: {
      staged_ids: {
        ent_1: "mathscape:semantic-entity/r4-ent1",
        rel_1: "mathscape:source-relation/r4-rel1",
      },
      user_amendments: {
        "mathscape:semantic-entity/r4-ent1": {
          amendedBy: "user:amend",
          fromVersion: 1,
          localRef: "ent_1",
          objectId: "mathscape:semantic-entity/r4-ent1",
          kind: "semantic_entity",
          op: "create",
          identityChanged: false,
          reason: "更准确的名称",
          diffs: [
            { field: "plain_label", isIdentity: false, before: "Gaussian", after: "Gauss Elimination" },
          ],
          amendedAt: "2026-12-20T00:00:00Z",
        },
      },
    },
    dependencies: [],
    ...overrides,
  };
}

describe("R4 review amendment model & labels", () => {
  it("formats proposal authors and R4 diagnostic labels across zh-CN and en", () => {
    setLocale("zh-CN");
    expect(formatProposedBy("user:amend")).toBe("由你修改");
    expect(formatProposedBy("system:split")).toBe("系统拆分");
    expect(formatProposedBy("agent:codex")).toBe("agent:codex");
    expect(diagnosticLabel("overrides_user_amendment")).toContain("D18");
    expect(diagnosticLabel("dependency_identity_amended")).toContain("身份字段");

    setLocale("en");
    try {
      expect(formatProposedBy("user:amend")).toBe("Amended by you");
      expect(formatProposedBy("system:split")).toBe("System split");
      expect(diagnosticLabel("overrides_user_amendment")).toContain("D18");
      expect(diagnosticLabel("dependency_identity_amended")).toContain("identity field");
    } finally {
      setLocale("zh-CN");
    }
  });

  it("matches user amendment summaries by objectId or localRef and extracts raw items", () => {
    const proposal = makeProposal();
    expect(userAmendmentForAtom(proposal, { localRef: "ent_1", objectId: "mathscape:semantic-entity/r4-ent1" })?.reason)
      .toBe("更准确的名称");
    expect(userAmendmentForAtom(proposal, { localRef: "ent_1", objectId: null })?.diffs).toHaveLength(1);
    expect(userAmendmentForAtom(proposal, { localRef: "rel_1", objectId: "mathscape:source-relation/r4-rel1" })).toBeNull();

    const rawObj = rawItemForAtom(proposal, "ent_1");
    expect(rawObj?.slot).toBe("object");
    const rawRel = rawItemForAtom(proposal, "rel_1");
    expect(rawRel?.slot).toBe("relation");
    expect(rawItemForAtom(proposal, "missing")).toBeNull();
  });

  it("extracts create vs edit form fields and preserves FieldChange wrapping on edit", () => {
    const proposal = makeProposal();
    const createRaw = rawItemForAtom(proposal, "ent_1")!.raw;
    const createSpecs = extractEditableFields("object", createRaw);
    expect(createSpecs.find(s => s.path === "plain_label")?.isIdentity).toBe(false);
    expect(createSpecs.find(s => s.path === "declaration.statement.text")?.isIdentity).toBe(true);

    const createEdited = applyFormValuesToItem(
      "object",
      createRaw,
      createSpecs,
      new Map([
        ["plain_label", "Gaussian Elimination"],
        ["declaration.statement.text", "PA = LU"],
      ]),
    );
    const payload = createEdited.payload as Record<string, unknown>;
    expect(payload.plain_label).toBe("Gaussian Elimination");
    expect((payload.declaration as { statement: { text: string } }).statement.text).toBe("PA = LU");

    const editRaw = rawItemForAtom(proposal, "ent_edit")!.raw;
    const editSpecs = extractEditableFields("object", editRaw);
    expect(editSpecs.every(s => !s.isIdentity)).toBe(true);
    const editApplied = applyFormValuesToItem(
      "object",
      editRaw,
      editSpecs,
      new Map([
        ["plain_label", "Updated label"],
        ["description", ""],
      ]),
    );
    const changes = editApplied.changes as Record<string, unknown>;
    expect(changes.plain_label).toEqual({ action: "set", value: "Updated label" });
    expect(changes.description).toBeUndefined();

    const cleared = applyFormValuesToItem(
      "object",
      editRaw,
      editSpecs,
      new Map([["plain_label", ""]]),
    );
    expect((cleared.changes as Record<string, unknown>).plain_label).toEqual({ action: "clear" });
  });

  it("supports relation and E4 transport/macro quick fields", () => {
    const relRaw = {
      local_ref: "rel_1",
      kind: "source_relation",
      op: "create",
      relation: "proves",
      source: "$new:u1",
      target: "$new:u2",
      evidence_spans: ["$new:s1"],
    };
    const relSpecs = extractEditableFields("relation", relRaw);
    const relUpdated = applyFormValuesToItem("relation", relRaw, relSpecs, new Map([["relation", "cites"]]));
    expect(relUpdated.relation).toBe("cites");
    expect(relUpdated.evidence_spans).toEqual(["$new:s1"]);

    const transportRaw = {
      local_ref: "tr_1",
      kind: "transport",
      op: "create",
      payload: {
        label: "Fourier duality",
        transport_tier: "equivalence",
        forward_map: { text: "F" },
        plain_note: "initial",
      },
    };
    const trSpecs = extractEditableFields("object", transportRaw);
    expect(trSpecs.find(s => s.path === "transport_tier")?.isIdentity).toBe(true);
    expect(trSpecs.find(s => s.path === "forward_map.text")?.isIdentity).toBe(false);
    const trEdited = applyFormValuesToItem("object", transportRaw, trSpecs, new Map([["forward_map.text", "\\mathcal{F}"]]));
    expect(((trEdited.payload as Record<string, unknown>).forward_map as { text: string }).text).toBe("\\mathcal{F}");

    const macroRaw = {
      local_ref: "mc_1",
      kind: "macro",
      op: "create",
      payload: {
        label: "Induction",
        extension_kind: "schema",
        contract: { text: "P(0) ∧ ∀n, P(n)→P(n+1)" },
        scope: "document",
      },
    };
    const mcSpecs = extractEditableFields("object", macroRaw);
    expect(mcSpecs.find(s => s.path === "extension_kind")?.isIdentity).toBe(true);
    expect(mcSpecs.find(s => s.path === "scope")?.isIdentity).toBe(false);
  });

  it("renders ownership badge display for all three accepted provenance modes", () => {
    setLocale("zh-CN");
    expect(ownershipBadgeDisplay({
      decisionMode: "accepted_as_proposed",
      version: 1,
      decidedAt: "2026-12-20T00:00:00Z",
    })).toMatchObject({ variant: "confirmed", label: "由你确认" });

    expect(ownershipBadgeDisplay({
      decisionMode: "accepted_with_amendment",
      version: 2,
      decidedAt: "2026-12-20T00:00:00Z",
      amendedFields: ["plain_label", "description"],
    })).toMatchObject({ variant: "amended", label: "由你修改（plain_label, description）" });

    expect(ownershipBadgeDisplay({
      decisionMode: "batch_accepted",
      version: 1,
      decidedAt: "2026-12-20T00:00:00Z",
    })).toMatchObject({ variant: "batch", label: "批量接受" });
  });

  it("distinguishes editorial vs substantive amendments, builds Ask-Pi quotes, and renders C2 three-state review badges", () => {
    setLocale("zh-CN");
    const editorialProposal = makeProposal();
    const editorialAtom = {
      localRef: "ent_1",
      objectId: "mathscape:semantic-entity/r4-ent1",
      slot: "object",
      kind: "semantic_entity",
      op: "create",
      dependsOn: [],
      attachedSpans: [],
      warningCodes: [],
      lowRisk: false,
      defaultSelected: false,
    };
    const editorialSummary = userAmendmentForAtom(editorialProposal, editorialAtom)!;
    expect(hasSubstantiveAmendment(editorialSummary)).toBe(false);
    expect(substantiveAmendmentsForSelection(editorialProposal, new Set(["ent_1"]), [editorialAtom])).toHaveLength(0);

    const substantiveProposal = makeProposal({
      result: {
        staged_ids: { ent_1: "mathscape:semantic-entity/r4-ent1" },
        user_amendments: {
          "mathscape:semantic-entity/r4-ent1": {
            amendedBy: "user:amend",
            fromVersion: 1,
            localRef: "ent_1",
            objectId: "mathscape:semantic-entity/r4-ent1",
            kind: "semantic_entity",
            op: "create",
            identityChanged: true,
            substantiveChanged: true,
            reason: "放宽收敛域条件",
            diffs: [
              {
                field: "declaration.exclusions",
                isIdentity: false,
                isSubstantive: true,
                before: ["|x| >= 1/2"],
                after: ["x = 1/2"],
              },
            ],
            amendedAt: "2026-12-26T00:00:00Z",
          },
        },
      },
    });
    const subAmends = substantiveAmendmentsForSelection(substantiveProposal, new Set(["ent_1"]), [editorialAtom]);
    expect(subAmends).toHaveLength(1);
    const quote = buildAskPiReviewQuote(substantiveProposal, subAmends);
    expect(quote).toContain("declaration.exclusions");
    expect(quote).toContain("放宽收敛域条件");

    // Three-state badge model (V7):
    // 1. pending_agent_review -> amber badge
    expect(agentReviewBadgeDisplay({
      status: "pending_agent_review",
      amendedFields: ["declaration.exclusions"],
    })).toMatchObject({ variant: "pending-review", label: "待小π复核" });
    // 2. agent_confirmed -> clears badge silently (returns null) while annotating ownership tooltip
    expect(agentReviewBadgeDisplay({ status: "agent_confirmed" })).toBeNull();
    expect(ownershipBadgeDisplay({
      decisionMode: "accepted_with_amendment",
      version: 2,
      decidedAt: "2026-12-26T00:00:00Z",
      amendedFields: ["declaration.exclusions"],
      agentReview: { status: "agent_confirmed" },
    }).title).toContain("小π已异步复核通过");
    // 3. counterexample_warning -> visible warning badge before & after learner acknowledgement
    expect(agentReviewBadgeDisplay({
      status: "counterexample_warning",
      counterexampleSummary: "x=1/2 发散",
      userAcknowledged: false,
    })).toMatchObject({ variant: "counterexample", label: "含小π反例警告" });
    expect(agentReviewBadgeDisplay({
      status: "counterexample_warning",
      counterexampleSummary: "x=1/2 发散",
      userAcknowledged: true,
    })).toMatchObject({ variant: "counterexample", label: "含反例警告（已确认保留）" });
  });

  it("localizes amend field labels and enum options cleanly without leaking raw schema names", () => {
    setLocale("zh-CN");
    expect(fieldLabel("display_title")).toBe("显示标题");
    expect(fieldLabel("map_label")).toBe("地图标签");
    expect(fieldLabel("relation")).toBe("对齐关系");
    expect(fieldLabel("binders")).toBe("约束变量");
    expect(fieldLabel("uses_entities")).toBe("引用对象");
    expect(fieldLabel("declaration.statement.text")).toBe("精确陈述");
    expect(amendOptionLabel("relation", "overlaps_with")).toBe("部分重合");
    expect(amendOptionLabel("relation", "exact_realization")).toBe("精确实现");
    expect(amendOptionLabel("transport_tier", "equivalence")).toBe("等价（双向）");

    setLocale("en");
    try {
      expect(amendOptionLabel("relation", "overlaps_with")).toBe("Overlaps with");
      expect(amendOptionLabel("transport_tier", "equivalence")).toBe("Equivalence (bidirectional)");
    } finally {
      setLocale("zh-CN");
    }
  });

  it("P1-3: computes honest contribution summary and triggers non-blocking nudge only when fully agent-drafted without originDraft", () => {
    const amendedProposal = makeProposal();
    const atoms = reviewAtomsOf(amendedProposal);
    const amendedSummary = proposalContributionSummary(amendedProposal, atoms);
    expect(amendedSummary).toEqual({
      hasOriginDraft: false,
      userAmendedCount: 1,
      agentAuthoredCount: 2,
      totalCount: 3,
      needsOwnCheckNudge: false,
    });

    const pureAgent = makeProposal({
      result: { staged_ids: amendedProposal.result.staged_ids, user_amendments: {} },
    });
    expect(proposalContributionSummary(pureAgent, atoms)).toEqual({
      hasOriginDraft: false,
      userAmendedCount: 0,
      agentAuthoredCount: 3,
      totalCount: 3,
      needsOwnCheckNudge: true,
    });

    const fromDraft = makeProposal({
      result: { staged_ids: amendedProposal.result.staged_ids, user_amendments: {} },
      originDraft: {
        claimId: "claim-1",
        inquiryId: "inq-1",
        userClaim: "V = U ⊕ U⊥",
        agentMirror: null,
        gapNote: null,
        inkSnapshotId: null,
        inkLabel: null,
      },
    });
    expect(proposalContributionSummary(fromDraft, atoms).needsOwnCheckNudge).toBe(false);
    expect(proposalContributionSummary(fromDraft, atoms).hasOriginDraft).toBe(true);
  });
});

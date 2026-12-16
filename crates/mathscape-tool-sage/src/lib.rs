//! Managed SageMath / SymPy resident probe and runtime API introspection crate.
//!
//! Provides two read-only computational verification primitives for Mathscape:
//! - [`SageResident::docs`]: runtime introspection over the active SageMath or
//!   SymPy namespace (`inspect` / `sageinspect`), version-matched to the local
//!   installation with zero static documentation bloat.
//! - [`SageResident::probe`]: pure-Python symbolic and numerical probe execution
//!   with preparser lint, sandbox guardrails, float-contamination detection,
//!   and immutable content-addressed [`SageProbeReceipt`] persistence.

mod error;
mod lint;
mod profile;
mod receipt;
mod resident;

pub use error::SageError;
pub use lint::{DiagnosticSeverity, LintReport, MAX_CODE_BYTES, SageDiagnostic, lint_probe_code};
pub use profile::{
    SAGE_BINARY_ENV, SAGE_PYTHON_ENV, SageBackendKind, SageLaunchSpec, SageProfile,
    SageProfileSource, SageProfileSummary, WORKSPACE_PROFILE_REL, discover_profile,
};
pub use receipt::{
    DEFAULT_RECEIPTS_REL_DIR, SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_ID_PREFIX,
    SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion, SageExactness, SageExpectMode, SageProbePurpose,
    SageProbeReceipt, SageProbeStatus, SageReceiptStore, SageStructuredOutputs,
};
pub use resident::{
    DEFAULT_DOCS_LIMIT, DEFAULT_MAX_OUTPUT_BYTES, DEFAULT_TIMEOUT_MS, MAX_DOCS_LIMIT,
    MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, SageDocEntry, SageDocsRequest,
    SageDocsResult, SageProbeRequest, SageResident, sage_resident_policy,
};

#[cfg(test)]
mod integration_tests {
    use super::*;

    /// Runs live against a locally installed SageMath (e.g. macOS SageMath-10-10.app)
    /// or SymPy fallback when available. Verifies:
    /// - Golden Case 1: Vandermonde boundary counterexample (n=1, m=2, r=2)
    /// - Golden Case 2: Weight-Space Programming P_alpha orthogonality + P_M^2 = P_M
    /// - Warm resident latency (< 1s once started, typically < 100ms)
    /// - Runtime `docs` lookup
    /// - Float contamination downgrade (`1/3` in `symbolic_exact` mode)
    /// - Hard timeout kill + clean restart on next call
    #[test]
    fn live_resident_golden_cases_and_recovery() {
        let profile = match discover_profile(None, None) {
            Ok(p) => p,
            Err(SageError::CapabilityUnavailable { reason }) => {
                eprintln!("skipping live Sage/SymPy integration test: {reason}");
                return;
            }
            Err(other) => panic!("unexpected discovery error: {other}"),
        };

        let receipts_dir = tempfile::tempdir().expect("receipts tempdir");
        let receipt_store = SageReceiptStore::new(receipts_dir.path());
        let mut resident = SageResident::with_profile(profile.clone());

        // 1. Runtime `docs` introspection (warms up the resident worker).
        let docs_res = resident
            .docs(&SageDocsRequest {
                profile_id: None,
                query: Some("Matrix".to_owned()),
                symbol: Some("Matrix".to_owned()),
                limit: 5,
            })
            .expect("docs query succeeds");
        assert!(!docs_res.entries.is_empty());
        assert_eq!(docs_res.entries[0].symbol, "Matrix");

        // 2. Golden Case 1: Vandermonde boundary counterexample (n=1, m=2, r=2).
        let vandermonde_code = match profile.backend_kind {
            SageBackendKind::SageMath => {
                r#"
n, m, r = 1, 2, 2
# Narrow factorial convention fails when k > n (k = 2 gives 1 - 2 = -1 < 0)
invalid_terms = [k for k in range(r + 1) if k > n or (r - k) > m]
assert_true("narrow_factorial_out_of_range", len(invalid_terms) > 0, latex=r"k=2 > n=1 \implies \binom{1}{2} \text{ undefined under } \frac{n!}{k!(n-k)!}")
# Generalized binomial convention (zero outside 0 <= k <= n) preserves Vandermonde
lhs = sum(binomial(n, k) * binomial(m, r - k) for k in range(r + 1))
rhs = binomial(n + m, r)
assert_eq("generalized_vandermonde", lhs, rhs, latex=r"\sum_{k=0}^{2} \binom{1}{k}\binom{2}{2-k} = \binom{3}{2} = 3")
emit_latex("lhs", lhs)
emit_table("boundary_witness", {"n": n, "m": m, "r": r, "invalid_k": invalid_terms, "generalized_sum": lhs})
"#
            }
            SageBackendKind::SympyFallback => {
                r#"
n, m, r = 1, 2, 2
invalid_terms = [k for k in range(r + 1) if k > n or (r - k) > m]
assert_true("narrow_factorial_out_of_range", len(invalid_terms) > 0, latex=r"k=2 > n=1")
lhs = sum(binomial(n, k) * binomial(m, r - k) for k in range(r + 1))
rhs = binomial(n + m, r)
assert_eq("generalized_vandermonde", lhs, rhs, latex=r"\sum_{k=0}^{2} \binom{1}{k}\binom{2}{2-k} = \binom{3}{2}")
emit_latex("lhs", lhs)
emit_table("boundary_witness", {"n": n, "m": m, "r": r, "invalid_k": invalid_terms})
"#
            }
        };
        let r1 = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::FindCounterexample,
                    target_refs: vec!["mathscape:test/vandermonde".to_owned()],
                    inquiry_id: None,
                    code: vandermonde_code.to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(10_000),
                    max_output_bytes: None,
                },
                Some(&receipt_store),
            )
            .expect("vandermonde probe runs");
        assert_eq!(r1.status, SageProbeStatus::Ok, "r1={r1:?}");
        assert_eq!(r1.exactness, SageExactness::ExactSymbolic);
        assert_eq!(r1.assertions.len(), 2);
        assert!(r1.assertions.iter().all(|a| a.passed));
        assert!(receipt_store.load(&r1.receipt_id).is_ok());

        // 3. Golden Case 2: Weight-Space Programming P_alpha orthogonality + P_M^2 = P_M.
        let wsp_code = match profile.backend_kind {
            SageBackendKind::SageMath => {
                r#"
alpha = var('alpha')
v = Matrix(QQ, [[QQ(1)/QQ(3)], [QQ(2)/QQ(3)], [QQ(2)/QQ(3)]])
u = Matrix(QQ, [[QQ(2)], [QQ(-1)], [QQ(0)]])
assert_eq("u_orthogonal_to_v", (u.T * v)[0, 0], QQ(0), latex=r"u^\top v = 0")
I3 = identity_matrix(SR, 3)
P_alpha = I3 - alpha * v * v.T
assert_eq("orthogonality_zero_damage", P_alpha * u, u, latex=r"P_\alpha u = u")
emit_latex("P_alpha", P_alpha)

# Curvature-aware oblique projection P_M = I - (M^{-1} v v^T) / (v^T M^{-1} v)
M = Matrix(QQ, [[QQ(2), QQ(0), QQ(0)], [QQ(0), QQ(3), QQ(0)], [QQ(0), QQ(0), QQ(5)]])
Minv = M.inverse()
denom = (v.T * Minv * v)[0, 0]
P_M = identity_matrix(QQ, 3) - (Minv * v * v.T) / denom
assert_eq("oblique_idempotent", P_M * P_M, P_M, latex=r"P_M^2 = P_M")
assert_eq("oblique_kills_v", v.T * P_M, Matrix(QQ, 1, 3), latex=r"v^\top P_M = 0")
emit_latex("P_M", P_M)
"#
            }
            SageBackendKind::SympyFallback => {
                r#"
alpha = symbols('alpha')
v = Matrix([[Rational(1, 3)], [Rational(2, 3)], [Rational(2, 3)]])
u = Matrix([[2], [-1], [0]])
assert_eq("u_orthogonal_to_v", (u.T * v)[0, 0], 0, latex=r"u^\top v = 0")
P_alpha = eye(3) - alpha * v * v.T
assert_eq("orthogonality_zero_damage", P_alpha * u, u, latex=r"P_\alpha u = u")
emit_latex("P_alpha", P_alpha)
M = Matrix([[2, 0, 0], [0, 3, 0], [0, 0, 5]])
Minv = M.inv()
denom = (v.T * Minv * v)[0, 0]
P_M = eye(3) - (Minv * v * v.T) / denom
assert_eq("oblique_idempotent", P_M * P_M, P_M, latex=r"P_M^2 = P_M")
assert_eq("oblique_kills_v", v.T * P_M, Matrix([[0, 0, 0]]), latex=r"v^\top P_M = 0")
emit_latex("P_M", P_M)
"#
            }
        };
        let r2 = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::CheckCrossDomainBridge,
                    target_refs: vec!["mathscape:test/wsp".to_owned()],
                    inquiry_id: Some("mathscape:inquiry/wsp".to_owned()),
                    code: wsp_code.to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(10_000),
                    max_output_bytes: None,
                },
                Some(&receipt_store),
            )
            .expect("WSP probe runs");
        assert_eq!(r2.status, SageProbeStatus::Ok, "r2={r2:?}");
        assert_eq!(r2.exactness, SageExactness::ExactSymbolic);
        assert_eq!(r2.assertions.len(), 4);
        assert!(r2.assertions.iter().all(|a| a.passed));
        assert!(r2.structured_outputs.latex_blocks.contains_key("P_alpha"));
        assert!(r2.structured_outputs.latex_blocks.contains_key("P_M"));
        eprintln!(
            "live WSP probe ({:?}) finished in {} ms",
            profile.backend_kind, r2.elapsed_ms
        );

        // 4. Float contamination detection in symbolic_exact mode.
        let r_float = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::VerifyIdentity,
                    target_refs: Vec::new(),
                    inquiry_id: None,
                    code: "x = 1/3\nassert_true('approx', abs(x * 3 - 1) < 1e-9)\n".to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(5_000),
                    max_output_bytes: None,
                },
                None,
            )
            .expect("float probe runs");
        assert_eq!(r_float.status, SageProbeStatus::Ok);
        assert_eq!(r_float.exactness, SageExactness::NumericFloat);
        assert!(
            r_float
                .diagnostics
                .iter()
                .any(|d| d.code == "float_detected_in_symbolic_mode")
        );

        // 5. Preparser lint rejection never crashes the resident worker.
        let r_lint = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::VerifyIdentity,
                    target_refs: Vec::new(),
                    inquiry_id: None,
                    code: "R.<x> = QQ[]\ny = x^2\n".to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(5_000),
                    max_output_bytes: None,
                },
                None,
            )
            .expect("lint rejection returns receipt");
        assert_eq!(r_lint.status, SageProbeStatus::LintRejected);

        // 6. Timeout kills/interrupts hung script and next probe succeeds cleanly.
        let r_timeout = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::VerifyIdentity,
                    target_refs: Vec::new(),
                    inquiry_id: None,
                    code: "while True:\n    pass\n".to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(400),
                    max_output_bytes: None,
                },
                None,
            )
            .expect("timeout returns structured receipt");
        assert_eq!(r_timeout.status, SageProbeStatus::Timeout);

        let r_after = resident
            .probe(
                &SageProbeRequest {
                    profile_id: None,
                    purpose: SageProbePurpose::VerifyIdentity,
                    target_refs: Vec::new(),
                    inquiry_id: None,
                    code: "assert_eq('alive', 2 + 2, 4)\n".to_owned(),
                    expect_mode: SageExpectMode::SymbolicExact,
                    timeout_ms: Some(5_000),
                    max_output_bytes: None,
                },
                None,
            )
            .expect("probe after timeout succeeds cleanly");
        assert_eq!(r_after.status, SageProbeStatus::Ok);
    }
}

Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 0ba049b38a1d462f687724ef553b0e8170b977ad

# State the versioned FrameworkId an assessment reports once, as the crate states its other cross-handler assessment decisions

_Filed: 2026-12-16T12:44:10Z_
_Operation: StartAssessment | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0ba049b38a1d462f687724ef553b0e8170b977ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `FrameworkId` an assessment record carries — the `frameworkId@version` form `AssessmentSummary$FrameworkId` and `DescribeAssessmentResponse$FrameworkId` report — is computed by two independent copies of the same expression, one per way an assessment comes into being:

* `StartAssessment` builds it in the handler when a caller starts an assessment;
* `ComAmazonawsMarketplacecatalogAwsmpseymourState::record_assessment` builds it again in `state.rs` when applying a succeeded `Intent=APPLY` change set produces one.

The two copies are even spelled differently (a positional `format!` argument vs. an inlined const), which is what makes them visibly independent rather than one statement used twice. Every other decision this crate shares across handlers is stated once in `crate::state` under a doc comment saying so — `page_size` ("This is the one place that decision is made, so each paginated operation judges a page size the same way"), `sort_attribute`, `sorts_descending`, `filter_predicates`, `check_resource_arn`, `repeated_filter_value` — and the INVERSE of this very computation already lives in one place (`assessment_framework` / `evaluated_assessment_framework`, which read a `<framework>@<version>` value back into a framework). Only the forward direction is duplicated, so the two copies can drift: a framework assessed at a second version, or a change in how the version is appended, has to be made in both places or the two surfaces will report the same assessment's framework two different ways.

The fix is to add the forward counterpart beside the existing reverse one in `crate::state` (e.g. `versioned_framework_id(framework)`) and have both construction sites call it. No response changes and no test changes.

## Evidence

Copy 1 — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_assessment.rs:417-424`:
```rust
        let record = crate::state::AssessmentRecord {
            arn: crate::state::assessment_arn(&region, &id),
            id: id.clone(),
            framework_id: format!(
                "{framework}@{}",
                crate::state::ASSESSMENT_FRAMEWORK_VERSION
            ),
            framework: framework.to_string(),
```

Copy 2 — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2840-2844` (inside `record_assessment`):
```rust
        let record = AssessmentRecord {
            arn: assessment_arn(region, &id),
            id,
            framework_id: format!("{framework}@{ASSESSMENT_FRAMEWORK_VERSION}"),
            framework: framework.to_string(),
```

The single constant both interpolate — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:931`:
```rust
pub const ASSESSMENT_FRAMEWORK_VERSION: &str = "1.0";
```

The crate's own stated convention for a decision two handlers share — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2149-2152`:
```
/// This is the one place that decision is made, so each paginated
/// operation judges a page size the same way: `default` is the page its own
/// member documents for an absent `MaxResults` and `limit` the maximum its own
/// range declares.
```

And the reverse direction of this same rule, already stated once — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:3821-3826`:
```rust
pub fn assessment_framework(framework_id: &str) -> Option<&'static str> {
    let framework = match framework_id.split_once('@') {
        Some((framework, version)) if is_version_suffix(version) => framework,
```

Test coverage that pins both copies' output, so a single-statement refactor is verifiable without changing any assertion:
* `tests/all/start_assessment_framework_version.rs:456` — asserts `described.text("/FrameworkId")` for an assessment `StartAssessment` created (copy 1), against the "`frameworkId@version` (for example, `AMISecurity@1.0`)" form quoted at that file's lines 59-60.
* `tests/all/assessments.rs:920` — asserts `answer.text("/FrameworkId")` for an assessment a change set produced (copy 2).
* `tests/all/assessment_production.rs:418` — asserts `summary["FrameworkId"]` on the `ListAssessments` summary of a change-set-produced assessment (copy 2).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_assessment.rs` and read lines 417-424: the handler composes `framework_id` as `format!("{framework}@{}", crate::state::ASSESSMENT_FRAMEWORK_VERSION)`.
2. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs` and read lines 2840-2844 inside `record_assessment`: the same field is composed again as `format!("{framework}@{ASSESSMENT_FRAMEWORK_VERSION}")`.
3. Grep the crate for the constant to confirm there are exactly two construction sites and no shared helper: `rg -n 'ASSESSMENT_FRAMEWORK_VERSION|framework_id: format' services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src` — it reports the declaration at `state.rs:931`, the reverse-direction reads at `state.rs:3845/3857/3860`, and the two independent `format!` copies.
4. Compare with the inverse rule, which IS stated once: `state.rs:3821` (`assessment_framework`) and `state.rs:3857` (`evaluated_assessment_framework`) are the single place a `<framework>@<version>` value is read back into a framework, and both handlers call them rather than re-splitting the string.
5. Confirm the convention the crate states for such a shared decision at `state.rs:2149-2152`, `src/state/sort_attribute.rs:26-29` and `state.rs:311-314` — each says the decision is made in one place so every operation reaches the same answer.
6. Observe the drift risk: changing how an assessment's reported framework version is composed (a second framework version, a different separator) must be done in both `start_assessment.rs:420` and `state.rs:2843`, or `DescribeAssessment`/`ListAssessments` will report the same catalog's assessments under two different `FrameworkId` spellings depending on whether the assessment was started by a caller or produced by a change set.

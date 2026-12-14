Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: f6dea1eab4726bb09ae35d15d43a6b99912992a1

# The ChecksumAlgorithm modelled form is declared twice inside the module whose own doc forbids a second copy

_Filed: 2026-12-14T08:28:43Z_
_Operation: CompleteSnapshot | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f6dea1eab4726bb09ae35d15d43a6b99912992a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/checksum_algorithm.rs` exists to state the modelled FORM of the shared `ChecksumAlgorithm` header member exactly once for the two operations that bind it (`PutSnapshotBlock` reads `CHECKSUM_ALGORITHM_SCHEMA`, `CompleteSnapshot` reads `CHECKSUM_ALGORITHM_WITH_VALUE_SET_SCHEMA`). Its module doc states the rule explicitly — one declaration, because "a second copy could only drift from the first" — and the doc on the value-set schema repeats it ("neither operation restates a constraint"). But the module itself holds two copies of that form: `CHECKSUM_ALGORITHM_TRAITS` builds the `@pattern` + `@length` pair, and `CHECKSUM_ALGORITHM_VALUE_SET_TRAITS` builds the SAME pair again before adding the `EnumTrait`, rather than extending the first map. The two copies are what the framework's constraint walk reports from, so if the member's declared form ever gains or changes a trait in one map and not the other, `PutSnapshotBlock` and `CompleteSnapshot` would report different clauses for the same header value — the exact drift the module was created to prevent, and the exact defect a FIXED sibling issue (the `Checksum` member declared once per operation) already closed for the other shared header member. The fix is local and behaviour-preserving: build the form map through one helper (as the module already does for the two member schemas via `member_schema`) and have the value-set map start from it and insert only `EnumTrait`. No response and no existing test changes.

## Evidence

The rule, stated by the module itself — services/service-com-amazonaws-ebs-ebs/src/state/checksum_algorithm.rs:14-18: "One module for the member rather than one per operation: both bind the SAME target shape, so the form and the clause it produces are the same, and a second copy could only drift from the first." And :90-92: "The opt-in half of the one member declaration: the operation that answers an unsupported algorithm with its own sentence judges the form alone ([`CHECKSUM_ALGORITHM_SCHEMA`]), and neither operation restates a constraint."

Copy 1 — services/service-com-amazonaws-ebs-ebs/src/state/checksum_algorithm.rs:43-51:
```
static CHECKSUM_ALGORITHM_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(CHECKSUM_ALGORITHM_PATTERN)));
    traits.insert(Box::new(LengthTrait::new(
        Some(CHECKSUM_ALGORITHM_LENGTH.0),
        Some(CHECKSUM_ALGORITHM_LENGTH.1),
    )));
    traits
});
```

Copy 2 — services/service-com-amazonaws-ebs-ebs/src/state/checksum_algorithm.rs:74-83, the same two inserts again:
```
static CHECKSUM_ALGORITHM_VALUE_SET_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(CHECKSUM_ALGORITHM_PATTERN)));
    traits.insert(Box::new(LengthTrait::new(
        Some(CHECKSUM_ALGORITHM_LENGTH.0),
        Some(CHECKSUM_ALGORITHM_LENGTH.1),
    )));
    traits.insert(Box::new(EnumTrait::new(CHECKSUM_ALGORITHM_VALUES)));
    traits
});
```
Note that the doc on copy 1 (:41-42) describes copy 2 as merely adding a clause — "the operation that refuses an out-of-set value by that modelled constraint adds the clause to its own walk" — while copy 2 in fact restates the whole form.

Both copies are consumed, so both are live: services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:452-455 writes `crate::state::checksum_algorithm::CHECKSUM_ALGORITHM_SCHEMA` into its walk, and services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:401-404 writes `crate::state::checksum_algorithm::CHECKSUM_ALGORITHM_WITH_VALUE_SET_SCHEMA` into its own.

Test coverage that pins the behaviour the fix must not change: services/service-com-amazonaws-ebs-ebs/tests/all/judged_header_members_keep_their_modelled_form.rs:118-121 — "RULE: a `ChecksumAlgorithm` outside the form its member declares is refused by the MODEL's constraints … Asserted on both operations that carry the member, since both take it off the boundary" — plus the in-form half at :265 and :342, and services/service-com-amazonaws-ebs-ebs/tests/all/response_bodies_and_refusals.rs RULE 4 (:421) and RULE 8 (:1116).

## Steps to Reproduce

1. Open services/service-com-amazonaws-ebs-ebs/src/state/checksum_algorithm.rs and read the module doc at lines 14-18 and the doc at lines 90-92: the module's stated purpose is ONE declaration of the member's modelled form, because a second copy could drift.
2. Compare lines 43-51 (`CHECKSUM_ALGORITHM_TRAITS`) with lines 74-83 (`CHECKSUM_ALGORITHM_VALUE_SET_TRAITS`): the `PatternTrait::new(CHECKSUM_ALGORITHM_PATTERN)` and `LengthTrait::new(CHECKSUM_ALGORITHM_LENGTH.0, CHECKSUM_ALGORITHM_LENGTH.1)` inserts are written out twice; the second map does not extend the first.
3. Confirm both maps are reachable from handlers: put_snapshot_block.rs:452-455 uses the form-only schema, complete_snapshot.rs:401-404 uses the value-set schema.
4. Simulate the drift the module warns about: add a third trait to `CHECKSUM_ALGORITHM_TRAITS` only, then run tests/all/judged_header_members_keep_their_modelled_form.rs — the two operations now report different clauses for the same `x-amz-Checksum-Algorithm` value, which the test's own RULE (:118-121) forbids.
5. Fix by extracting the two form inserts into one helper that both maps start from, leaving every response and every existing test unchanged.

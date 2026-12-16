Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: e73b465feab967013af5b77506cedb3822d73865

# The ValidationException cause census claims to span "every condition this service answers the shape with" while its table omits three — TagResource's per-resource tag ceiling and both store ceilings — and, unlike the crate's two ARN censuses, nothing holds the claim against a derivation

_Filed: 2026-12-16T00:41:12Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `e73b465feab967013af5b77506cedb3822d73865`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/validation_census_names_every_cause.rs` is the suite that pins the contract rule "each operation's `## Errors` census has to enumerate every condition that operation answers [ValidationException] with and name the `ErrorCode` that condition carries, or state that it carries none". Its module doc then states, in so many words, that the table under it spans "every condition this service answers the shape with, across every operation that answers more than the shared resource-identifier gate", and enumerates them.

The enumeration — and the table — is missing three of the conditions the crate really answers the shape with, each a distinct `return Err(..ValidationException..)` site with its own sentence, and each named by the operation's own `## Errors` census:

1. `TagResource`'s PER-RESOURCE TAG CEILING. This is not one of the two tag-PAIR rules the table's `TagResource` row covers: the pair rules are facts of the request and are answered before the store is touched, while the ceiling is answered only after the ARN gate AND the store lookup, from `crate::state::merged_tags`. `tag_resource.rs` itself calls it out as "The one tag rule left that is NOT a fact of the request" and its census names `merged_tags` beside `validate_tags`; the table's row asserts only `"validate_tags"`.
2. `CreateGateway`'s store ceiling (`MAX_STORED_GATEWAYS`), which its census names explicitly.
3. `ImportHypervisorConfiguration`'s store ceiling (`MAX_STORED_HYPERVISORS`), which its census names explicitly.

So the sentence over the table asserts a completeness the table does not have. That matters because this crate elsewhere refuses to leave such a claim to hand maintenance: `tests/all/region_scope_is_an_arn_validation_fault.rs` carries a dedicated test whose own doc says a census claiming to span a class "is COMPLETE exactly when it drives [the derivation] — so the claim is held against that one derivation instead of being maintained by hand, and a member this service gains, or one a table drops, fails here rather than leaving the sentence over the table stale". The ValidationException census has no such guard, so three causes can sit outside it (and a fourth added later can too) with the sentence still reading "every condition".

The wire behaviour of all three omitted causes is correct today; the defect is the census claim and the unpinned coverage it advertises. The concrete hazard is the one the suite exists to prevent: the `TagResource` ceiling refusal carries no `ErrorCode` and is answered at a point in the handler no row drives, so a change that gave it a code, a different shape, or moved it ahead of the ARN gate would pass the whole suite while contradicting `tag_resource.rs`'s own `## Errors` entry.

## Evidence

The completeness claim — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/validation_census_names_every_cause.rs:20-27`:
```
//! The table spans the class the rule generalises over: every condition this service answers
//! the shape with, across every operation that answers more than the shared
//! resource-identifier gate — the prose-only AWS tag-pair rules on a request's `Tags` and on
//! the AWS half of a property mapping, an activation key naming no activation, a pagination
//! token no listing issued, a bandwidth schedule whose intervals collide, a maintenance
//! window naming both of its alternative day members, a configuration this service will not
//! act on, a stored hypervisor no gateway serves — plus the identifier gate itself, through
//! operations that resolve an ARN and through the listing whose ARN only filters.
```

The only `TagResource` row in that table, which drives the PAIR rule alone — `tests/all/validation_census_names_every_cause.rs:182-192`:
```
        Cause {
            operation: "TagResource",
            source: "tag_resource.rs",
            case: "a tag key with the reserved prefix",
            body: json!({
                "ResourceARN": fixture.gateway,
                "Tags": [{ "Key": "aws:owner", "Value": "platform" }],
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "validate_tags"],
        },
```

The omitted cause, which `TagResource`'s own handler says is a condition of its own — `src/ops/tag_resource.rs:223-231`:
```
        // The one tag rule left that is NOT a fact of the request: the per-resource tag
        // ceiling, which can only be judged against the tags the resource already carries.
        // Nothing is written when it refuses.
        let resource_arn = merged.map_err(|message| {
            TagResourceErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(message),
            })
        })?;
```
and the refusal it carries — `src/state.rs:3451-3457`:
```
    if merged.len() > MAX_TAGS_PER_RESOURCE {
        return Err(crate::service::handler_constraint_violation(
            Some(&merged.len().to_string()),
            &crate::service::member_path(TAGS_MEMBER),
            &format!("a resource must carry at most {MAX_TAGS_PER_RESOURCE} tags"),
        ));
    }
```

That `TagResource`'s census treats it as a cause distinct from the pair rules — `src/ops/tag_resource.rs:76-82`:
```
//! * `ValidationException` (HTTP 400) — the service-common validation refusal: the two tag
//!   PAIR rules and the per-resource tag ceiling ([`crate::state::validate_tags`],
//!   [`crate::state::merged_tags`]), answered with no `ErrorCode` member at all because the
//!   sentence names the offending member and value instead, and — with `ErrorCode`
//!   [`crate::state::INVALID_RESOURCE_ARN`] — a `ResourceARN` that identifies no resource of
//!   this endpoint at all: ...
```

The second omitted cause — `src/ops/create_gateway.rs:229-239`:
```
        if store.gateway_count() >= crate::state::MAX_STORED_GATEWAYS {
            return Err(CreateGatewayErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(format!(
                    "This emulator stores at most {} gateways and already holds that many; \
                     delete one before creating another.",
                    crate::state::MAX_STORED_GATEWAYS
                )),
            })
            .into());
        }
```
named by its own census — `src/ops/create_gateway.rs:88-92`:
```
//!   instead — answers the rule on the request's own BODY, an AWS tag pair `Tags` carries
//!   that this service may not persist, a reserved key, a value with a space or more tags
//!   than a resource may carry ([`crate::state::tag_map`]), and this emulator's own store
//!   ceiling ([`crate::state::MAX_STORED_GATEWAYS`]) once the store holds that many
//!   gateways.
```

The third omitted cause — `src/ops/import_hypervisor_configuration.rs:200-215` (`if store.hypervisor_count() >= crate::state::MAX_STORED_HYPERVISORS { return Err(..ValidationException { error_code: None, .. })..}`), named by its own census — `src/ops/import_hypervisor_configuration.rs:82-85`:
```
//!   for the two conditions this import refuses: an AWS tag pair `Tags` carries that this
//!   service may not persist, a reserved key, a value with a space or more tags than a
//!   resource may carry ([`crate::state::tag_map`]), and this emulator's own store ceiling
//!   ([`crate::state::MAX_STORED_HYPERVISORS`]) once the store holds that many hypervisors.
```

The standard this crate applies to its other censuses, and which this one lacks — `tests/all/region_scope_is_an_arn_validation_fault.rs:796-811`:
```
/// RULE: a census of this crate that claims to span every operation taking one of this
/// service's resource ARNs is COMPLETE exactly when it drives every ARN input member the
/// model declares, the listing's filter member aside — so the claim is held against that one
/// derivation instead of being maintained by hand, and a member this service gains, or one a
/// table drops, fails here rather than leaving the sentence over the table stale.
#[test]
fn the_table_spans_every_arn_member_the_model_declares() {
```
(`tests/all/region_scope_refusal_is_the_operations_own.rs:466` carries the sibling of that rule.)

Test coverage: the ValidationException census has exactly two tests — `every_validation_cause_is_answered_as_its_own_census_states` (the table above) and `every_operation_states_the_common_validation_exception_in_its_census` (`tests/all/validation_census_names_every_cause.rs:447-482`), which only asserts that each operation file contains the string `` `ValidationException` (HTTP 400) ``. Neither derives the set of conditions, so none of the three omitted causes is driven anywhere in `tests/all/`.

Note on dedup: the two FIXED `TagResource` / error-response issues are about different gaps — a reserved/spaced tag pair answered 404 instead of 400 for an unknown ARN (20261029T000229Z), and the `MissingResource::Other` arm's status (20261126T070948Z). Neither touches this census.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/validation_census_names_every_cause.rs:20-27` and read the claim: the table spans "every condition this service answers the shape with, across every operation that answers more than the shared resource-identifier gate", followed by the enumeration of those conditions.
2. List every condition the crate really answers the shape with: `grep -n 'ValidationException {' src/ops/*.rs` gives `create_gateway.rs:187,223,230`, `import_hypervisor_configuration.rs:182,205`, `tag_resource.rs:171,227`, `put_bandwidth_rate_limit_schedule.rs:222`, `put_maintenance_start_time.rs:211`, `put_hypervisor_property_mappings.rs:237,289`, plus the three shared constructors (`resolve_resource_arn`, `resume_page_after`, `invalid_request_parameters` in `src/state.rs`).
3. Match each against the `causes(..)` table at `tests/all/validation_census_names_every_cause.rs:151-353`. Three sites have no row: `tag_resource.rs:227` (the per-resource tag ceiling, reached through `crate::state::merged_tags`), `create_gateway.rs:230` (`MAX_STORED_GATEWAYS`) and `import_hypervisor_configuration.rs:205` (`MAX_STORED_HYPERVISORS`).
4. Confirm each omitted site is a condition the crate itself counts separately, not a restatement of a covered one: `src/ops/tag_resource.rs:223-225` calls the ceiling "The one tag rule left that is NOT a fact of the request", and `src/ops/tag_resource.rs:76-82` names `merged_tags` beside `validate_tags`; `src/ops/create_gateway.rs:88-92` and `src/ops/import_hypervisor_configuration.rs:82-85` each name their store ceiling.
5. Confirm the omitted `TagResource` cause is reachable over the wire and would satisfy no existing row: create a gateway through the suite's own fixture, then call `TagResource` with 51 distinct key/value pairs that break neither pair rule — the answer is 400 `ValidationException` with no `ErrorCode` and the message "… failed to satisfy constraint: a resource must carry at most 50 tags", a shape/code pairing no row in the table drives.
6. Confirm nothing holds the claim against a derivation, unlike the crate's two ARN censuses: `tests/all/region_scope_is_an_arn_validation_fault.rs:796-811` (`the_table_spans_every_arn_member_the_model_declares`) and the sibling rule at `tests/all/region_scope_refusal_is_the_operations_own.rs:466`. `validation_census_names_every_cause.rs` has only `every_operation_states_the_common_validation_exception_in_its_census` (:447-482), which checks for the literal string `` `ValidationException` (HTTP 400) `` in each file and derives no condition set.

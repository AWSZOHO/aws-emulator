Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 5e182332687f0c09ce41bcd138c5dd18f9ee62ac

# List read reports a token it DID issue for another registry as CannotParse, where the sibling search read reports the same class as FieldValidationFailed

_Filed: 2026-12-15T01:23:04Z_
_Operation: ListDiscoverableRegistryRecords | Class: error-response_

> _Note: this issue was identified against the code base at commit `5e182332687f0c09ce41bcd138c5dd18f9ee62ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has exactly two paginated reads, and `src/state/search_page.rs` gives them one taxonomy of why a `nextToken` names no page (`TokenRefusal::NotIssued` / `OtherSearch` / `Expired`). The search handler states the service-wide reading of that taxonomy in its own doc: a string the service NEVER issued is the modelled `CannotParse` reason, and a token it DID issue that this request may not resume with is a field-validation failure naming the member. The list handler does not apply that reading. `decode_next_token` collapses both outcomes into `None` — the authenticator check failing (a token this service never minted) and the payload naming a different registry than the request (a token this service DID mint, replayed against another registry) — and the one caller of it answers `crate::state::cannot_parse(..)` for both. Consequence: for the same class of mistake (replaying a genuine, service-issued page token against parameters it was not issued for) the two sibling reads answer in two different modelled shapes. The search read answers `ValidationException` with `reason: FieldValidationFailed` and a `fieldList` entry naming `nextToken`; the list read answers `ValidationException` with `reason: CannotParse` and `fieldList` absent (`crate::state::cannot_parse` sets `field_list: None`). `reason` is a modelled enum member of `ValidationException` and `fieldList` a modelled list member, so a client that reads either to tell "this value is not a token at all" from "this token does not belong to this request" is told the wrong thing by the list read.

## Evidence

The rule, stated in the sibling handler — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:1028-1032:
```
/// A string this service never issued cannot be parsed as a position at all, which is the
/// modelled `CannotParse` reason — the same reading the list read's token gets. A token it
/// did issue is a well-formed value that this request may not resume with, so it is a
/// field-validation failure naming the member and the rule it broke: the two rules
/// `nextToken`'s own doc states, the search's parameters and its lifetime.
```
and the code under it (same file, 1035-1043): `TokenRefusal::NotIssued => ...cannot_parse("nextToken is not a pagination token this service issued.")`, `TokenRefusal::OtherSearch => field_validation("nextToken", "the request must repeat the searchQuery, registryIds, filters and searchType of the request this pagination token was returned for.")`.

The list read, which admits in its own comment that it refuses both classes — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:214-216:
```
// Resume exactly after the record the previous page stopped on, so no record
// is repeated or skipped. A token this read did not issue — and one it issued for
// another registry — is refused.
```
and answers both with the CannotParse channel — same file, 237-246:
```
                None => {
                    return Err(
                        ListDiscoverableRegistryRecordsErrorModeled::ValidationException(
                            crate::state::cannot_parse(
                                "nextToken is not a pagination token this service issued for this registry.",
                            ),
                        )
                        .into(),
                    )
                }
```
The two outcomes are collapsed in `decode_next_token` itself — same file, 368-370:
```
    let decoded = crate::state::page_tokens::payload(key, token)?;
    let (named_registry, record_id) = decoded.strip_prefix(TOKEN_PREFIX)?.split_once(':')?;
    (named_registry == registry_id).then(|| record_id.to_string())
```

The two shapes that result — services/service-com-amazonaws-agentregistry-agentregistry/src/state.rs:386-392 (`cannot_parse`: `reason: REASON_CANNOT_PARSE`, `field_list: None`) versus state.rs:250-259 (`field_validation`: `reason: REASON_FIELD_VALIDATION_FAILED`, `field_list: Some(vec![ValidationExceptionField { name: member, .. }])`).

Test coverage: the existing test only pins the status, not the class — tests/all/discovery_read_path.rs:1635-1657 takes a token minted for `BULK_REGISTRY`, replays it against `REGISTRY` and asserts `status, 400` alone ("a token minted for another registry must be refused"), with no assertion on `reason` or `fieldList`; the not-issued rows above it (1626-1632) only assert that `reason` is some member of `VALIDATION_EXCEPTION_REASON_VALUES`. So nothing pins the conflation.

## Steps to Reproduce

1. Seed two registries through the Agent Registry control plane, each holding more than one APPROVED (discoverable) record — the harness `tests/all/discovery_read_path.rs::seeded_router` already builds this with `REGISTRY` and `BULK_REGISTRY`.
2. POST /registries/{BULK_REGISTRY}/discoverable-records-list with body {"maxResults": 1} and keep the `nextToken` from the 200 response — a token this service itself issued.
3. POST /registries/{REGISTRY}/discoverable-records-list with body {"nextToken": "<that token>"}. Observe 400 ValidationException with "reason": "CannotParse" and no "fieldList" member, i.e. the channel reserved for a value the service never issued.
4. POST /discoverable-records-search with {"searchQuery": "a", "registryIds": [REGISTRY], "maxResults": 1} over a registry with more matches than one page and keep its `nextToken`.
5. POST /discoverable-records-search again with that `nextToken` but a different `searchQuery`. Observe 400 ValidationException with "reason": "FieldValidationFailed" and "fieldList": [{"name": "nextToken", ...}].
6. Compare steps 3 and 5: both are "a token this service DID issue that this request may not resume with", and the two sibling paginated reads answer them in different modelled shapes, contradicting the reading the search handler's doc states for the service.

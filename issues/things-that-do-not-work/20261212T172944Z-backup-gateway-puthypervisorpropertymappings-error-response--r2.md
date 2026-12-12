Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: e2032517f1feda613a48a48c01d76e46796cb492

# PutHypervisorPropertyMappings' ValidationException census omits the tag-mapping body rule its handler answers with no ErrorCode

_Filed: 2026-12-12T17:29:44Z_
_Operation: PutHypervisorPropertyMappings | Class: error-response_

> _Note: this issue was identified against the code base at commit `e2032517f1feda613a48a48c01d76e46796cb492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`put_hypervisor_property_mappings.rs` carries a per-operation `## Errors` census that, for `ValidationException`, enumerates exactly which conditions take that shape and which `ErrorCode` each one carries: the unassociated-gateway precondition (`GATEWAY_OUT_OF_DATE`) and the resource-identifier gate (`INVALID_RESOURCE_ARN`). It names no third cause.

The handler under it answers a THIRD `ValidationException` — the prose-only AWS tag-pair rules on `VmwareToAwsTagMappings` (`crate::state::validate_tag_mappings` -> `validate_tag_pair`) — and that one carries `error_code: None`, i.e. no `ErrorCode` member at all. A client (or a maintainer) reading the census to predict what a put carrying a reserved `aws:` tag key or a tag value with a space is answered with would expect one of the two enumerated codes; it gets `ValidationException` with the `ErrorCode` member absent.

This is inconsistent with every sibling handler in this crate that has a rule of its own about the request BODY: `tag_resource.rs`, `put_bandwidth_rate_limit_schedule.rs` and `put_maintenance_start_time.rs` each list their body rule in the same `## Errors` entry beside the identifier-gate code. `PutHypervisorPropertyMappings` is the one that does not, even though its own module doc 80 lines above does describe the refusal — so the two halves of the same file disagree about what the operation's `ValidationException` set is.

The behaviour itself is exercised (`tests/all/aws_tag_rules_span_every_tag_pair.rs` drives `PutHypervisorPropertyMappings`), so the fix is to the error census, not to the handler: no response and no existing test changes.

## Evidence

The incomplete census — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/put_hypervisor_property_mappings.rs:102-110:
```
//! * `ValidationException` (HTTP 400) — the refusal for a hypervisor this store HOLDS that
//!   no gateway is associated with, `ErrorCode` [`crate::state::GATEWAY_OUT_OF_DATE`]. One of the errors
//!   this SERVICE models for every operation, which
//!   `smithy_query(query="operation",operation="PutHypervisorPropertyMappings")` therefore
//!   lists for this one (beside `InternalServerException` and `ThrottlingException`) even
//!   though the operation shape itself does not — hence `extra_errors` below. The same
//!   shape, with `ErrorCode` [`crate::state::INVALID_RESOURCE_ARN`], answers a
//!   `HypervisorArn` that identifies no hypervisor of this endpoint at all: one whose region
//!   segment is not this endpoint's, or whose resource type is not a hypervisor.
```

The third cause the handler really answers — same file, :226-235:
```rust
        crate::state::validate_tag_mappings(&input.vmware_to_aws_tag_mappings).map_err(
            |message| {
                PutHypervisorPropertyMappingsErrorModeled::ValidationException(
                    ValidationException {
                        error_code: None,
                        message: Some(message),
                    },
                )
            },
        )?;
```

The same file's module doc DOES state it — put_hypervisor_property_mappings.rs:25-29:
```
//! A mapping's AWS half is an Amazon Web Services tag pair — `AwsTagKey` and `AwsTagValue`
//! target the very shapes a resource tag's key and value do — so it satisfies the tag
//! rules the model states only in prose
//! ([`crate::state::validate_tag_mappings`]): a put carrying a reserved key or a value
//! with a space is refused with HTTP 400 `ValidationException` and nothing is written.
```

The sibling census that DOES enumerate the body rule — src/ops/tag_resource.rs:76-80:
```
//! * `ValidationException` (HTTP 400) — the service-common validation refusal: the two tag
//!   PAIR rules, the per-resource tag ceiling, and — with `ErrorCode`
//!   [`crate::state::INVALID_RESOURCE_ARN`] — a `ResourceARN` that identifies no resource of
//!   this endpoint at all: one whose region segment is not this endpoint's, or whose
//!   resource type is none of the three this service names.
```
and src/ops/put_bandwidth_rate_limit_schedule.rs:95-100:
```
//! * `ValidationException` (HTTP 400) — the refusal for a schedule whose intervals cannot
//!   hold together on one appliance, `ErrorCode`
//!   [`crate::state::BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID`] and the sentence
//!   [`crate::state::bandwidth_rate_limit_schedule_violation`] states: ...
```
and src/ops/put_maintenance_start_time.rs:95-97:
```
//! * `ValidationException` (HTTP 400) — the refusal for a request naming BOTH `DayOfWeek`
//!   and `DayOfMonth`, `ErrorCode`
//!   [`crate::state::MAINTENANCE_START_TIME_INVALID`]: ...
```

Test coverage of the behaviour the census omits — tests/all/aws_tag_rules_span_every_tag_pair.rs:84 lists `"PutHypervisorPropertyMappings"` among the operations the reserved-prefix / space-in-value rows are driven against, and tests/all/refusal_names_the_member_one_way.rs:55 and :213-220 drive the same operation with a `"VmwareToAwsTagMappings"` body.

## Steps to Reproduce

1. Read the `## Errors` block of services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/put_hypervisor_property_mappings.rs (lines 90-110): the `ValidationException` entry names exactly two causes and the `ErrorCode` each carries.
2. Read the handler body of the same file (lines 226-235): a third cause — `crate::state::validate_tag_mappings` — answers `ValidationException` with `error_code: None`, i.e. an `ErrorCode` the census never mentions.
3. Compare src/ops/tag_resource.rs:76-80, src/ops/put_bandwidth_rate_limit_schedule.rs:95-100 and src/ops/put_maintenance_start_time.rs:95-97: every other handler in this crate that has a request-BODY rule lists that rule in its own `ValidationException` census entry.
4. Over the wire: send `PutHypervisorPropertyMappings` with a well-formed `HypervisorArn` of a stored, gateway-served hypervisor, a valid `IamRoleArn`, and `VmwareToAwsTagMappings: [{"VmwareCategory":"c","VmwareTagName":"t","AwsTagKey":"aws:owner","AwsTagValue":"me"}]`.
5. Observe HTTP 400 `ValidationException` whose body carries a `Message` but no `ErrorCode` — a third shape/code pairing the operation's own error census does not predict.

Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: a98024774c875874c3399b8934486c99bd4f7a90

# The bandwidth-availability and activation-key-encoding verdicts are mapped to a refusal by hand in each handler, although every other shared verdict in this crate travels through a refusal trait

_Filed: 2026-12-14T00:29:28Z_
_Operation: CreateConnection | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a98024774c875874c3399b8934486c99bd4f7a90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one discipline for every verdict two or more handlers share: the verdict function answers `Option<String>`/`Result`, and the decision of WHICH modelled error class that verdict travels in — and how it is worded — lives in ONE place behind a refusal trait, so a handler supplies only the variant of its own channel. That discipline is implemented for the tag-input verdict (`TagInputRefusal`/`judge_tag_write`), the attach-point value verdict (`AttachPointValueRefusal`/`judge_attach_point_value`), the provider-value verdict (`ProviderRefusal`/`judge_provider_value`), the page-cursor verdict (`CursorRefusal`/`judge_cursor`), the environment-resolution verdict (`EnvironmentRefusal`/`environment_in_region_or_refuse`), the ARN verdicts (`ArnRefusal`/`ArnResourceRefusal`) and the gateway attach-point verdict (`direct_connect::AttachPointRefusal`).

Two shared verdicts are left out of it, and each is mapped to a refusal by hand once per handler that reaches it:

1. `crate::state::bandwidth_availability_violation` — the ONE availability rule both writers of a connection's bandwidth use — has its verdict turned into `InterconnectValidationException` separately in `CreateConnection` and in `UpdateConnection`.
2. `crate::state::activation_key_encoding_violation` — the ONE encoding rule both operations that take the member apply — has its verdict turned into `InterconnectValidationException` separately in `DescribeConnectionProposal` and in `AcceptConnectionProposal`.

In both pairs the shared helper already decides the message; what is duplicated is the class decision, so the two copies can drift: changing one site to `InterconnectClientException` (the class this crate uses for several other client faults, e.g. the environment-resolution and ARN-resource verdicts) leaves the other behind, and the two paths would then answer one and the same fault with two codes — precisely what the crate's own refusal-trait docs say a handler must not be able to do, and what both test suites require not to happen.

The fix is the crate's own established shape: a `BandwidthRefusal` / `ActivationKeyRefusal` trait plus a `judge_*` wrapper in `state.rs`, with each handler declaring only which variant of its channel the refusal travels in. Every response stays byte-identical and both existing suites keep passing.

## Evidence

The discipline the crate states for itself — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1898-1914 (`TagInputRefusal`):
```
/// Every operation of this service carries its own modelled error enum, so the rule
/// deciding WHICH refusal a verdict about the tags a request would write
/// ([`tag_write_violation`]) or the tag keys it names ([`reserved_tag_key_violation`])
/// calls for and what it says lives once — in [`judge_tag_write`] and
/// [`judge_tag_keys`] — and an operation that writes or removes tags supplies only
/// this: which variant of its own channel that refusal travels in. A handler therefore
/// cannot classify or word this refusal differently from its neighbour.
```
The same paragraph is restated for `ProviderRefusal` (state.rs:751-767), `AttachPointValueRefusal` (state.rs:985-1006), `CursorRefusal` (state.rs:2589-2603), `EnvironmentRefusal` (state.rs:2900-2917) and `ArnRefusal` (state.rs:1682-1698).

Bandwidth verdict, copy 1 — src/ops/create_connection.rs:343-352:
```
    if let Some(message) = crate::state::bandwidth_availability_violation(
        Some(&environment),
        &environment.environment_id,
        &input.bandwidth,
    ) {
        return Err(CreateConnectionErrorModeled::InterconnectValidationException(
            InterconnectValidationException { message },
        )
        .into());
    }
```
Bandwidth verdict, copy 2 — src/ops/update_connection.rs:227-238:
```
        if let Some(bandwidth) = input.bandwidth.as_deref() {
            if let Some(message) = crate::state::bandwidth_availability_violation(
                crate::state::environment_in_region(&region, &environment_id).as_ref(),
                &environment_id,
                bandwidth,
            ) {
                return Err(UpdateConnectionErrorModeled::InterconnectValidationException(
                    InterconnectValidationException { message },
                )
                .into());
            }
        }
```
Activation-key verdict, copy 1 — src/ops/describe_connection_proposal.rs:169-177:
```
        if let Some(message) = crate::state::activation_key_encoding_violation(&input.activation_key)
        {
            return Err(
                DescribeConnectionProposalErrorModeled::InterconnectValidationException(
                    InterconnectValidationException { message },
                )
                .into(),
            );
        }
```
Activation-key verdict, copy 2 — src/ops/accept_connection_proposal.rs:215-222:
```
    if let Some(message) = crate::state::activation_key_encoding_violation(&input.activation_key) {
        return Err(
            AcceptConnectionProposalErrorModeled::InterconnectValidationException(
                InterconnectValidationException { message },
            )
            .into(),
        );
    }
```
The helpers themselves already own the wording and return a plain verdict: state.rs:1305-1319 (`bandwidth_availability_violation`) and state.rs:1511-1513 (`activation_key_encoding_violation`).

Tests that pin both pairs and must stay unchanged: tests/all/bandwidth_availability.rs:10-12 — "Both operations reach the same rule, so these suites drive it through BOTH and require the two answers to agree byte for byte: the status, the error code and the message" (`both_writers_refuse_a_bandwidth_the_environment_does_not_offer`, line 121; `both_writers_accept_every_bandwidth_the_environment_offers`, line 225); and tests/all/activation_key_is_base64.rs:14-17 — "The two operations that carry the member … answer one and the same text identically" (`an_activation_keys_encoding_is_judged_before_the_proposal_is_resolved`, line 288).

Not the already-fixed finding: issue 20261024T233253Z-interconnect-createconnection-maintainability removed the duplicated RULE by extracting `bandwidth_availability_violation`; the verdict-to-refusal MAPPING quoted above is what remains, and it is the same gap the later fixed issues 20261205T045443Z (tag-input), 20261207T201633Z (attach-point member constraint), 20261211T024355Z (provider/attach-point filters) and 20261119T021555Z (page cursor) closed for every other shared verdict.

## Steps to Reproduce

1. Read src/state.rs:1898-1914 (and the identical paragraphs on ProviderRefusal, AttachPointValueRefusal, CursorRefusal, EnvironmentRefusal, ArnRefusal): a verdict shared by two handlers is classified and worded in ONE place, and a handler supplies only which variant of its channel the refusal travels in.
2. Read src/ops/create_connection.rs:343-352 and src/ops/update_connection.rs:227-238: the bandwidth-availability verdict is classified as InterconnectValidationException independently in each handler, with no shared trait.
3. Read src/ops/describe_connection_proposal.rs:169-177 and src/ops/accept_connection_proposal.rs:215-222: the activation-key-encoding verdict is classified independently in each handler too.
4. Change one site of either pair to a different modelled class (e.g. InterconnectClientException): nothing forces the sibling to follow, and tests/all/bandwidth_availability.rs ("require the two answers to agree byte for byte") / tests/all/activation_key_is_base64.rs ("answer one and the same text identically") then fail, showing the drift the shared traits exist to prevent.
5. Add a `BandwidthRefusal` / `ActivationKeyRefusal` trait with a `judge_*` wrapper in state.rs beside the existing ones and have each handler implement only the variant mapping: both suites pass unchanged and every response stays byte-identical.

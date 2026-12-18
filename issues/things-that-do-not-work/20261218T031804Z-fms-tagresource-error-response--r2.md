Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: d94e039672f19a352a48e25a57544b0da35c2364

# The ResourceArn form refusal answers the synthetic ValidationException although the tagging operations model InvalidInputException, breaking the crate's own "use the modelled client-input error" rule

_Filed: 2026-12-18T03:18:04Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `d94e039672f19a352a48e25a57544b0da35c2364`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three tagging doors (`TagResource`, `UntagResource`, `ListTagsForResource`) refuse a malformed `ResourceArn` with the crate's SYNTHETIC `ValidationException` (`crate::scaffolded::Scaffolded::validation`), a shape that is in no service model, even though all three operations declare the modelled `InvalidInputException` ("The parameters of the request were invalid") in their own error unions.

This contradicts the rule the crate states for exactly this choice in `src/scaffolded.rs`, and it contradicts the way every other handler in the crate applies that rule: each handler that reaches for `Scaffolded::validation` first states that its operation models no client-input error (`ListPolicies`, `ListMemberAccounts`, `ListAppsLists`, `ListProtocolsLists`, `ListComplianceStatus`, `ListAdminAccountsForOrganization`, `PutNotificationChannel` — and the model confirms none of them lists `InvalidInputException`), while every handler whose operation DOES list it returns the modelled shape (`ListResourceSets`, `ListAdminsManagingAccount`, `ListResourceSetResources`, `ListDiscoveredResources`, `GetProtectionStatus`, `ListThirdPartyFirewallFirewallPolicies`).

The inconsistency is visible inside a single handler: `tag_resource.rs` answers the ARN-form defect with the synthetic shape and, six lines later, answers the duplicate-tag-key defect — a caller programming error of exactly the same class, from the same `crate::state` family of shared checks — with the modelled `InvalidInputException`. So one operation reports two "your parameters were invalid" refusals under two different wire error codes, and a client matching on the modelled union never sees the first one.

Consequence on the wire: `__type` is `ValidationException` (a code the FMS model declares for no operation) instead of `InvalidInputException`, so an SDK's generated error matcher for these operations falls through to "unmodeled error" for a plain malformed-ARN request.

## Evidence

The crate's own rule, `services/service-com-amazonaws-fms-awsfms-20180101/src/scaffolded.rs:328-333` (doc of `Scaffolded::validation`):
```
    /// If this service's model declares its own `ValidationException` (or another
    /// client-input error) use THAT: the modeled shape may carry members beyond
    /// `message` — a `reason`, a field list — and a real client reads them. When the
    /// operation already lists it, it is a plain variant on the generated error enum;
```

The three operations DO list such an error. `smithy_query(query="operation", operation="TagResource,UntagResource,ListTagsForResource")` returns for each of them:
`{"shape": "InvalidInputException", "errorKind": "client", "httpError": 400}`, and the model documents that shape as "The parameters of the request were invalid." The same is denormalized in `services/service-com-amazonaws-fms-awsfms-20180101/OPERATIONS.md:230` (`ListTagsForResource` — `Errors: ... InvalidInputException (HTTP 400) ...`), `:279` (`TagResource`) and `:285` (`UntagResource`).

The code that breaks it — `src/ops/tag_resource.rs:178-184`:
```
        // The ARN's FORM FIRST: a string that is not an ARN at all is a caller
        // programming error, refused before anything is looked up or written.
        // The modelled `ResourceArn` pattern cannot express this, so the service
        // check does — as a 400 `ValidationException`, never a 501.
        if let Some(reason) = crate::state::arn_format_error(&input.resource_arn) {
            return Err(crate::scaffolded::Scaffolded::validation(reason));
        }
```
and, in the SAME handler six lines later, `src/ops/tag_resource.rs:190-197`:
```
        if let Some(message) = crate::state::duplicate_tag_key_message(&input.tag_list) {
            return Err(TagResourceErrorModeled::InvalidInputException(
                InvalidInputException {
                    message: Some(message),
                },
            )
            .into());
        }
```
The shared check behind the second one states that the modelled shape is the right channel for a bad `TagList` — `src/state.rs:2852-2855`:
```
/// The rule is about the `TagList` a request carries, not about one operation,
/// so EVERY operation that writes one — the tagging operation and each resource
/// writer whose input carries a `TagList` — refuses it here, with the modelled
/// `InvalidInputException` and this one wording.
```
The same synthetic refusal is repeated at `src/ops/untag_resource.rs:171-173` and `src/ops/list_tags_for_resource.rs:181-183`.

Siblings that follow the rule — `src/ops/list_resource_sets.rs:193-211`:
```
        // The refusal is a bad request, not an invented page: the modelled
        // `InvalidInputException` is exactly "the parameters of the request were
        // invalid".
        ...
                    return Err(ListResourceSetsErrorModeled::InvalidInputException(
```
and `src/ops/list_resource_set_resources.rs:226-236`, `src/ops/list_discovered_resources.rs:273-287`, `src/ops/list_admins_managing_account.rs:184-194` (all "the modelled `InvalidInputException`").

Siblings that legitimately use the synthetic shape each say WHY — `src/ops/list_policies.rs:206-215`:
```
        // token naming no boundary of this page is refused as a bad request
        // rather than resumed from as an arbitrary key.
        ... "The model declares no client-input error for ListPolicies, so a
```
(and the model confirms `ListPolicies` declares `InternalErrorException`, `InvalidOperationException`, `LimitExceededException`, `ResourceNotFoundException` only). `src/ops/put_notification_channel.rs:247-251` is the same case: that operation's union carries no `InvalidInputException`, so the synthetic shape there is correct.

Test coverage: `tests/all/arn_form_single_rule.rs:264-298` currently asserts `(400, "ValidationException")` for every malformed row across all three tagging operations; the module doc (`:16-18`) describes the assertion but states no reason for preferring the synthetic code over the modelled one — the stated purpose of the suite is that the FORM rule is read once ("for exactly the strings the batch operations report as NOT_VALID_ARN, and for no others"), which a modelled `InvalidInputException` satisfies unchanged. `tests/all/tagging_refusals_across_resource_kinds.rs` and `tests/all/tag_list_duplicate_keys_on_writers.rs` cover the adjacent modelled refusal.

## Steps to Reproduce

1. Start the emulator and POST `/` with `X-Amz-Target: AWSFMS_20180101.TagResource` and body `{"ResourceArn": "this-is-not-an-arn-at-all", "TagList": [{"Key": "stage", "Value": "test"}]}`.
2. Observe the 400 body carries `__type` / error code `ValidationException` — a shape `smithy_query(query="operation", operation="TagResource")` shows is in none of TagResource's declared errors.
3. POST the same target with a well-formed body that repeats a tag key, e.g. `{"ResourceArn": "arn:aws:fms:us-east-1:000000000000:policy/abc", "TagList": [{"Key": "a", "Value": "1"}, {"Key": "a", "Value": "2"}]}`, and observe the 400 body carries the MODELLED `InvalidInputException` instead — two refusals of the same class from one handler under two different wire codes.
4. Repeat step 1 against `UntagResource` (`{"ResourceArn": "t", "TagKeys": ["stage"]}`) and `ListTagsForResource` (`{"ResourceArn": "arn:"}`): both answer the same synthetic `ValidationException` although both declare `InvalidInputException`.
5. Compare with `ListResourceSets` given `{"NextToken": "zz"}`, which answers the modelled `InvalidInputException` because that operation declares it — the rule `src/scaffolded.rs:328-333` states, applied.

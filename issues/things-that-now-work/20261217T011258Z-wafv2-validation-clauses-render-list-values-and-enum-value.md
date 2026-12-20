Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-check-capacity-headers-match-scope-enum
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-check-capacity-headers-match-scope-enum wafv2-list-resources-for-web-acl-resource-type-enum wafv2-web-acl-block-response-headers-minimum-count wafv2-logging-redacted-json-body-included-path-length
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CheckCapacity|4xx->4xx|$.message
Issue-Key: wafv2|ListResourcesForWebACL|4xx->4xx|$.message
Issue-Key: wafv2|CreateWebACL|4xx->4xx|$.message
Issue-Key: wafv2|PutLoggingConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Validation clauses render list values and enum value sets unlike WAF

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckCapacity

## Description
Four causes in how the request-boundary validator STATES a violation. In all four the status (400) and the code (`ValidationException`) are right and only the `message` diverges; the component is this service's constraint-clause renderer (the `constraint_clauses` component of `services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs`).

Cause 1 of 4: the enum value set for a header `MatchScope` is listed in the wrong order.
AWS: recorded behavior — "1 validation error detected: Value 'KEYS' at 'rules.1.member.statement.regexMatchStatement.fieldToMatch.headers.matchScope' failed to satisfy constraint: Member must satisfy enum value set: [ALL, VALUE, KEY]". Fixed text: the sentence and the bracketed set in that order; variable: the rejected value and the member path. (Smithy declares `MapMatchScope` as ALL, KEY, VALUE — WAF's message does NOT use the model's declaration order, so the recording is the requirement.)
Emulator: identical except the set is rendered `[ALL, KEY, VALUE]`.
Why: a client that parses the allowed-value list out of the message, or asserts on the message, sees a set WAF never emits.
Fix: the clause renderer's enum-set ordering for `MapMatchScope`.
Traces: wafv2-check-capacity-headers-match-scope-enum#task#3 (cluster also covers #task#4).

Cause 2 of 4: the `ResourceType` enum value set is listed in the wrong order.
AWS: recorded behavior — "… Value 'CLOUDFRONT' at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [APPLICATION_LOAD_BALANCER, COGNITO_USER_POOL, APP_RUNNER_SERVICE, AGENTCORE_GATEWAY, ELB_PROXY, AMPLIFY, AMPLIFY_GEN_3, VERIFIED_ACCESS_INSTANCE, APPSYNC, API_GATEWAY]".
Emulator: the same sentence with the set in the model's declaration order ([APPLICATION_LOAD_BALANCER, API_GATEWAY, APPSYNC, COGNITO_USER_POOL, APP_RUNNER_SERVICE, VERIFIED_ACCESS_INSTANCE, AMPLIFY, AMPLIFY_GEN_3, ELB_PROXY, AGENTCORE_GATEWAY]).
Why: as cause 1.
Fix: as cause 1, for `ResourceType`.
Traces: wafv2-list-resources-for-web-acl-resource-type-enum#task#3 (cluster also covers #task#4).

Cause 3 of 4: an empty list is echoed as a word count rather than as a list.
AWS: recorded behavior — "1 validation error detected: Value '[]' at 'defaultAction.block.customResponse.responseHeaders' failed to satisfy constraint: Member must have length greater than or equal to 1" (Smithy: `CustomHTTPHeaders` `@length(min 1)`). The rejected LIST is echoed in bracket notation; its elements are the variable part.
Emulator: the same sentence with "Value '0 items'".
Why: as cause 1 — the echoed value no longer shows what was sent.
Fix: the clause renderer's rendering of a list value.
Traces: wafv2-web-acl-block-response-headers-minimum-count#task#1.

Cause 4 of 4: an element violation inside `IncludedPaths` is reported against the element rather than against the list, with only one of the element's constraints.
AWS: recorded behavior — "1 validation error detected: Value '[<the path>]' at 'loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.includedPaths' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^(([/])|([/](([^~])|(~[01]))+))$]". So: the LIST is echoed (bracketed), the path names the list member, and the element's whole constraint set is listed in that order. Smithy: `JsonMatchPattern.IncludedPaths` -> `JsonPointerPaths` `@length(min 1)` over `JsonPointerPath` `@length(1..512)` `@pattern(^(([/])|([/](([^~])|(~[01]))+))$)`.
Emulator: "Value '<the path, elided at 256 bytes>' at 'loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.includedPaths.1.member' failed to satisfy constraint: Member must have length less than or equal to 512" — the element value, the element path, and a single constraint.
Why: a caller is told only one of the three rules the element must satisfy, and at a path WAF never reports.
Fix: the clause renderer's element-constraint form (echo the list, name the list path, list the element constraint set). The value elision in the emulator's rendering is the separate `echoed` defect filed as the long-value truncation issues.
Traces: wafv2-logging-redacted-json-body-included-path-length#task#4.

Related but not covering: 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence.md asks for the same renderer to be corrected for MAP KEY violations; neither of its two causes is any of the four here.

## Evidence
All four clusters: verdict `mismatch`, divergent key `$.message` only.
Cause 1 — expected set '[ALL, VALUE, KEY]', actual '[ALL, KEY, VALUE]'.
Cause 2 — expected '[APPLICATION_LOAD_BALANCER, COGNITO_USER_POOL, APP_RUNNER_SERVICE, AGENTCORE_GATEWAY, ELB_PROXY, AMPLIFY, AMPLIFY_GEN_3, VERIFIED_ACCESS_INSTANCE, APPSYNC, API_GATEWAY]', actual the model declaration order.
Cause 3 — expected "Value '[]'", actual "Value '0 items'".
Cause 4 — expected the bracketed list at '…includedPaths' with the three-constraint set, actual the elided element value at '…includedPaths.1.member' with one constraint.

## Steps to Reproduce
1. CheckCapacity with a RegexMatchStatement whose FieldToMatch.Headers.MatchScope is 'KEYS' (wafv2-check-capacity-headers-match-scope-enum#task#3): compare the bracketed enum set in `message`.
2. ListResourcesForWebACL with ResourceType 'CLOUDFRONT' (wafv2-list-resources-for-web-acl-resource-type-enum#task#3): same comparison.
3. CreateWebACL whose DefaultAction.Block.CustomResponse.ResponseHeaders is an empty list (wafv2-web-acl-block-response-headers-minimum-count#task#1): expect "Value '[]'".
4. PutLoggingConfiguration with a RedactedFields JsonBody MatchPattern IncludedPaths element of 513 characters (wafv2-logging-redacted-json-body-included-path-length#task#4): expect the list echoed at the includedPaths path with the element's three constraints.

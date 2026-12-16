Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.create-topic-with-a-policy-over-30-kib-rejected-and-creates-nothing sns.topic-policy-over-30-kib-rejected sns.topic-policy-statement-over-200-principals-rejected sns.filter-policy-wildcard-complexity-over-one-hundred-points-rejected sns.filter-policy-wildcard-pattern-with-four-wildcards-rejected sns.wildcard-complexity-over-100-points-across-fields-rejected-and-exactly-100-accepted sns.wildcard-pattern-with-four-wildcards-rejected-and-the-three-wildcard-policy-keeps-filtering sns.message-body-filter-nesting-level-multiplies-combinations-past-150-rejected sns.anything-but-list-mixing-numbers-and-strings-or-empty-rejected sns.numeric-range-filter-with-inverted-or-repeated-bounds-rejected
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.create-topic-with-a-policy-over-30-kib-rejected-and-creates-nothing|_refused#9|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: sns.topic-policy-over-30-kib-rejected|_refused#10|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: sns.topic-policy-statement-over-200-principals-rejected|_refused#18|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: sns.filter-policy-wildcard-complexity-over-one-hundred-points-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: sns.filter-policy-wildcard-pattern-with-four-wildcards-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: sns.wildcard-complexity-over-100-points-across-fields-rejected-and-exactly-100-accepted|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: sns.wildcard-pattern-with-four-wildcards-rejected-and-the-three-wildcard-policy-keeps-filtering|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: sns.message-body-filter-nesting-level-multiplies-combinations-past-150-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: sns.anything-but-list-mixing-numbers-and-strings-or-empty-rejected|_refused#18|AssertionError|raise AssertionError(f"expected a refusal, the call returned {accepted!r}")
Issue-Key: sns.numeric-range-filter-with-inverted-or-repeated-bounds-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# sns: 6 net-new causes — topic-policy size and principal caps, filter-policy wildcard/combination complexity limits, anything-but mixed lists and inverted numeric ranges are all accepted instead of refused

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetSubscriptionAttributes

## Description
Six independent SNS validation limits are not enforced: each call AWS refuses with InvalidParameter (Smithy: InvalidParameterException -> awsQueryError code InvalidParameter, HTTP 400) is accepted with HTTP 200 by the emulator, and the oversized/illegal value is stored.

Cause 1 of 6 — topic access policy over 30 KiB is accepted.
AWS: an SNS topic access policy is capped at 30 KiB. CreateTopic with Attributes.Policy one byte over the cap is refused InvalidParameter, message 'Invalid parameter: Attributes Reason: Policy is too large', and no topic is created (a following GetTopicAttributes answers NotFound 'Topic does not exist'); SetTopicAttributes(AttributeName=Policy) one byte over the cap is refused InvalidParameter, message 'Invalid parameter: Policy is too large', and the previously stored policy is kept. Fixed text is the whole message; only the operation decides which of the two forms applies. Smithy: CreateTopic/SetTopicAttributes both model InvalidParameterException (InvalidParameter, 400).
Emulator: both calls return 200 — CreateTopic mints the topic ARN, SetTopicAttributes stores the over-size policy.
Why: a client that relies on the 30 KiB ceiling to guard its policy writer never sees the refusal, so an over-size policy is stored in the emulator and refused the moment the same code runs against AWS.
Fix: the Policy attribute validation shared by the CreateTopic and SetTopicAttributes handlers of the SNS service crate.
Traces: sns.create-topic-with-a-policy-over-30-kib-rejected-and-creates-nothing, sns.topic-policy-over-30-kib-rejected.

Cause 2 of 6 — a policy statement naming more than 200 principals is accepted.
AWS: one topic-policy statement names at most 200 distinct principals; 201 is refused InvalidParameter with the message 'Invalid parameter: Policy statement with too many principals!' (fixed text in full) and the stored policy is unchanged. Repeated copies of one principal collapse to that single principal.
Emulator: SetTopicAttributes with 201 principals returns 200 and replaces the stored policy.
Why: the per-statement principal cap is invisible, so a caller builds policies the real service rejects.
Fix: the topic-policy parser/validator behind SetTopicAttributes.
Traces: sns.topic-policy-statement-over-200-principals-rejected.

Cause 3 of 6 — filter-policy wildcard complexity limits are not enforced.
AWS: a subscription FilterPolicy is scored for wildcard complexity — each field's score is (sum of pattern points) x (number of patterns), summed over fields, capped at 100 points, and one pattern may carry at most three wildcards. A policy over 100 points is refused InvalidParameter 'Invalid parameter: Wildcard complexity too high'; a pattern with four wildcards is refused InvalidParameter 'Invalid parameter: Wildcard complexity too high: pattern exceeds maximum allowed wildcards'. Both messages are entirely fixed text. The refused update leaves the stored policy in place and the subscription keeps filtering by it.
Emulator: SetSubscriptionAttributes(FilterPolicy=...) returns 200 for 11 single-wildcard patterns on one field (121 points), for 7+8 patterns over two fields, for 100+1 points over two fields, and for a four-wildcard pattern, and overwrites the stored policy.
Why: a caller gets filtering behaviour the real service refuses to install, and loses the policy it thought was retained.
Fix: filter-policy complexity scoring in the SNS Subscribe / SetSubscriptionAttributes validation path.
Traces: sns.filter-policy-wildcard-complexity-over-one-hundred-points-rejected, sns.filter-policy-wildcard-pattern-with-four-wildcards-rejected, sns.wildcard-complexity-over-100-points-across-fields-rejected-and-exactly-100-accepted, sns.wildcard-pattern-with-four-wildcards-rejected-and-the-three-wildcard-policy-keeps-filtering.

Cause 4 of 6 — the 150-combination filter-policy limit is not enforced.
AWS: a FilterPolicy's value combinations (the product of the value counts along nesting levels) are capped at 150. 50 values three levels deep (150) is stored; 51 three levels deep is refused InvalidParameter 'Invalid parameter: FilterPolicy: Filter policy is too complex' (fixed text) and the stored policy is unchanged.
Emulator: the 51-value nesting returns 200 and replaces the stored policy.
Why: the same policy is accepted in the emulator and refused by AWS, so a filter that cannot exist in production is exercised in test.
Fix: combination counting in the filter-policy validator.
Traces: sns.message-body-filter-nesting-level-multiplies-combinations-past-150-rejected.

Cause 5 of 6 — anything-but lists mixing numbers and strings, and empty anything-but lists, are accepted.
AWS: refuses with InvalidParameter and the message 'Invalid parameter: FilterPolicy: Inside anything but list, either all values are number or string, mixed type is not supported' followed by the parser locator line ' at [Source: (String)"<the policy JSON as submitted>"; line: 1, column: <1-based column just past the offending token>]'. Fixed text is the reason sentence and the locator template; the JSON and column come from the request. The stored policy is unchanged.
Emulator: SetSubscriptionAttributes accepts both the mixed list and the empty list (no error raised at all).
Why: a malformed filter policy is silently installed and never matches as the author expects.
Fix: anything-but operand validation in the filter-policy parser.
Traces: sns.anything-but-list-mixing-numbers-and-strings-or-empty-rejected.

Cause 6 of 6 — numeric ranges with inverted or repeated bounds are accepted.
AWS: {"numeric": [">", 10, "<", 5]} and {"numeric": [">", 1, ">=", 5]} are refused InvalidParameter on SetSubscriptionAttributes, and on Subscribe the same reason appears under the Attributes prefix ('Invalid parameter: Attributes Reason: ' + the same reason text); a refused Subscribe creates no subscription and the refused SetSubscriptionAttributes leaves the stored range policy in place.
Emulator: both the inverted and the two-lower-bound range return 200 and are stored.
Why: a nonsensical range filter is installed, so delivery decisions in the emulator cannot match the real service.
Fix: numeric-operator validation in the filter-policy parser (shared by Subscribe and SetSubscriptionAttributes).
Traces: sns.numeric-range-filter-with-inverted-or-repeated-bounds-rejected.

## Evidence
Cause 1: expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: Policy is too large') from CreateTopic; got 200 {'TopicArn': 'arn:aws:sns:us-west-2:<acct>:<name>'}. Expected ('InvalidParameter', 'Invalid parameter: Policy is too large') from SetTopicAttributes; got 200 (empty response).
Cause 2: expected ('InvalidParameter', 'Invalid parameter: Policy statement with too many principals!'); got 200.
Cause 3: expected ('InvalidParameter', 'Invalid parameter: Wildcard complexity too high') and ('InvalidParameter', 'Invalid parameter: Wildcard complexity too high: pattern exceeds maximum allowed wildcards'); got 200 in all four checks.
Cause 4: expected ('InvalidParameter', 'Invalid parameter: FilterPolicy: Filter policy is too complex'); got 200.
Cause 5: expected ('InvalidParameter', 'Invalid parameter: FilterPolicy: Inside anything but list, either all values are number or string, mixed type is not supported\n at [Source: (String)"..."; line: 1, column: N]'); the call returned None (accepted).
Cause 6: expected InvalidParameter with the range reason; the call returned a 200 response.

## Steps to Reproduce
1. CreateTopic with Attributes={'Policy': <30721-byte policy>} and SetTopicAttributes(AttributeName='Policy') with the same — both are accepted.
2. SetTopicAttributes(AttributeName='Policy') with one statement naming 201 distinct principals — accepted.
3. SetSubscriptionAttributes(AttributeName='FilterPolicy') with 11 single-wildcard patterns on one field, with 7+8 patterns over two fields, and with the pattern 'img-*-v*.p*g*' — all accepted.
4. SetSubscriptionAttributes with 51 values nested three levels deep — accepted.
5. SetSubscriptionAttributes with {'tier': [{'anything-but': [100, 'gold']}]} and {'tier': [{'anything-but': []}]} — accepted.
6. SetSubscriptionAttributes with {'weight': [{'numeric': ['>', 10, '<', 5]}]} and {'weight': [{'numeric': ['>', 1, '>=', 5]}]} — accepted.

Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.fifo-topic-attribute-value-other-than-true-or-false-rejected-and-creates-nothing sns__sqs.topic-and-subscription-attribute-validation-messages-rejected sns__sqs.anything-but-suffix-with-a-numeric-operand-is-refused-and-the-stored-policy-keeps-filtering sns__sqs.cidr-attribute-policy-past-32-bits-is-rejected-and-a-24-block-matches-array-members sns__sqs.redrive-policy-naming-a-topic-as-dead-letter-target-rejected sns__sqs.redrive-policy-without-a-dead-letter-target-rejected-and-the-prior-queue-kept
Issue-Key: sns__sqs.fifo-topic-attribute-value-other-than-true-or-false-rejected-and-creates-nothing|run#8|AssertionError|assert got == ("InvalidParameter", "Invalid parameter: Attributes Reason: FifoTopic: "
Issue-Key: sns__sqs.topic-and-subscription-attribute-validation-messages-rejected|_refused#11|AssertionError|raise AssertionError(f"expected InvalidParameter, but the call was accepted: {result!r}")
Issue-Key: sns__sqs.anything-but-suffix-with-a-numeric-operand-is-refused-and-the-stored-policy-keeps-filtering|run#14|AssertionError|assert got == ("InvalidParameter", want_msg), f"a numeric suffix operand was answered {got!r}"
Issue-Key: sns__sqs.cidr-attribute-policy-past-32-bits-is-rejected-and-a-24-block-matches-array-members|run#11|AssertionError|assert message == expected_message, f"refusal message {message!r}, expected {expected_message!r}"
Issue-Key: sns__sqs.redrive-policy-naming-a-topic-as-dead-letter-target-rejected|run#14|AssertionError|assert got == expected, f"expected Subscribe to be refused with {expected!r}, got {got!r}"
Issue-Key: sns__sqs.redrive-policy-without-a-dead-letter-target-rejected-and-the-prior-queue-kept|run#13|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# sns__sqs: 6 net-new causes in SNS attribute refusals — FifoTopic value fault reported as 'Topic Name', unsigned/duplicate policy Sids accepted, and four filter/redrive reasons worded by the emulator

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetTopicAttributes

## Description
Six independent refusal-fidelity causes on SNS's topic- and subscription-attribute surface. All use code InvalidParameter (Smithy: InvalidParameterException -> awsQueryError InvalidParameter, HTTP 400) where AWS does, but the message — or, in cause 6, the refusal itself — diverges.

Cause 1 of 6 — CreateTopic with a non-boolean FifoTopic blames the topic name.
AWS: CreateTopic with Attributes={'FifoTopic': '<not true/false>'} is refused InvalidParameter with 'Invalid parameter: Attributes Reason: FifoTopic: Invalid value [<the submitted value>]. Must be true or false.' — everything but the bracketed value is fixed text — and no topic is created (GetTopicAttributes then answers NotFound 'Topic does not exist').
Emulator: answers 'Invalid parameter: Topic Name', pointing at a parameter that was valid.
Why: the caller is told its topic name is wrong when the fault is the attribute value, so the actual mistake is undiscoverable from the error.
Fix: the FifoTopic attribute validation in the CreateTopic handler.
Traces: sns__sqs.fifo-topic-attribute-value-other-than-true-or-false-rejected-and-creates-nothing.

Cause 2 of 6 — a topic Policy whose statements lack or repeat a Sid is accepted.
AWS: SetTopicAttributes(AttributeName=Policy) with two statements carrying no Sid, or two statements carrying the same Sid, is refused InvalidParameter with 'Invalid parameter: Every policy statement must have a unique ID' (fixed text in full), and the stored policy is unchanged.
Emulator: both policies are accepted with HTTP 200 and replace the stored policy.
Why: a malformed access policy that AWS would never store is installed, so the emulator's authorization state cannot be reproduced in production.
Fix: statement-id validation in the SNS topic-policy validator behind SetTopicAttributes.
Traces: sns__sqs.topic-and-subscription-attribute-validation-messages-rejected.

Cause 3 of 6 — an anything-but suffix with a numeric operand gets the wrong reason text.
AWS: {'code':[{'anything-but':{'suffix':7}}]} is refused InvalidParameter with 'Invalid parameter: FilterPolicy: prefix/suffix match pattern must be a string' followed by ' at [Source: (String)"<the policy JSON as submitted>"; line: 1, column: <1-based column just past the unquoted operand>]'. The reason sentence and locator template are fixed text; the JSON and column come from the request. The stored policy is unchanged.
Emulator: answers 'Invalid parameter: FilterPolicy: code: suffix takes a string, or {"equals-ignore-case": "<string>"}' with the same locator.
Why: the reason sentence differs, so clients matching the service text (or surfacing it to users) diverge.
Fix: prefix/suffix operand validation messages in the filter-policy parser.
Traces: sns__sqs.anything-but-suffix-with-a-numeric-operand-is-refused-and-the-stored-policy-keeps-filtering.

Cause 4 of 6 — a CIDR filter past 32 mask bits gets the wrong reason text.
AWS: a FilterPolicy carrying an IPv4 cidr whose mask exceeds 32 bits is refused InvalidParameter with 'Invalid parameter: Attributes Reason: FilterPolicy: IPv4 mask bits must be < 32' (fixed text in full).
Emulator: answers 'Invalid parameter: Attributes Reason: FilterPolicy: <field>: cidr takes an IPv4 or IPv6 CIDR block' plus a parser locator — a generic 'not a CIDR' reason rather than the mask-bits rule.
Why: the caller cannot tell an out-of-range mask from a syntactically broken block, and the documented rule is not surfaced.
Fix: cidr operand validation in the filter-policy parser.
Traces: sns__sqs.cidr-attribute-policy-past-32-bits-is-rejected-and-a-24-block-matches-array-members.

Cause 5 of 6 — the 'topic as dead-letter target' refusal omits the Attributes prefix.
AWS: Subscribe whose Attributes.RedrivePolicy names an SNS topic as deadLetterTargetArn is refused InvalidParameter with 'Invalid parameter: Attributes Reason: RedrivePolicy: deadLetterTargetArn must be a SQS queue' — when the fault is in the Attributes map, the reason is carried under the 'Attributes Reason: ' prefix.
Emulator: answers 'Invalid parameter: RedrivePolicy: deadLetterTargetArn must be a SQS queue' — the prefix naming the faulting member is missing.
Why: clients keyed on which request member AWS blames lose that information.
Fix: error prefixing for attribute-map faults in the Subscribe/SetSubscriptionAttributes validators.
Traces: sns__sqs.redrive-policy-naming-a-topic-as-dead-letter-target-rejected.

Cause 6 of 6 — an empty RedrivePolicy gets a generic 'missing required value'.
AWS: a RedrivePolicy with no deadLetterTargetArn is refused InvalidParameter with 'Invalid parameter: RedrivePolicy: Missing deadLetterTargetArn attribute' (fixed text; the member name is the missing attribute) and the subscription keeps its prior dead-letter queue.
Emulator: answers 'Invalid parameter: RedrivePolicy: missing required value', naming no attribute.
Why: the message does not say which attribute is missing, so the caller cannot act on it.
Fix: the RedrivePolicy required-member message in the subscription-attribute validator.
Traces: sns__sqs.redrive-policy-without-a-dead-letter-target-rejected-and-the-prior-queue-kept.

## Evidence
Cause 1: expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: FifoTopic: Invalid value [yes]. Must be true or false.'); got ('InvalidParameter', 'Invalid parameter: Topic Name').
Cause 2: expected ('InvalidParameter', 'Invalid parameter: Every policy statement must have a unique ID') for two Sid-less statements and for two statements sharing one Sid; the call was accepted (HTTP 200).
Cause 3: expected 'Invalid parameter: FilterPolicy: prefix/suffix match pattern must be a string\n at [Source: (String)"{"code":[{"anything-but":{"suffix":7}}]}"; line: 1, column: 37]'; got 'Invalid parameter: FilterPolicy: code: suffix takes a string, or {"equals-ignore-case": "<string>"}\n at [...]'.
Cause 4: expected 'Invalid parameter: Attributes Reason: FilterPolicy: IPv4 mask bits must be < 32'; got 'Invalid parameter: Attributes Reason: FilterPolicy: origin: cidr takes an IPv4 or IPv6 CIDR block\n at [...]'.
Cause 5: expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: RedrivePolicy: deadLetterTargetArn must be a SQS queue'); got ('InvalidParameter', 'Invalid parameter: RedrivePolicy: deadLetterTargetArn must be a SQS queue').
Cause 6: expected ('InvalidParameter', 'Invalid parameter: RedrivePolicy: Missing deadLetterTargetArn attribute'); got ('InvalidParameter', 'Invalid parameter: RedrivePolicy: missing required value').

## Steps to Reproduce
1. CreateTopic(Name=n, Attributes={'FifoTopic': 'yes'}) and ('1') — wrong message.
2. SetTopicAttributes(AttributeName='Policy') with two statements lacking Sid, then with two sharing one Sid — both accepted.
3. SetSubscriptionAttributes(AttributeName='FilterPolicy', AttributeValue='{"code":[{"anything-but":{"suffix":7}}]}') — wrong reason.
4. SetSubscriptionAttributes with {'origin':[{'cidr':'10.20.30.0/33'}]} — wrong reason.
5. Subscribe with Attributes={'RedrivePolicy': '{"deadLetterTargetArn": "<topic ARN>"}'} — message lacks the 'Attributes Reason: ' prefix.
6. SetSubscriptionAttributes with RedrivePolicy='{}' — generic 'missing required value'.

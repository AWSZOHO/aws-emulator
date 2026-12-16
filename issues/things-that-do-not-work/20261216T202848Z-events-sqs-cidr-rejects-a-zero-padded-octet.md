Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.events-cidr-ipv4-block-withholds-an-inside-address-written-with-a-port-length-or-mapping events__sqs.events-equals-ignore-case-withholds-non-ascii-values-outside-each-letters-own-case-forms events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent events__sqs.source-ip-deny-on-the-caller-address-rejects-a-direct-send-yet-admits-the-rule-target-delivery
Issue-Key: events__sqs.events-cidr-ipv4-block-withholds-an-inside-address-written-with-a-port-length-or-mapping|run#15|AssertionError|assert verdicts == {c: c in wanted for c in CASES}, f"TestEventPattern verdicts were {verdicts!r}"
Issue-Key: events__sqs.events-equals-ignore-case-withholds-non-ascii-values-outside-each-letters-own-case-forms|run#15|AssertionError|assert verdicts == {c: c in wanted for c in CASES}, f"TestEventPattern verdicts were {verdicts!r}"
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Key: events__sqs.source-ip-deny-on-the-caller-address-rejects-a-direct-send-yet-admits-the-rule-target-delivery|_collect_until#27|Timeout|batch = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__sqs: cidr rejects a zero-padded octet, equals-ignore-case does not fold non-ASCII, and two delivery scenarios never settle (4 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestEventPattern

## Description
Cause 1 of 4: the cidr operator does not match an inside address written with a zero-padded octet.
AWS: recorded behavior only (operator semantics). For the matcher {'cidr': '10.8.0.0/16'}, '10.008.3.4' is inside the block and is both delivered and answered true by TestEventPattern, while '10.8.3.4:443', '10.8.3.4/32', ' 10.8.3.4', '::ffff:10.8.3.4' and the integer 168297220 are all withheld.
Emulator: TestEventPattern answers false for the zero-padded form ('zero-padded-octet'), so a legitimate inside address is withheld.
Failing check: events__sqs.events-cidr-ipv4-block-withholds-an-inside-address-written-with-a-port-length-or-mapping

Cause 2 of 4: equals-ignore-case folds only ASCII.
AWS: recorded behavior only (operator semantics). For {'equals-ignore-case': 'straße'} / {'equals-ignore-case': 'été'} the recording delivers 'STRAßE', 'STRASSE', 'StraSSe' and 'ÉTÉ', and withholds 'strasse', 'STRAsSE', 'STRA\u1e9eE', 'ETE' and the NFD-decomposed 'e\u0301te\u0301'.
Emulator: only 'STRAßE' is answered true; 'STRASSE', 'StraSSe' and 'ÉTÉ' are all answered false — the operator neither case-folds ß to SS nor folds non-ASCII letters (É/é).
Why (causes 1-2): a pattern whose verdict TestEventPattern is supposed to predict silently withholds events AWS delivers, so a rule under-matches and the delivery and the API verdict disagree with AWS in both directions.
Failing check: events__sqs.events-equals-ignore-case-withholds-non-ascii-values-outside-each-letters-own-case-forms

Cause 3 of 4: custom-bus fan-out never settles.
AWS: recorded behavior only. Events put on a custom bus are delivered to every matching rule's queue at least once, in any order, so each queue accumulates the full set.
Emulator: the scenario is killed at the 60 s cap ('Check timed out after 60.0s') — the fan-out never completes within the budget.
Failing check: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent

Cause 4 of 4: the source-IP deny differential never settles.
AWS: recorded behavior only. An SQS queue policy denying the caller's own source address refuses a direct SendMessage while still admitting the rule target's delivery (which arrives as the events service principal, not the caller).
Emulator: the scenario is killed at the 60 s cap, so neither the refusal nor the admitted delivery is observed.
Failing check: events__sqs.source-ip-deny-on-the-caller-address-rejects-a-direct-send-yet-admits-the-rule-target-delivery

Fix: causes 1-2 in the event-pattern matcher's cidr address parsing and its equals-ignore-case case folding (Unicode case folding, not ASCII lowercasing); causes 3-4 in the rule-to-SQS delivery path on a custom bus (fan-out completion) and in the SQS policy evaluation of an aws:SourceIp deny against a service-principal delivery.

Traces: the four failing checks named above.

## Evidence
Cause 1 — Expected verdicts {'plain-address': True, 'zero-padded-octet': True, rest False}. Actual: TestEventPattern verdicts were {'plain-address': True, 'with-port': False, 'with-prefix-length': False, 'leading-space': False, 'ipv4-mapped-ipv6': False, 'zero-padded-octet': False, 'as-integer': False}.
Cause 2 — Expected {'upper-keeping-sharp-s','sharp-s-as-upper-ss','mixed-with-upper-ss','upper-accented'} True and the rest False. Actual: only 'upper-keeping-sharp-s' True; 'sharp-s-as-upper-ss', 'mixed-with-upper-ss' and 'upper-accented' were False.
Causes 3-4 — both checks fail with 'Check timed out after 60.0s'.

## Steps to Reproduce
Cause 1: TestEventPattern a {'cidr': '10.8.0.0/16'} pattern against detail.client = '10.008.3.4' (and confirm delivery through a rule).
Cause 2: TestEventPattern {'equals-ignore-case': 'straße'} against 'STRASSE'/'StraSSe' and {'equals-ignore-case': 'été'} against 'ÉTÉ'.
Cause 3: create a custom bus, several rules each targeting its own queue, put events and read every queue.
Cause 4: attach an aws:SourceIp Deny for the caller's address to the queue policy, SendMessage directly (expect a refusal) and put an event through the rule (expect delivery).

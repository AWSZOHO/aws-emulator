Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.same-region-tgw-peering-with-multipath-resilience-rejected ec2.second-metering-policy-on-one-transit-gateway-rejected ec2.tgw-metering-policy-modify-without-attachment-ids-rejected ec2.metering-policy-middlebox-attachment-added-twice-rejected ec2.metering-policy-update-effective-at-is-a-whole-hour-within-two-billing-hours ec2.transit-gateway-policy-table-entry-rule-number-above-range-rejected ec2.transit-gateway-policy-table-entry-duplicate-rule-number-rejected ec2.transit-gateway-metering-entry-duplicate-rule-number-rejected ec2.transit-gateway-policy-table-entry-unsupported-protocol-rejected ec2.tgw-policy-entry-modify-unlisted-protocol-rejected ec2.transit-gateway-policy-table-entry-icmp-with-port-range-rejected ec2.transit-gateway-metering-entry-rule-number-outside-range-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.same-region-tgw-peering-with-multipath-resilience-rejected|run#8|AssertionError|raise AssertionError(f"a same-Region peering with multipath resilience was created: "
Issue-Key: ec2.second-metering-policy-on-one-transit-gateway-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: ec2.tgw-metering-policy-modify-without-attachment-ids-rejected|_refused#25|AssertionError|raise AssertionError(f"expected the request to be refused, it was accepted: {answer!r}")
Issue-Key: ec2.metering-policy-middlebox-attachment-added-twice-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: ec2.metering-policy-update-effective-at-is-a-whole-hour-within-two-billing-hours|_assert_billing_hour#25|AssertionError|assert (at.minute, at.second, at.microsecond) == (0, 0, 0), (
Issue-Key: ec2.transit-gateway-policy-table-entry-rule-number-above-range-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.transit-gateway-policy-table-entry-duplicate-rule-number-rejected|run#10|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: ec2.transit-gateway-metering-entry-duplicate-rule-number-rejected|run#19|AssertionError|assert got == ("InvalidParameterValue", "Metering Policy Entry RuleNumber provided already exists"), f"a second entry at rule {_TAKEN} was refused with {got!r}"
Issue-Key: ec2.transit-gateway-policy-table-entry-unsupported-protocol-rejected|run#8|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: ec2.tgw-policy-entry-modify-unlisted-protocol-rejected|run#25|AssertionError|assert refused == expected, f"Protocol 50 was answered {refused!r}; expected {expected!r}"
Issue-Key: ec2.transit-gateway-policy-table-entry-icmp-with-port-range-rejected|run#8|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: ec2.transit-gateway-metering-entry-rule-number-outside-range-rejected|run#16|AssertionError|assert got == ("InvalidParameterValue", "Metering Policy Entry RuleNumber provided is out of valid range"), f"rule number {number} was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: transit gateway metering and policy-table requests AWS refuses are accepted, and their refusal texts diverge

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTransitGatewayMeteringPolicy

## Description
Ten net-new root causes on the transit-gateway metering-policy and policy-table surfaces. Six are missing validation (HTTP 200 where AWS answers a 400 refusal); four answer the right code with the wrong message. No open issue claims these checks.

Cause 1 of 10: CreateTransitGatewayPeeringAttachment with multipath resilience between two transit gateways in the SAME Region.
AWS: recorded behavior only — AWS refuses the request; multipath resilience is a cross-Region option.
Emulator: HTTP 200, mints tgw-attach-… with Options.RequesterAllowMultipathResilience=true and State 'initiatingRequest'.
Why: a client relying on AWS to reject the unsupported combination builds an attachment that can never work.
Fix: CreateTransitGatewayPeeringAttachment validation.
Checks: ec2.same-region-tgw-peering-with-multipath-resilience-rejected.

Cause 2 of 10: a second metering policy on one transit gateway.
AWS: refuses — a transit gateway holds at most one metering policy.
Emulator: HTTP 200, mints a second tgw-mp-… in state 'pending'.
Why: two policies cannot both be authoritative; billing attribution silently forks.
Fix: CreateTransitGatewayMeteringPolicy uniqueness check in its state.
Checks: ec2.second-metering-policy-on-one-transit-gateway-rejected.

Cause 3 of 10: ModifyTransitGatewayMeteringPolicy with no attachment ids.
AWS: refuses a modify that names no attachment ids.
Emulator: HTTP 200 with MiddleboxAttachmentIds: [] and State 'modifying'.
Why: a no-op modify reads as applied.
Fix: ModifyTransitGatewayMeteringPolicy required-member validation.
Checks: ec2.tgw-metering-policy-modify-without-attachment-ids-rejected.

Cause 4 of 10: the same middlebox attachment added twice.
AWS: refuses the duplicate.
Emulator: accepts it.
Why: duplicate middlebox entries in one policy.
Fix: ModifyTransitGatewayMeteringPolicy duplicate detection.
Checks: ec2.metering-policy-middlebox-attachment-added-twice-rejected.

Cause 5 of 10: UpdateEffectiveAt is not placed on a billing-hour boundary.
AWS: UpdateEffectiveAt is a whole hour, within the next two billing hours.
Emulator: returns the wall-clock creation instant (sub-second precision), e.g. 2026-12-18T18:34:20.319963+00:00.
Why: a client reading when the policy takes effect gets an instant AWS never produces.
Fix: the metering-policy state that computes UpdateEffectiveAt.
Checks: ec2.metering-policy-update-effective-at-is-a-whole-hour-within-two-billing-hours.

Cause 6 of 10: CreateTransitGatewayPolicyTableEntry with a rule number above the allowed range.
AWS: refuses an out-of-range PolicyRuleNumber.
Emulator: HTTP 200, stores PolicyRuleNumber '50001' in state 'active'.
Why: an invalid rule becomes live policy.
Fix: policy-table entry range validation.
Checks: ec2.transit-gateway-policy-table-entry-rule-number-above-range-rejected.

Cause 7 of 10: duplicate rule-number refusal text.
AWS: TransitGatewayPolicyTableEntryAlreadyExists, message "Policy rule number <n> already exists in Transit Gateway Policy Table <tgw-ptb-id>." — fixed text with the rule number and table id as variable parts. The metering equivalent has AWS's own wording and code.
Emulator: "The transit gateway policy table tgw-ptb-… already holds an entry at rule number 5.", and for metering a non-AWS code TransitGatewayMeteringPolicyEntryAlreadyExistsException.
Why: message and code both unmatched.
Fix: the duplicate-entry refusal in the policy-table and metering-policy entry handlers.
Checks: ec2.transit-gateway-policy-table-entry-duplicate-rule-number-rejected, ec2.transit-gateway-metering-entry-duplicate-rule-number-rejected.

Cause 8 of 10: unsupported protocol refusal text.
AWS: InvalidParameterValue, message "Protocol must be one of ICMP (1), TCP (6), UDP (17), GRE (47), or '*'" (fixed text, no variable parts).
Emulator: "Value (50) for parameter protocol is invalid. Valid values are 1, 6, 17, 47, *".
Why: unmatched message on both the create and the modify path.
Fix: policy-table entry protocol validation message.
Checks: ec2.transit-gateway-policy-table-entry-unsupported-protocol-rejected, ec2.tgw-policy-entry-modify-unlisted-protocol-rejected.

Cause 9 of 10: port range with a non-TCP/UDP protocol.
AWS: InvalidParameterValue, message "SourcePortRange and DestinationPortRange can only be specified when Protocol is TCP (6) or UDP (17)".
Emulator: "Value (443) for parameter destinationPortRange is invalid. You can specify a port range only when Protocol is 6 (TCP) or 17 (UDP); for all other protocols, this value must be *".
Why: unmatched message.
Fix: policy-table entry port-range validation message.
Checks: ec2.transit-gateway-policy-table-entry-icmp-with-port-range-rejected.

Cause 10 of 10: metering entry rule number outside the range.
AWS: AWS's own InvalidParameterValue wording for a rule number of 0.
Emulator: "Value (0) for parameter policyRuleNumber is invalid. A rule number is a positive integer, from 1".
Why: unmatched message.
Fix: metering-policy entry range validation message.
Checks: ec2.transit-gateway-metering-entry-rule-number-outside-range-rejected.

## Evidence
Replay excerpts:
- same-region-tgw-peering-with-multipath-resilience-rejected: "a same-Region peering with multipath resilience was created: {'TransitGatewayAttachmentId': 'tgw-attach-00000000000000093', ... 'Options': {'RequesterAllowMultipathResilience': True, 'RequesterMultipathResilienceMode': 'always-on', ...}, 'State': 'initiatingRequest'}"
- second-metering-policy-on-one-transit-gateway-rejected: "the call was expected to be refused but succeeded: {'TransitGatewayMeteringPolicy': {'TransitGatewayMeteringPolicyId': 'tgw-mp-00000000000000092', 'State': 'pending', ...}, HTTPStatusCode 200}"
- tgw-metering-policy-modify-without-attachment-ids-rejected: "expected the request to be refused, it was accepted: {... 'MiddleboxAttachmentIds': [], 'State': 'modifying' ...}"
- metering-policy-update-effective-at-...: "CreateTransitGatewayMeteringPolicy: UpdateEffectiveAt 2026-12-18T18:34:20.319963+00:00 is not on a billing-hour boundary"
- transit-gateway-policy-table-entry-rule-number-above-range-rejected: "expected a refusal, but the call succeeded: {'TransitGatewayPolicyTableEntry': {'PolicyRuleNumber': '50001', ..., 'State': 'active'}}"
- transit-gateway-policy-table-entry-duplicate-rule-number-rejected: refusal was ('TransitGatewayPolicyTableEntryAlreadyExists', 'The transit gateway policy table tgw-ptb-00000000000000092 already holds an entry at rule number 5.'), expected ('TransitGatewayPolicyTableEntryAlreadyExists', 'Policy rule number 5 already exists in Transit Gateway Policy Table tgw-ptb-00000000000000092.')
- transit-gateway-metering-entry-duplicate-rule-number-rejected: refused with ('TransitGatewayMeteringPolicyEntryAlreadyExistsException', 'The transit gateway metering policy tgw-mp-00000000000000091 already holds an entry at rule number 250.')
- transit-gateway-policy-table-entry-unsupported-protocol-rejected / tgw-policy-entry-modify-unlisted-protocol-rejected: got ('InvalidParameterValue', 'Value (50) for parameter protocol is invalid. Valid values are 1, 6, 17, 47, *'), expected ('InvalidParameterValue', "Protocol must be one of ICMP (1), TCP (6), UDP (17), GRE (47), or '*'")
- transit-gateway-policy-table-entry-icmp-with-port-range-rejected: got ('InvalidParameterValue', 'Value (443) for parameter destinationPortRange is invalid. ...'), expected ('InvalidParameterValue', 'SourcePortRange and DestinationPortRange can only be specified when Protocol is TCP (6) or UDP (17)')
- transit-gateway-metering-entry-rule-number-outside-range-rejected: refused with ('InvalidParameterValue', 'Value (0) for parameter policyRuleNumber is invalid. A rule number is a positive integer, from 1')

## Steps to Reproduce
Boot the emulator and replay the suite. The accept-where-AWS-refuses causes (1-6) show HTTP 200 responses where the recording has a 400; the wording causes (7-10) show the right code with a different message.

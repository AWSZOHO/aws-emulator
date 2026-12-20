Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-default-egress-revoke-and-port-zero-rules
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-default-egress-revoke-and-port-zero-rules ec2-assign-ipv6-addresses-not-found-and-malformed-errors ec2-network-interface-client-token-retry-returns-same-interface
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|RevokeSecurityGroupEgress|4xx->2xx|$.Response
Issue-Key: ec2|RevokeSecurityGroupEgress|4xx->2xx|status
Issue-Key: ec2|AssignIpv6Addresses|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkInterface|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# EC2 network-interface and security-group refusals: wrong messages and one refusal not raised at all

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RevokeSecurityGroupEgress

## Description
Three net-new replay clusters in the ec2 refusal paths: one refusal is not raised at all (HTTP 200 where AWS answers 400) and two are raised with emulator-authored message text. The ec2 Smithy model declares no operation errors (smithy_query query=operation returns "errors": [] for RevokeSecurityGroupEgress, AssignIpv6Addresses and CreateNetworkInterface), so the status, error code and message for these classes are recorded behavior only.

Cause 1 of 3: RevokeSecurityGroupEgress accepts a revoke for a rule that is not in the group.
AWS: recorded behavior only - revoking an egress permission that does not exist in the security group is refused with HTTP 400 and `Response.Errors.Error.Code` = `InvalidPermission.NotFound`, `Message` = "The specified rule does not exist in this security group." That message is entirely fixed text - it has no variable parts.
Emulator: answers HTTP 200 with a success body; no `Response.Errors` element is produced at all.
Why: a client that revokes a rule it believes exists is told the revoke succeeded. The group's rule set is then not what the caller thinks it is, and error-driven reconciliation (catch InvalidPermission.NotFound, treat as already-removed vs. retry) never fires. This is the most severe of the three: a wrong status, not just wrong text.
Fix: RevokeSecurityGroupEgress in the ec2 crate - the handler must look the requested permission up in the stored security-group state and refuse when it is absent, instead of reporting success unconditionally.
Traces: fixture ec2-security-group-default-egress-revoke-and-port-zero-rules step task#5.

Cause 2 of 3: AssignIpv6Addresses not-found message names the wrong resource label.
AWS: recorded behavior only - HTTP 400 with Message "The networkInterface ID '<eni-id>' does not exist". The fixed text is "The networkInterface ID '' does not exist"; the variable part is the interface id copied from the request's NetworkInterfaceId. Smithy: AssignIpv6Addresses input member NetworkInterfaceId (target NetworkInterfaceId, required, ec2QueryName NetworkInterfaceId); the operation models no errors.
Emulator: HTTP 400 with the same code but the message "The interface ID '<eni-id>' does not exist" - the resource label is "interface" where AWS writes "networkInterface".
Why: the message text is a requirement for this error class; clients and fixtures that match AWS's wording for a missing ENI do not match, and the message no longer names the resource kind AWS names.
Fix: the not-found message template used by the AssignIpv6Addresses handler in the ec2 crate.
Traces: fixture ec2-assign-ipv6-addresses-not-found-and-malformed-errors step task#1.

Cause 3 of 3: CreateNetworkInterface idempotency-conflict message is a generic sentence instead of EC2's token message.
AWS: recorded behavior only - re-sending a CreateNetworkInterface with a ClientToken that was already used but with different parameters is refused with HTTP 400 and Message "Wrong arguments for token: <clientToken>". Fixed text "Wrong arguments for token: "; the variable is the ClientToken value from the request.
Emulator: HTTP 400 with "Parameters on this idempotent request are inconsistent with parameters used in previous request(s)" - a different sentence that drops the token value entirely.
Why: the caller cannot tell from the message WHICH token collided, which is the one piece of state the message exists to carry; text-matching clients also fail.
Fix: the idempotency/client-token check in CreateNetworkInterface in the ec2 crate.
Traces: fixture ec2-network-interface-client-token-retry-returns-same-interface step task#6.

None of these three clusters is owned by an open issue (replay reports owned_by: [] for each) and none is blocked by an unimplemented-operation stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator, verdict=mismatch, service=ec2.

Cause 1 (ec2-security-group-default-egress-revoke-and-port-zero-rules#task#5, RevokeSecurityGroupEgress): status expected 400, got 200; $.Response missing - expected {'Errors': {'Error': {'Code': 'InvalidPermission.NotFound', 'Message': 'The specified rule does not exist in this security group.'}}, 'RequestID': '<shaped-not-asserted>'}, got None.

Cause 2 (ec2-assign-ipv6-addresses-not-found-and-malformed-errors#task#1, AssignIpv6Addresses): $.Response.Errors.Error.Message value_mismatch - expected "The networkInterface ID 'eni-0fedcba987654321f' does not exist", got "The interface ID 'eni-0fedcba987654321f' does not exist" (the eni id is the request's value and is not itself the requirement; the label 'networkInterface' vs 'interface' is).

Cause 3 (ec2-network-interface-client-token-retry-returns-same-interface#task#6, CreateNetworkInterface): $.Response.Errors.Error.Message value_mismatch - expected 'Wrong arguments for token: 241eaf92-5b0c-4834-96e3-70a9789f91c6', got 'Parameters on this idempotent request are inconsistent with parameters used in previous request(s)'. The UUID is the request's ClientToken; the template is "Wrong arguments for token: <ClientToken>".

Model evidence: smithy_query(model_path=services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json, query=operation) - RevokeSecurityGroupEgress errors: [], AssignIpv6Addresses errors: [], so these refusals are recorded behavior only.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture ec2-security-group-default-egress-revoke-and-port-zero-rules through step task#5 - after the default egress rule has been revoked, revoke an egress permission the group does not hold. Observe HTTP 200 instead of 400 InvalidPermission.NotFound.
4. Cause 2: replay ec2-assign-ipv6-addresses-not-found-and-malformed-errors step task#1 - AssignIpv6Addresses with a NetworkInterfaceId that does not exist; compare the message's resource label.
5. Cause 3: replay ec2-network-interface-client-token-retry-returns-same-interface step task#6 - repeat CreateNetworkInterface with the same ClientToken but changed parameters; compare the message.

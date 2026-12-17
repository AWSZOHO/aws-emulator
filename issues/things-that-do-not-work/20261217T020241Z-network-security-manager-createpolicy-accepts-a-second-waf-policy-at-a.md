Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-security-manager.waf-policy-at-a-taken-priority-rejected
Issue-Shape-Id: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Key: network-security-manager.waf-policy-at-a-taken-priority-rejected|_rejection#10|AssertionError|raise AssertionError(f"the request should have been refused, yet returned {got!r}")
Issue-Finder-Service: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Trace-Services: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# CreatePolicy accepts a second WAF policy at a priority another policy already holds instead of refusing with ConflictException

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicy

## Description
Cause 1 of 1: CreatePolicy does not enforce the account-wide uniqueness of a policy's `priority`.

AWS: Policy priority is unique per account for Network Security Manager — a policy created at a priority another policy in the account already holds is REFUSED. Smithy (services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/smithy-model/com-amazonaws-networksecuritymanager-piccolocustomerapiservice.json): CreatePolicy.priority -> Priority (@required, @range min 1), documented as "The priority of the resource. A lower number indicates a higher priority."; CreatePolicy declares error ConflictException (client, httpError 409), documented as "The request conflicts with the current state of the resource..." with members message (@required), resourceId ("The ID of the resource that is in conflict with the request") and resourceType. Recorded behavior for this refusal: HTTP 409, error code `ConflictException`, message `Priority <priority> is already used by another policy in account <accountId>` — the fixed text is `Priority `, ` is already used by another policy in account `; `<priority>` is the integer taken from the request's `priority` member and `<accountId>` is the 12-digit account id of the caller, taken from emulator state/identity (do NOT hard-code the priority or account seen in any one run). The refused policy must not be created: it must not appear in ListPolicies, and the holding policy keeps that priority.

Emulator: the second CreatePolicy at the taken priority SUCCEEDS. The replay shows HTTPStatusCode 201 with a full policy body (new policyId/policyArn, `status: ACTIVE`, `priority` equal to the priority the first policy already holds), so two policies now hold the same priority in the account. Reading the handler confirms the gap: services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/src/ops/create_policy.rs enforces a ConflictException only for a duplicate `policyName` (the `store.policy_name_index` lookup) and for the MAX_POLICIES quota; there is no priority index and no priority-collision check before the record is minted and inserted.

Why: a client that relies on priority being an account-unique ordering key gets a silent duplicate instead of a 409. Code that catches ConflictException to pick the next free slot never triggers, so two WAF policies end up with the same evaluation priority and the account's policy ordering becomes ambiguous; the policy the caller believed was rejected is live and enforcing.

Fix: in the CreatePolicy handler (services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/src/ops/create_policy.rs `handle`) plus the backing store (src/state.rs): keep a priority->policyId index alongside `policy_name_index`, check it under the same lock before minting, and return `ConflictException` (409) with the message above, `resourceId` = the existing policy's id and `resourceType` = the policy resource type, maintaining the index on create/delete so a freed priority becomes available again.

Traces: see trace_ids.

## Evidence
Check network-security-manager.waf-policy-at-a-taken-priority-rejected (mismatch).

Expected (AWS): the second CreatePolicy is refused — HTTP 409, Error.Code `ConflictException`, Error.Message `Priority <priority> is already used by another policy in account <accountId>` (fixed text as quoted; priority from the request, account id from state), and the refused policy is absent from ListPolicies.

Actual (emulator): the call returned success. From the replay:
  AssertionError: the request should have been refused, yet returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'policyId': '...', 'policyArn': 'arn:aws:network-security-manager:<region>:<account>:policy/...', 'policyName': 'sim2real-xsvc-nsm-block-pol-...', 'status': 'ACTIVE', 'priority': <the already-taken priority>, 'firewallType': 'WAF', ...}
No ConflictException was raised at any priority.

Handler evidence: create_policy.rs guards only duplicate policyName (ConflictException on `store.policy_name_index`) and MAX_POLICIES (ServiceQuotaExceededException); `input.priority` is copied straight into the new `crate::state::Policy` with no collision check.

## Steps to Reproduce
1. Boot the emulator and use a network-security-manager client.
2. CreateRule twice (firewallType=WAF, ruleType=CONFIGURATION, configuration={"DefaultAction":{"Allow":{}}} and {"DefaultAction":{"Block":{}}}, isPublished=true) to get two published rule ARNs.
3. List policies and pick a priority P no existing policy holds.
4. CreatePolicy(policyName=<name-a>, priority=P, firewallType=WAF, associatedTemplateAndRuleList=[{ruleIdentifier: <allow rule arn>}], policyConfiguration={remediationEnabled:false, resourcesCleanUp:true, wafConfig:{existingCustomerWebACLResolution:"NO_REMEDIATION", conflictResolution:"MERGE_WHERE_APPLICABLE"}}, isPublished=true) — succeeds, holding priority P.
5. CreatePolicy again with a DIFFERENT policyName <name-b>, the SAME priority P and the Block rule.
   Expected: 409 ConflictException, message `Priority P is already used by another policy in account <accountId>`, and <name-b> absent from ListPolicies.
   Actual: HTTP 201 with a second policy at priority P; ListPolicies shows both.
6. CreatePolicy(<name-b>, priority=P+1, ...) still succeeds (unchanged), so only the collision case diverges.

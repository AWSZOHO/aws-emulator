Issue-Source: trace-sweep-divergence
Issue-Trace: network-firewall-firewall-policy-managed-stateful-reference
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-firewall-firewall-policy-managed-stateful-reference network-firewall-managed-stateful-rule-group-listing-and-metadata
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall|ListRuleGroups|2xx->2xx|$.RuleGroups[*]
Issue-Key: network-firewall|ListRuleGroups|2xx->2xx|$.NextToken
Issue-Key: network-firewall|CreateFirewallPolicy|2xx->4xx|$.FirewallPolicyResponse
Issue-Key: network-firewall|CreateFirewallPolicy|2xx->4xx|$.UpdateToken
Issue-Key: network-firewall|CreateFirewallPolicy|2xx->4xx|status
Issue-Key: network-firewall|CreateFirewallPolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# network-firewall: AWS-managed stateful rule groups are absent, so ListRuleGroups returns none and policies referencing them are refused

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleGroups

## Description
The emulator has no catalog of AWS-managed Network Firewall rule groups. Every operation that must read that catalog diverges: the managed listings come back empty and any firewall policy that references a managed stateful rule group ARN is refused as if the ARN did not exist. 4 net-new causes, all in the network-firewall service.

Cause 1 of 4 — ListRuleGroups does not report AWS-managed rule groups (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#1).
AWS: Smithy: ListRuleGroups input members Scope (ResourceManagedStatus: MANAGED|ACCOUNT), ManagedType (ResourceManagedType: AWS_MANAGED_THREAT_SIGNATURES|AWS_MANAGED_DOMAIN_LISTS|ACTIVE_THREAT_DEFENSE|PARTNER_MANAGED) and Type; output RuleGroups is a list of RuleGroupMetadata {Name, Arn, VendorName}. A ListRuleGroups call scoped to the managed catalog returns the AWS-published stateful rule groups, each with VendorName "AWS" and an Arn in the aws-managed account namespace (arn:aws:network-firewall:<region>:aws-managed:stateful-rulegroup/<Name> and arn:aws:network-firewall:<region>:aws-managed:ips-rulegroup/<Name>), for both the STRICT_ORDER and ACTION_ORDER variants of each list (recorded response status 200 with 12 RuleGroups entries, e.g. BotNetCommandAndControlDomains, MalwareDomainsStrictOrder, AbusedLegitMalwareDomains).
Emulator: answers 200 but with no RuleGroups entries at all — every recorded index $.RuleGroups[0] .. $.RuleGroups[11] is missing (got None).
Why: a client that discovers managed rule groups through ListRuleGroups before building a policy finds the catalog empty, so it can never select a managed rule group; console- and IaC-style flows that enumerate managed protections see zero available protections.
Fix: the ListRuleGroups handler and the service state that should seed the AWS-managed rule-group catalog (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/ + src/state.rs).
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#1.

Cause 2 of 4 — the managed-catalog listing returns neither entries nor a pagination token (fixture network-firewall-managed-stateful-rule-group-listing-and-metadata, step task#1; same cluster also covers task#3 and task#4 of that fixture).
AWS: Smithy: ListRuleGroups is @paginated (inputToken NextToken, outputToken NextToken, items RuleGroups, pageSize MaxResults); NextToken is a PaginationToken, length 1..4096, pattern ^[0-9A-Za-z:/+=]+$. With a bounded MaxResults over the managed catalog, AWS returns a 200 whose RuleGroups carries RuleGroupMetadata entries with VendorName "AWS" and a NextToken for the next page.
Emulator: 200 with $.RuleGroups[0] missing and $.NextToken missing, i.e. an empty, unpaginated result.
Why: a paginating client terminates after one empty page and concludes no managed rule groups exist; it also never exercises the token round-trip, so the pagination contract of this operation is unverifiable against the emulator.
Fix: the ListRuleGroups handler's paging over the managed catalog, in the same component as cause 1.
Traces: network-firewall-managed-stateful-rule-group-listing-and-metadata#task#1 (cluster also affects #task#3 and #task#4).

Cause 3 of 4 — CreateFirewallPolicy rejects a policy that references a managed stateful rule group (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#3).
AWS: Smithy: CreateFirewallPolicy (FirewallPolicyName @required, FirewallPolicy @required) returns 200 with UpdateToken @required and FirewallPolicyResponse @required; StatefulRuleGroupReference.ResourceArn is a ResourceArn (pattern ^arn:aws). A reference to an existing AWS-managed stateful rule group whose rule order matches the policy's StatefulEngineOptions is accepted: the recording shows status 200 with FirewallPolicyResponse {FirewallPolicyStatus ACTIVE, ConsumedStatefulRuleCapacity equal to the referenced group's capacity, ConsumedStatelessRuleCapacity 0, ConsumedStatefulDomainCapacity 0, EncryptionConfiguration AWS_OWNED_KMS_KEY, the policy ARN/Id/Name and the request's Tags} plus an UpdateToken.
Emulator: answers 400 and returns no FirewallPolicyResponse and no UpdateToken (both missing), because the managed ARN resolves against nothing in its state.
Why: the whole managed-rule-group workflow is unusable — a client cannot create a policy that uses an AWS-managed protection, and the 400 is unrecoverable because no input change can make the ARN exist.
Fix: CreateFirewallPolicy's validation of StatefulRuleGroupReferences, which must resolve aws-managed ARNs against the seeded managed catalog (same handler component).
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#3.

Cause 4 of 4 — the rule-order validation error for a managed reference reports the wrong error message (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#5).
AWS: Smithy: CreateFirewallPolicy errors include InvalidRequestException (client, httpError 400). When a STRICT_ORDER managed rule group is referenced from a policy whose stateful engine rule order does not permit it, AWS returns 400 with the message "ResourceArn has invalid rule order, parameter: [<resourceArn>], context: StatefulRuleGroupReferences[<index>].ResourceArn" — fixed text "ResourceArn has invalid rule order, parameter: [", "], context: StatefulRuleGroupReferences[", "].ResourceArn"; variable parts are the referenced rule group ARN taken from the request and the zero-based index of the offending entry in the request's StatefulRuleGroupReferences list (the recording's arn:aws:network-firewall:us-west-2:aws-managed:stateful-rulegroup/AbusedLegitMalwareDomainsStrictOrder and index 0 are that run's values filling the template, not part of it).
Emulator: answers 400 (correct status) but with $.Message "rule group ARN does not exist, parameter: [<resourceArn>]" — a different error class entirely, and with no context member naming the offending reference.
Why: a client cannot tell a rule-order misconfiguration (fix the policy's StatefulEngineOptions or pick the ACTION_ORDER variant) from a nonexistent ARN (fix the ARN), so automated remediation keyed on the message takes the wrong branch; the missing context also loses which reference in the list is at fault.
Fix: CreateFirewallPolicy's stateful-rule-group reference validation — it must distinguish 'unknown ARN' from 'rule order mismatch' once the managed catalog exists, and emit the context suffix.
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — network-firewall-firewall-policy-managed-stateful-reference#task#1, ListRuleGroups: expected 200, got 200, but $.RuleGroups[0] .. $.RuleGroups[11] all missing. Expected [0] = {"Arn": "arn:aws:network-firewall:us-west-2:aws-managed:ips-rulegroup/BotNetCommandAndControlDomains", "Name": "BotNetCommandAndControlDomains", "VendorName": "AWS"}; expected [2] = {"Arn": "arn:aws:network-firewall:us-west-2:aws-managed:stateful-rulegroup/MalwareDomainsStrictOrder", "Name": "MalwareDomainsStrictOrder", "VendorName": "AWS"}; got None for every index.

Cause 2 — network-firewall-managed-stateful-rule-group-listing-and-metadata#task#1, ListRuleGroups: $.NextToken missing (expected a shaped token), $.RuleGroups[0] missing (expected {"Arn": <shaped>, "Name": <shaped>, "VendorName": "AWS"}). Same cluster: #task#3, #task#4.

Cause 3 — network-firewall-firewall-policy-managed-stateful-reference#task#3, CreateFirewallPolicy: status expected 200, got 400; $.FirewallPolicyResponse missing (expected the ACTIVE policy response with ConsumedStatefulRuleCapacity set from the referenced managed group, ConsumedStatelessRuleCapacity 0, ConsumedStatefulDomainCapacity 0, EncryptionConfiguration {KeyId/Type AWS_OWNED_KMS_KEY} and the request's Tags), $.UpdateToken missing.

Cause 4 — network-firewall-firewall-policy-managed-stateful-reference#task#5, CreateFirewallPolicy: status 400 as expected, but $.Message expected "ResourceArn has invalid rule order, parameter: [arn:aws:network-firewall:us-west-2:aws-managed:stateful-rulegroup/AbusedLegitMalwareDomainsStrictOrder], context: StatefulRuleGroupReferences[0].ResourceArn", got "rule group ARN does not exist, parameter: [arn:aws:network-firewall:us-west-2:aws-managed:stateful-rulegroup/AbusedLegitMalwareDomainsStrictOrder]".

No open issue owns these steps (the replay reports owned_by empty and no stub_path for all four clusters). The existing open issue "network-firewall__route53resolver: CreateFirewallPolicy and UpdateFirewallPolicy accept a Route53ResolvedIPValidation.DNSFirewallRuleGroupId ..." concerns a different input member and does not cover managed stateful rule groups.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture network-firewall-firewall-policy-managed-stateful-reference step task#1 — ListRuleGroups scoped to the managed catalog; observe a 200 with an empty RuleGroups list instead of the AWS-managed stateful/ips rule groups.
3. Cause 2: replay fixture network-firewall-managed-stateful-rule-group-listing-and-metadata step task#1 (also task#3, task#4) — ListRuleGroups with MaxResults over the managed catalog; observe no RuleGroups entries and no NextToken.
4. Cause 3: replay fixture network-firewall-firewall-policy-managed-stateful-reference step task#3 — CreateFirewallPolicy with a StatefulRuleGroupReferences entry naming an aws-managed stateful rule group ARN; observe 400 with no FirewallPolicyResponse/UpdateToken instead of 200.
5. Cause 4: replay fixture network-firewall-firewall-policy-managed-stateful-reference step task#5 — CreateFirewallPolicy referencing the StrictOrder variant from a policy whose rule order does not permit it; observe the 400 message "rule group ARN does not exist, parameter: [...]" instead of "ResourceArn has invalid rule order, parameter: [...], context: StatefulRuleGroupReferences[0].ResourceArn".

Issue-Source: trace-sweep-divergence
Issue-Trace: network-firewall-managed-stateful-rule-group-listing-and-metadata
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-firewall-managed-stateful-rule-group-listing-and-metadata
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall|ListRuleGroups|2xx->2xx|$.RuleGroups[*].Arn
Issue-Key: network-firewall|ListRuleGroups|2xx->2xx|$.NextToken
Issue-Key: network-firewall|ListRuleGroups|2xx->2xx|$.RuleGroups[*]
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 15c3959eefcab857af591a807fa272b245d96486

# network-firewall: the managed rule group catalog publishes ips-rulegroup ARNs and its listing runs out a page early

> _Note: this issue was identified against the code base at commit `15c3959eefcab857af591a807fa272b245d96486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleGroups

## Description
The managed (Scope=MANAGED) ListRuleGroups listing is answered from a seeded catalog of published rule groups whose entries do not match the collection AWS publishes: the first entry's ARN carries an `ips-rulegroup` resource type that AWS's managed rule-group ARNs do not use, and continuing the listing with the NextToken the first page hands back yields an empty page with no further NextToken where AWS returns another page of entries plus another token. 2 net-new causes, both in the network-firewall service, both on ListRuleGroups. (The open network-firewall issues on firewall-policy and DisassociateSubnets behavior do not touch ListRuleGroups; both clusters below report owned_by empty.)

Cause 1 of 2 — ListRuleGroups reports a managed rule group under an ARN resource type AWS does not publish (fixture network-firewall-managed-stateful-rule-group-listing-and-metadata, step task#3).
AWS: Smithy: ListRuleGroups output RuleGroups is a list of RuleGroupMetadata whose Arn targets ResourceArn (length 1..256, pattern ^arn:aws) — "The Amazon Resource Name (ARN) of the rule group" — and whose VendorName is the publishing seller ("AWS" for the rule groups Amazon Web Services publishes). ListRuleGroups$Scope: "A setting of MANAGED returns all available managed rule groups." Recorded behavior: every entry of the managed listing is an ARN in Amazon Web Services' own account field (aws-managed) under the rule-group resource types this API addresses — stateful-rulegroup for the stateful managed domain-list and threat-signature groups — so the recorded ARN shape is arn:aws:network-firewall:<region>:aws-managed:stateful-rulegroup/<PublishedName>. The fixture asserts the ARN's shape, not the particular name.
Emulator: answers 200 but the first entry's Arn is arn:aws:network-firewall:<region>:aws-managed:ips-rulegroup/<PublishedName> — a resource type the service's own ARN grammar otherwise never mints — which fails the recorded ARN shape. Hypothesis: the seeded catalog (src/state/managed_rule_groups.rs, ARN_TYPE_IPS_RULE_GROUP = "ips-rulegroup") publishes an extra "engine form" row for each domain list and for the active-threat-defense group beside its stateful-rulegroup form, and those rows sort to the front of the listing.
Why: the ARN in the managed listing is how a client names a managed rule group in a firewall policy's StatefulRuleGroupReferences, in IAM policies and in IaC templates. An ARN under a resource type AWS does not publish is not resolvable on real AWS, so a client that discovers a managed rule group through this listing and then references it builds a policy AWS rejects; the extra rows also make the managed collection larger than AWS's, so counts and page boundaries drift.
Fix: the published rule-group catalog and the ARN it builds for each row (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/state/managed_rule_groups.rs), which must list each published protection under the resource type AWS publishes it with.
Traces: network-firewall-managed-stateful-rule-group-listing-and-metadata#task#3.

Cause 2 of 2 — continuing the managed listing returns an empty page and drops NextToken while more entries remain (fixture network-firewall-managed-stateful-rule-group-listing-and-metadata, step task#4).
AWS: Smithy: ListRuleGroups is @paginated (inputToken NextToken, outputToken NextToken, items RuleGroups, pageSize MaxResults); NextToken is "When you request a list of objects with a MaxResults setting, if the number of objects that are still available for retrieval exceeds the maximum you requested, Network Firewall returns a NextToken value in the response." So a call that resumes from a token the previous page issued returns the next batch of RuleGroups entries, and carries another NextToken whenever further objects remain. Recorded behavior: the continuation returns at least one further RuleGroupMetadata entry (Name, Arn, VendorName "AWS") together with a NextToken.
Emulator: answers 200 with no RuleGroups entries at all and no NextToken — the listing reports itself exhausted at the point where AWS still has entries to hand back.
Why: a client paginating the managed catalog — every SDK paginator does exactly this — stops after the first page and never sees the remaining managed rule groups, so discovery of managed protections is silently truncated and a lookup by name fails for every group past the first page.
Fix: the ListRuleGroups handler's managed-collection path and the key-based cursor it resumes from (src/ops/list_rule_groups.rs with crate::state::paginate and crate::state::managed_rule_groups::catalog), so that a resumed page carries the entries after the cursor and re-issues a token while any remain.
Traces: network-firewall-managed-stateful-rule-group-listing-and-metadata#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 83.5%). Both clusters report stub_path empty and owned_by empty.

Cause 1 — network-firewall-managed-stateful-rule-group-listing-and-metadata#task#3, ListRuleGroups, status 200 vs 200:
  $.RuleGroups[0].Arn: value_mismatch (expected the recorded managed rule-group ARN shape, got 'arn:aws:network-firewall:us-west-2:aws-managed:ips-rulegroup/AbusedLegitBotNetCommandAndControlDomains')

Cause 2 — network-firewall-managed-stateful-rule-group-listing-and-metadata#task#4, ListRuleGroups, status 200 vs 200:
  $.NextToken: missing (expected a shaped pagination token, got None)
  $.RuleGroups[0]: missing (expected {'Arn': <shaped>, 'Name': <shaped>, 'VendorName': 'AWS'}, got None)

In the checkout, src/state/managed_rule_groups.rs defines ARN_TYPE_IPS_RULE_GROUP = "ips-rulegroup" and CATALOG seeds five rows under it (AbusedLegitMalwareDomains, MalwareDomains, AbusedLegitBotNetCommandAndControlDomains, BotNetCommandAndControlDomains, AttackInfrastructure) beside the stateful-rulegroup rows; catalog() keys and orders entries by published name, and src/ops/list_rule_groups.rs cuts that vector with crate::state::paginate (key-based cursor, src/state.rs ~line 1616).

(The region and the particular published name above come from that run's request and the emulator's seed; the requirements are the managed-ARN resource type AWS publishes and a continuation page that carries the remaining entries and a token.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture network-firewall-managed-stateful-rule-group-listing-and-metadata step task#3 — a ListRuleGroups call over the managed scope — and inspect $.RuleGroups[0].Arn: its resource type is ips-rulegroup rather than the stateful-rulegroup form the recording carries.
3. Cause 2: replay step task#4, which continues the same listing from the NextToken the previous page returned: the response carries neither RuleGroups entries nor a NextToken, while the recording returns a further page of RuleGroupMetadata (VendorName "AWS") plus another token.
4. Equivalent by hand: ListRuleGroups Scope=MANAGED with a small MaxResults, then repeat with the returned NextToken until it is absent, and compare the entry count and the ARN resource types with AWS's managed rule-group catalog.

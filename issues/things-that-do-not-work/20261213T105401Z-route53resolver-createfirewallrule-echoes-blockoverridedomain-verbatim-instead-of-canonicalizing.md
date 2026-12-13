Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.create-firewall-rule-override-without-block-override-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.create-firewall-rule-override-without-block-override-rejected|run#10|AssertionError|assert good["BlockOverrideDomain"] == CANONICAL_OVERRIDE_DOMAIN, good
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: ff448f2aad8cc8d770d71e9facd50611115bde58

# route53resolver: CreateFirewallRule echoes BlockOverrideDomain verbatim instead of canonicalizing it to a rooted lowercase FQDN

> _Note: this issue was identified against the code base at commit `ff448f2aad8cc8d770d71e9facd50611115bde58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallRule

## Description
Cause 1 of 1: CreateFirewallRule stores/returns BlockOverrideDomain exactly as submitted rather than canonicalizing it as a DNS name. Failing check: route53resolver.create-firewall-rule-override-without-block-override-rejected.

AWS: BlockOverrideDomain is the custom DNS record Resolver returns for a BLOCK rule whose BlockResponse is OVERRIDE (Smithy: CreateFirewallRule.BlockOverrideDomain, target BlockOverrideDomain, @length min 1 max 255, doc "The custom DNS record to send back in response to the query. Used for the rule action BLOCK with a BlockResponse setting of OVERRIDE. This setting is required if the BlockResponse setting is OVERRIDE."). The model does not state the normalization, so this is recorded behavior only: on AWS the value is treated as a DNS name and canonicalized to a lowercase fully-qualified name with a trailing dot before it is stored and projected back, and the canonicalization is idempotent — 'override.example.com', 'override.example.com.' and 'OverRide.Example.COM' all read back as 'override.example.com.', and an already-rooted name does not grow a second dot. The read-back path is the same for the create response and for ListFirewallRules/GetFirewallRuleGroup projections of the same rule.

Emulator: the create response echoes the submitted string unchanged. For a rule created with BlockOverrideDomain='override.example.com' (Action=BLOCK, BlockResponse=OVERRIDE, BlockOverrideDnsType=CNAME, BlockOverrideTtl=60) the returned FirewallRule carries 'BlockOverrideDomain': 'override.example.com' — no trailing dot — while every other member (BlockResponse=OVERRIDE, BlockOverrideDnsType=CNAME, BlockOverrideTtl=60, Priority, Name) is as submitted. The missing root label is the only divergence seen; the submitted-rooted and mixed-case forms are untested past this point because the check stops at the first assertion.

Why: a client that reads the override target back and uses it as a DNS name — to build a CNAME target, to compare against what it configured, or to decide whether an update is needed — sees a value that differs from what AWS stores. Comparing the configured name with the read-back value now mismatches on AWS and matches here (or the reverse after a fix is applied naively), so idempotent reconcilers (CDK/Terraform-style diffing, drift detection) see a permanent phantom diff, and code that appends its own '.' produces 'override.example.com..'.

Fix: the CreateFirewallRule handler / the rule-record normalization on the shared store, so the same canonicalization applies to the rule however it is created (single create, batch create) and to every read-back (create response, ListFirewallRules, rule-group projections): lowercase the name and append a single trailing '.' only when it is not already rooted. The conditional-requirement half of this check — BlockResponse=OVERRIDE with BlockOverrideDomain omitted must be refused with ValidationException and Message "[RSLVR-02013] You must specify an override DNS type, an override domain, and an override Ttl when you are using OVERRIDE." (fixed text; no variable parts) and must store nothing — is gated behind this assertion and was never reached, so re-replay the whole check after fixing the canonicalization rather than assuming the refusal is correct.

Traces: route53resolver.create-firewall-rule-override-without-block-override-rejected (assertion at check line 93: good['BlockOverrideDomain'] == 'override.example.com.'; observed rule dict shows 'override.example.com'). Handler: services/service-com-amazonaws-route53resolver-route53resolver/src/ops/create_firewall_rule.rs (rule record on crate::state, per that file's own header). Not covered by any open issue: the open route53resolver issues concern ListFirewallRuleTypes (stub), NextToken/filter-key refusals, endpoint/rule update refusals and ResolverEndpoint projections.

## Evidence
Expected (AWS): CreateFirewallRule(..., Action='BLOCK', BlockResponse='OVERRIDE', BlockOverrideDomain='override.example.com', BlockOverrideDnsType='CNAME', BlockOverrideTtl=60) returns FirewallRule.BlockOverrideDomain = 'override.example.com.' (lowercase, rooted); submitting the already-rooted 'override.example.com.' returns the identical 'override.example.com.' (no second dot).

Actual (emulator): FirewallRule = {'FirewallRuleGroupId': 'rslvr-frg-...', 'FirewallDomainListId': 'rslvr-fdl-...', 'Name': 'sim2real-behav-fr-ok-...', 'Priority': 610, 'Action': 'BLOCK', 'BlockResponse': 'OVERRIDE', 'BlockOverrideDomain': 'override.example.com', 'BlockOverrideDnsType': 'CNAME', 'BlockOverrideTtl': 60, ...} — BlockOverrideDomain echoed verbatim, unrooted. (Ids, names and timestamps in that dict are per-run values, not part of the requirement.)

AssertionError raised at check_route53resolver_create_firewall_rule_override_without_block_override_rejected.py:93 — assert good["BlockOverrideDomain"] == CANONICAL_OVERRIDE_DOMAIN.

## Steps to Reproduce
1. route53resolver.CreateFirewallRuleGroup(CreatorRequestId=<uuid>, Name=<name>) -> FirewallRuleGroup.Id
2. route53resolver.CreateFirewallDomainList(CreatorRequestId=<uuid>, Name=<name>) -> FirewallDomainList.Id
3. route53resolver.CreateFirewallRule(CreatorRequestId=<uuid>, FirewallRuleGroupId=<group id>, FirewallDomainListId=<list id>, Priority=610, Action='BLOCK', BlockResponse='OVERRIDE', BlockOverrideDomain='override.example.com', BlockOverrideDnsType='CNAME', BlockOverrideTtl=60, Name=<rule name>)
4. Read FirewallRule.BlockOverrideDomain in the response: AWS returns 'override.example.com.', the emulator returns 'override.example.com'.
5. Repeat step 3 with BlockOverrideDomain='override.example.com.' (and with 'OverRide.Example.COM') on a second domain list: AWS returns 'override.example.com.' in both cases.
6. ListFirewallRules(FirewallRuleGroupId=<group id>) and confirm the listed rule reports the same canonical value.

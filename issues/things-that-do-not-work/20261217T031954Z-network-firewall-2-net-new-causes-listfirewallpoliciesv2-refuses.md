Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.next-generation-policy-listing-rejects-unissued-token network-firewall.disassociate-last-subnet-rejected network-firewall.subnet-change-protection-blocks-associate-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall.next-generation-policy-listing-rejects-unissued-token|run#14|AssertionError|assert got == ("InvalidRequestException", "Next token is invalid."), (
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 81d5cacb0e3188f3cb9c9e5ab16a6b6d213e26fb

# network-firewall: 2 net-new causes — ListFirewallPoliciesV2 refuses an unissued NextToken with the wrong message, and the last-subnet DisassociateSubnets scenario never reaches a verdict

> _Note: this issue was identified against the code base at commit `81d5cacb0e3188f3cb9c9e5ab16a6b6d213e26fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallPoliciesV2

## Description
Two net-new root causes in the network-firewall service. BOTH must be closed before this issue is submitted.

Cause 1 of 2: ListFirewallPoliciesV2 refuses a well-formed but never-issued NextToken with the right error code but the wrong message.
Failing check: network-firewall.next-generation-policy-listing-rejects-unissued-token
AWS: Smithy com.amazonaws.networkfirewall#ListFirewallPoliciesV2 (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) takes NextToken (PaginationToken, length 1-4096, pattern ^[0-9A-Za-z:\/+=]+$) and MaxResults (1-100), is @paginated (inputToken/outputToken NextToken, items FirewallPoliciesV2, pageSize MaxResults) and models InvalidRequestException (client, HTTP 400). A token that satisfies the pattern and length but was never returned by this listing is refused with HTTP 400, Error.Code InvalidRequestException and the message "Next token is invalid." — that message is entirely fixed text with no variable part (it does not echo the token). The refusal is inert: a token the listing DID issue still continues from the same place, reaching the same policies in the same order, both before and after the refused call.
Emulator: the code is correct (InvalidRequestException) but the message is reworded to "NextToken is not a pagination token this listing issued." — different fixed text, different capitalisation of the member name, and a different sentence shape, so the check fails with "AssertionError: an unissued NextToken was refused with ('InvalidRequestException', 'NextToken is not a pagination token this listing issued.')".
Why: an error message is part of the contract a client sees. Pagination wrappers and test suites match AWS's "Next token is invalid." to tell an expired/forged token apart from a throttle or a validation error on another member; against the emulator that match fails, and a human reading the emulator's text sees a sentence AWS never emits, so error handling validated here does not transfer to AWS.
Fix: the Network Firewall ListFirewallPoliciesV2 handler's pagination-token validation (its NextToken decode/lookup path) — an unrecognised token must be refused with InvalidRequestException and AWS's exact message "Next token is invalid.", leaving previously issued tokens usable.

Cause 2 of 2: the DisassociateSubnets last-subnet rejection scenario never reaches a verdict — the check is cut off by the replay budget with no result.
Failing check: network-firewall.disassociate-last-subnet-rejected
AWS: Smithy com.amazonaws.networkfirewall#DisassociateSubnets takes FirewallArn/FirewallName, UpdateToken and SubnetIds (required) and models InvalidRequestException and InvalidOperationException (client, HTTP 400); the remainder is recorded behavior only. Removing a firewall's LAST remaining subnet mapping is refused with HTTP 400, Error.Code InvalidRequestException and the message "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]" — fixed text `availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [` … `]`, the bracketed value being the SubnetIds entry from the request. The refusal has no effect (DescribeFirewall still reports that mapping), and the positive control succeeds: after AssociateSubnets adds a second subnet in another AZ, disassociating the first leaves only the second mapped.
Emulator: the check produces no verdict at all — replay reports "the check timed out: its process outlived its 60s budget and was killed". Neither the refusal, nor the unchanged mapping, nor the positive control is ever observed, so whether this firewall invariant is enforced is unknown from the emulator's side. Hypothesis (neither the model nor the replay output names the stalling call): the scenario's calls are CreateVpc + the vpc_available waiter, CreateSubnet, CreateFirewallPolicy, CreateFirewall, DescribeFirewall (for the UpdateToken), DisassociateSubnets, DescribeAvailabilityZones, a second CreateSubnet, AssociateSubnets, DisassociateSubnets, DescribeFirewall, and the teardown's DeleteFirewall + DescribeFirewall-until-ResourceNotFoundException (up to 90 polls) and DeleteFirewallPolicy retried while it reads InvalidOperationException — a mapping change or a deletion that never converges in any of those loops consumes the whole budget.
Why: a client cannot learn that stripping a firewall's only subnet is refused, and the scenario hangs instead of passing or failing. A firewall left with zero subnet mappings has no endpoint and inspects nothing, so an emulator that neither refuses the call nor converges leaves every subnet-mapping workflow (and any suite asserting this invariant) stuck rather than answered.
Fix: the Network Firewall DisassociateSubnets handler and the firewall-state convergence it shares with AssociateSubnets/DeleteFirewall — removing the last mapping must be refused promptly with InvalidRequestException and AWS's message (the request's subnet id in the `parameter: [...]` suffix) and leave SubnetMappings intact, while subnet-mapping changes and firewall deletion must reach their terminal state so the scenario completes.

Traces: network-firewall.next-generation-policy-listing-rejects-unissued-token (cause 1), network-firewall.disassociate-last-subnet-rejected (cause 2).

Related open issues that do NOT cover these: 20261217T020654Z-network-firewall-firewallpolicyv2response-is-built-from-the-v1.md concerns the CONTENT of FirewallPolicyV2Response (ARN resource type, LastModifiedTime, Tags), not the listing's token validation; 20261217T020654Z-network-firewall-aws-managed-stateful-rule-groups-are.md and 20261201T171133Z-network-firewall-a-stateful-drop-rule-is-never.md own other concerns. The replay report did not mark either check above as owned or already filed.

## Evidence
Replay of suite simparity-behavioral-aws-v1 (emulator serving; overall 35/52 passed; network-firewall 24/28 passed, 4 failed — 2 of those 4 are OWNED by existing issues and are excluded here).

Cause 1 — [mismatch] network-firewall.next-generation-policy-listing-rejects-unissued-token
Setup: two policies created with CreateFirewallPolicyV2 (PolicyMode ENFORCE, FirewallDefaultAction DROP); a MaxResults=1 listing is walked until it issues a NextToken, and that issued token is confirmed to continue past the first page to both own policies.
Failing call (check line 110 region):
  nfw.list_firewall_policies_v2(MaxResults=1, NextToken="Zm9yZ2VkLXBhZ2UtdG9rZW4tMDAwMDAwMDAwMDAw")  # matches the NextToken pattern/length, never issued by the service
Expected: HTTP 400, Error.Code="InvalidRequestException", Error.Message="Next token is invalid." (fixed text, no variable part).
Actual: ('InvalidRequestException', 'NextToken is not a pagination token this listing issued.') — the harness raised "AssertionError: an unissued NextToken was refused with ('InvalidRequestException', 'NextToken is not a pagination token this listing issued.')". The code matches; only the message diverges.
Model consulted: smithy_query query=operation operation=ListFirewallPoliciesV2 — NextToken PaginationToken (1-4096, ^[0-9A-Za-z:\/+=]+$), MaxResults 1-100, paginated{inputToken/outputToken NextToken, items FirewallPoliciesV2}, errors include InvalidRequestException (client, 400).

Cause 2 — [mismatch] network-firewall.disassociate-last-subnet-rejected
Setup the check performs: CreateVpc 10.88.0.0/16 (+ vpc_available waiter), CreateSubnet 10.88.1.0/24 in the first available AZ, CreateFirewallPolicy (StatelessDefaultActions/StatelessFragmentDefaultActions [aws:forward_to_sfe]), CreateFirewall with that single SubnetMapping, DescribeFirewall for the UpdateToken.
Expected: DisassociateSubnets(FirewallArn=<arn>, SubnetIds=[<the only subnet>]) is refused with Error.Code="InvalidRequestException" and Error.Message="availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<that subnet id>]" (the bracketed id is the request's SubnetIds entry); DescribeFirewall still reports that one mapping; then AssociateSubnets with a second subnet in another AZ (10.88.2.0/24) succeeds and DisassociateSubnets of the first leaves only the second mapped.
Actual: "the check timed out: its process outlived its 60s budget and was killed" — no assertion is reached, so no error code, no message and no final SubnetMappings are produced at all.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1).
3. Cause 1 — replay network-firewall.next-generation-policy-listing-rejects-unissued-token, or by hand against the emulator: call CreateFirewallPolicyV2 twice (FirewallPolicyV2={"PolicyMode": "ENFORCE", "FirewallDefaultAction": "DROP"}); call ListFirewallPoliciesV2(MaxResults=1) until a NextToken is returned; then call ListFirewallPoliciesV2(MaxResults=1, NextToken="Zm9yZ2VkLXBhZ2UtdG9rZW4tMDAwMDAwMDAwMDAw"). It is refused InvalidRequestException with "NextToken is not a pagination token this listing issued."; AWS answers InvalidRequestException "Next token is invalid.".
4. Cause 2 — replay network-firewall.disassociate-last-subnet-rejected. It never reaches an assertion (killed at the 60 s budget). By hand: create a VPC 10.88.0.0/16 and one subnet 10.88.1.0/24, a policy with StatelessDefaultActions/StatelessFragmentDefaultActions [aws:forward_to_sfe], and a firewall mapping only that subnet; read its UpdateToken with DescribeFirewall; call DisassociateSubnets(FirewallArn=<arn>, SubnetIds=[<that subnet>]) and then DescribeFirewall; then AssociateSubnets a second subnet in another AZ, DisassociateSubnets the first, DescribeFirewall again, and finally DeleteFirewall followed by DescribeFirewall until ResourceNotFoundException and DeleteFirewallPolicy. Watch which of these calls fails to converge inside the budget.

Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.disassociate-last-subnet-rejected network-firewall.subnet-change-protection-blocks-associate-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 24e9f924c6e951017d8689ec58db40a19ea256b1

# network-firewall: the last-subnet DisassociateSubnets scenario still reaches no verdict — the check is killed at the 60 s replay budget, so neither the InvalidRequestException refusal, its inert effect, nor the two-subnet positive control is ever observed

> _Note: this issue was identified against the code base at commit `24e9f924c6e951017d8689ec58db40a19ea256b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateSubnets

## Description
Cause 1 of 1: the Network Firewall last-subnet DisassociateSubnets scenario reaches no assertion at all — the check process outlives the 60 s replay budget and is killed, so the emulator produces no refusal, no unchanged-mapping read and no positive control.
Failing check: network-firewall.disassociate-last-subnet-rejected

AWS: Smithy com.amazonaws.networkfirewall#DisassociateSubnets (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) takes FirewallArn/FirewallName, an optional UpdateToken (pattern ^([0-9a-f]{8})-([0-9a-f]{4}-){3}([0-9a-f]{12})$) and the required SubnetIds (AzSubnets), and models InvalidRequestException, InvalidOperationException, InvalidTokenException, ResourceNotFoundException and ThrottlingException (client, HTTP 400) plus InternalServerError (500). The last-mapping rule itself is recorded behavior only: a DisassociateSubnets that would leave a firewall with ZERO subnet mappings is refused with HTTP 400, Error.Code "InvalidRequestException" and the message "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]" — the fixed text is `availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [` … `]`, and the only variable part is the bracketed SubnetIds entry copied from the request. The refusal is inert (DescribeFirewall still reports that mapping), and once AssociateSubnets has added a second subnet in another AZ, disassociating the first succeeds and leaves only the second mapped. Every surrounding call the scenario needs (CreateVpc + vpc_available waiter, CreateSubnet, CreateFirewallPolicy, CreateFirewall, DescribeFirewall, AssociateSubnets, and the teardown's DeleteFirewall / DescribeFirewall-until-ResourceNotFoundException / DeleteFirewallPolicy / DeleteSubnet / DeleteVpc) converges on AWS well inside the budget.

Emulator: the replay reports "the check timed out: its process outlived its 60s budget and was killed" — no HTTP status, no error code, no message, no SubnetMappings read and no positive control, so whether the invariant is enforced cannot be observed at all. Hypothesis (neither the model nor the replay output names the stalling call, since the process is killed before any assertion runs): one of the scenario's convergence loops never terminates — a created VPC that never reports "available" to the vpc_available waiter, a firewall whose PROVISIONING -> READY settle never lands, a DeleteFirewall after which DescribeFirewall keeps answering instead of ResourceNotFoundException (the teardown polls it up to 90 times at 5 s), a DeleteFirewallPolicy that keeps answering InvalidOperationException while the deleted firewall's association drains (retried up to 300 s), or a DeleteSubnet/DeleteVpc stuck on DependencyViolation (retried up to 180 s each). Any one of those consumes the whole budget.

Why: a client never learns that stripping a firewall's only subnet mapping is refused, and worse, every caller of this lifecycle hangs instead of being answered — a firewall left with zero subnet mappings has no endpoint and inspects nothing, and any workflow or CI suite that creates a firewall, changes its subnet mappings and tears it down never completes against the emulator: it is killed by whatever budget wraps it rather than passing or failing.

Fix: the Network Firewall DisassociateSubnets handler together with the firewall-state convergence it shares with AssociateSubnets, CreateFirewall, DeleteFirewall and DeleteFirewallPolicy, and the EC2 VPC/subnet lifecycle this scenario's setup and teardown depend on — each of those transitions must reach its terminal state promptly so the scenario completes, and the last-mapping request must be refused with InvalidRequestException carrying AWS's message with the request's subnet id in the `parameter: [...]` suffix while SubnetMappings is left intact.

Already-filed context: this check is NOT marked ALREADY FILED or OWNED in the replay report, so it carries no owning replay key, and it is filed here on that basis. Open issues with near-identical titles describe the same stall and should be closed together with this one: 20261217T175624Z, 20261218T142323Z, 20261220T172219Z, 20261220T192857Z, 20261220T234710Z, 20261221T013754Z, 20261221T093720Z, 20261221T174524Z, 20261221T230343Z, 20261222T003708Z, 20261222T024130Z and 20261222T074608Z (all -network-firewall-...-disassociatesubnets-...). 20261217T031954Z-network-firewall-2-net-new-causes-listfirewallpoliciesv2-refuses.md lists this check in its Issue-Trace-Ids but its key binds only the ListFirewallPoliciesV2 token cause.

Traces: network-firewall.disassociate-last-subnet-rejected; handler path consulted in the checkout: services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/disassociate_subnets.rs.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving: 37/52 overall, 71.2%; network-firewall 24/28, 4 failed — the other three network-firewall failures are marked OWNED by existing issues).

[mismatch] network-firewall.disassociate-last-subnet-rejected
Harness error: "the check timed out: its process outlived its 60s budget and was killed".

What the check issues before it is killed (from the replayed check source):
  ec2.create_vpc(CidrBlock="10.88.0.0/16") + get_waiter("vpc_available").wait(VpcIds=[vpc], WaiterConfig={"Delay": 2, "MaxAttempts": 300})
  ec2.describe_availability_zones(Filters=[{"Name": "state", "Values": ["available"]}]) -> first AZ
  ec2.create_subnet(VpcId=vpc, CidrBlock="10.88.1.0/24", AvailabilityZone=az)
  nfw.create_firewall_policy(FirewallPolicy={"StatelessDefaultActions": ["aws:forward_to_sfe"], "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"]})
  nfw.create_firewall(FirewallPolicyArn=policy, VpcId=vpc, SubnetMappings=[{"SubnetId": subnet}], DeleteProtection=False, SubnetChangeProtection=False, FirewallPolicyChangeProtection=False)
  nfw.describe_firewall(FirewallArn=arn)            # for the UpdateToken
  nfw.disassociate_subnets(FirewallArn=arn, SubnetIds=[subnet])   # the asserted call

Expected (AWS): HTTP 400 with Error.Code="InvalidRequestException" and Error.Message="availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<the only subnet id>]" (fixed text exactly as quoted; the bracketed id is the request's SubnetIds entry). DescribeFirewall then still reports exactly that one mapping. Positive control: CreateSubnet 10.88.2.0/24 in a second available AZ, AssociateSubnets it, DisassociateSubnets the first subnet, DescribeFirewall reports only the second subnet mapped. Teardown completes.

Actual (emulator): the process is killed at the 60 s budget before any assertion runs — no status, no error code, no error message, no SubnetMappings, no positive control. The suite records the failure with no observed response at all.

Model consulted: smithy_query query=operation operation=DisassociateSubnets,AssociateSubnets,DeleteFirewall model_path=services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and observe [mismatch] network-firewall.disassociate-last-subnet-rejected: "the check timed out: its process outlived its 60s budget and was killed".
3. By hand against the emulator, timing EVERY call so the non-converging one is identified:
   a. ec2 CreateVpc CidrBlock=10.88.0.0/16, then poll DescribeVpcs until State=="available" (the check's vpc_available waiter).
   b. ec2 DescribeAvailabilityZones(Filters=[{Name: state, Values: [available]}]); take the first AZ.
   c. ec2 CreateSubnet VpcId=<vpc>, CidrBlock=10.88.1.0/24, AvailabilityZone=<az>.
   d. network-firewall CreateFirewallPolicy FirewallPolicy={"StatelessDefaultActions": ["aws:forward_to_sfe"], "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"]}.
   e. network-firewall CreateFirewall FirewallPolicyArn=<policy arn>, VpcId=<vpc>, SubnetMappings=[{SubnetId: <subnet>}]; then DescribeFirewall for the UpdateToken.
   f. network-firewall DisassociateSubnets(FirewallArn=<arn>, SubnetIds=[<that one subnet>]) — expect HTTP 400 InvalidRequestException "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]"; then DescribeFirewall and expect the mapping still present.
   g. Positive control: CreateSubnet 10.88.2.0/24 in a second available AZ, AssociateSubnets it, DisassociateSubnets the first subnet, DescribeFirewall — expect only the second subnet mapped.
   h. Teardown: UpdateFirewallDeleteProtection(false), DeleteFirewall, then DescribeFirewall repeatedly until it answers ResourceNotFoundException; DeleteFirewallPolicy (retrying while it answers InvalidOperationException); DeleteSubnet x2 and DeleteVpc (retrying while they answer DependencyViolation).
   Any step in (a), (e) or (h) that never reaches its terminal state is the stall consuming the 60 s budget.
4. Re-replay network-firewall.disassociate-last-subnet-rejected and require it to reach a verdict within the budget.

Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance|run#21|Timeout|time.sleep(2)
Issue-Key: ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice|_poll#38|Timeout|time.sleep(interval_s)
Issue-Key: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 24fc62582fa041ef311e57793708327bb9e53ddb

# ec2: 2 net-new causes — an accepted Spot Instance request never settles out of pending-evaluation (neither price-too-low nor fulfilment is ever reported), and a two-VPC peering data-plane scenario never converges to a verdict

> _Note: this issue was identified against the code base at commit `24fc62582fa041ef311e57793708327bb9e53ddb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSpotInstanceRequests

## Description
Two net-new root causes on the ec2 surface. BOTH must be closed before this issue is submitted.

=== Cause 1 of 2: an accepted Spot Instance request never settles — DescribeSpotInstanceRequests keeps reporting pending-evaluation, so neither the price-too-low outcome nor fulfilment/active is ever reached ===
Failing checks: ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance, ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice.
AWS:      Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) declares SpotInstanceRequest$State targeting the SpotInstanceState enum [open, active, closed, cancelled, failed, disabled], SpotInstanceRequest$Status targeting SpotInstanceStatus {Code, Message, UpdateTime}, and SpotInstanceRequest$InstanceId ("The instance ID, if an instance has been launched to fulfill the Spot Instance request"); RequestSpotInstances and DescribeSpotInstanceRequests declare no modelled errors, so the state machine itself is recorded behavior only. Recorded behavior: every accepted request LEAVES pending-evaluation within the poll window and settles. (a) A one-time request whose SpotPrice is below the live market price for the instance type/product/AZ is accepted into State `open` and settles to Status.Code `price-too-low`, names no InstanceId, and launches no instance; the same launch specification with SpotPrice omitted is fulfilled to State `active` / Status.Code `fulfilled` naming the instance it launched. (b) A RunInstances carrying InstanceMarketOptions {MarketType: spot} mints an implicit request that reaches State `active` / Status.Code `fulfilled` pointing at the launched instance; CancelSpotInstanceRequests then moves it to State `cancelled` / Status.Code `request-canceled-and-instance-running` while the instance keeps running with InstanceLifecycle `spot`; terminating that instance by hand is recorded on the request as Status.Code `instance-terminated-by-user` with State still `cancelled`.
Emulator: neither check reaches any verdict — both end `Error: Check timed out after 60.0s`. In each, the only wait that precedes the first unmet assertion is a bounded DescribeSpotInstanceRequests poll on the request's own State/Status (`spot request <id> settling out of 'pending-evaluation'` in the under-bid check, `the implicit spot request <id> reaching state 'active'` in the cancel check). Hypothesis: accepted spot requests are never evaluated against a market price and never transitioned, so they remain at Status.Code `pending-evaluation` indefinitely and no terminal spot outcome — price-too-low, fulfilled, request-canceled-and-instance-running or instance-terminated-by-user — is ever observable.
Why:      a client cannot tell what happened to a spot request. A bid AWS parks as open/price-too-low hangs with no explanation, so bid tuning, capacity fallback and any "did my request fail on price" branch never resolve; a request AWS fulfils never names the instance it launched, so a client cannot join the request to the instance it is paying for, cannot observe that cancelling the request leaves a running instance behind, and cannot attribute the eventual termination. Every poll a client writes against the documented state machine becomes an unbounded wait.
Fix:      the spot request state machine behind services/service-com-amazonaws-ec2-amazonec2/src/ops/request_spot_instances.rs, run_instances.rs (the implicit request minted from InstanceMarketOptions) and describe_spot_instance_requests.rs, together with the spot request record in crate::state — evaluate an accepted request against the published spot price and drive it to a terminal State/Status.Code pair (open/price-too-low with no InstanceId, or active/fulfilled naming the instance), and record the cancel and terminate transitions on it.
Note:      both of these check ids appear in the Issue-Trace-Ids of the RESOLVED issue 20261128T132842Z-ec2-runinstances-and-spot-purchase-5-new-net-new... (filed as 20261128T132842Z-ec2-runinstances-and-spot-purchase-5-net-new.md, Causes 1 and 2). That fix did not land for them: both checks still produce no verdict at all.
Traces:   ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance, ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice.

=== Cause 2 of 2: the bidirectional VPC-peering data-plane scenario never converges — the fixture's guest-observability barrier is never satisfied, so the check produces no verdict ===
Failing check: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides.
AWS:      recorded behavior only (this is a data-plane property, not a modelled shape). Recorded behavior: two VPCs (10.61.0.0/16 and 10.62.0.0/16) joined by a peering connection that is created pending-acceptance, accepted, and reaches `active`, carry TCP in BOTH directions while BOTH route tables hold the peer route; deleting one side's route blocks both directions while each host still answers its own listener on 127.0.0.1 and the peering stays `active`; restoring it brings traffic back. The truth is only visible from inside the guests, so the fixture first requires each launched instance to become an SSM managed node (DescribeInstanceInformation PingStatus `Online`) and then to answer its own in-guest listener with its own nonce, before any leg runs.
Emulator: the check ends `Error: Check timed out after 60.0s` with no verdict. Everything before the first leg is a bounded poll on emulator-served state: the peering reaching pending-acceptance and then `active`, each instance's SSM agent reaching PingStatus `Online`, and each guest's own listener answering `http://127.0.0.1:8080/nonce` with its nonce via AWS-RunShellScript. Hypothesis: one of those never becomes true — the launched guests never register as managed nodes and/or in-guest commands never produce the listener's output — so the fixture's barrier never clears and no routing leg is ever exercised.
Why:      the central guarantee of VPC peering — that it carries packets only while both sides hold the route — is unobservable. A client cannot verify that a peering it created and accepted actually carries traffic, nor that removing one side's route stops it, so a routing regression is undetectable through the emulator.
Fix:      the EC2 data plane's guest boot and SSM managed-node registration path, and the in-guest AWS-RunShellScript execution that must return the guest's stdout (services/service-com-amazonaws-ec2-amazonec2 guest/data-plane support and its SSM Run Command integration), so a launched instance becomes Online and its in-guest listener and client legs report real output within the poll windows.
Note:      open issues 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md and 20261115T122414Z-ec2-in-guest-commands-return-no-output-so-vpc-routing-is-unobservable.md record neighbouring guest-environment gaps, and the sibling peering checks are owned by 20261206T095645Z-ec2-a-vpc-peering-connection-that-fails-on.md and 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md; the replay did NOT mark this check as covered by any of them.
Traces:   ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides.

## Evidence
All three checks from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (1864/2297 passed, 81.1%; bootstrap_signal false — EC2 and SSM both answered).

Cause 1 — ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance, verdict mismatch:
  Error: Check timed out after 60.0s
  Expected: RequestSpotInstances(Type="one-time", InstanceCount=1, SpotPrice=<below market>, LaunchSpecification={...}) is accepted into State "open", then DescribeSpotInstanceRequests reports Status.Code "price-too-low" with State "open" and NO InstanceId, and DescribeInstances filtered to that request finds nothing; the control request with SpotPrice omitted reaches State "active" / Status.Code "fulfilled" and names its instance.
  Actual: no verdict — the request never leaves Status.Code "pending-evaluation" (the only wait before the first assertion is `_poll(... r["Status"]["Code"] != "pending-evaluation", timeout_s=300)`).

Cause 1 — ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice, verdict mismatch:
  Error: Check timed out after 60.0s
  Expected: the implicit request behind a MarketType=spot RunInstances reaches State "active" / Status.Code "fulfilled" with InstanceId == the launched instance; after CancelSpotInstanceRequests it reports State "cancelled" / Status.Code "request-canceled-and-instance-running" with the instance still running; after a manual terminate it reports Status.Code "instance-terminated-by-user" with State "cancelled".
  Actual: no verdict — the poll `the implicit spot request <id> reaching state 'active'` never completes.

Cause 2 — ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides, verdict mismatch:
  Error: Check timed out after 60.0s
  Expected: the peering reaches pending-acceptance then "active"; both instances become SSM managed nodes with PingStatus "Online"; each guest answers its own 127.0.0.1:8080/nonce with its own nonce; then with both peer routes present a->b and b->a both return HTTP 200 with the peer's nonce and each side's access log records the peer's address, and with one side's route deleted both directions are blocked while the peering stays "active".
  Actual: no verdict — the fixture's pre-leg barrier (managed-node Online, then the in-guest listener answering its nonce) never clears inside the budget.

The instance ids, request ids, nonces and generated names in the recording are per-run values; the state/status transitions and the both-ways/blocked outcomes are the requirement.

## Steps to Reproduce
Cause 1 (a): read a market price with DescribeSpotPriceHistory for t3.micro / Linux-UNIX in an AZ, then RequestSpotInstances(Type="one-time", InstanceCount=1, SpotPrice=<strictly below that price>, LaunchSpecification={ImageId:<AL2023 AMI>, InstanceType:"t3.micro", SubnetId:<subnet>, SecurityGroupIds:[<sg>]}) and poll DescribeSpotInstanceRequests(SpotInstanceRequestIds=[<id>]) — the request stays at Status.Code "pending-evaluation" and never reaches State "open" / Status.Code "price-too-low". Repeat with SpotPrice omitted — it never reaches State "active" / Status.Code "fulfilled" either.

Cause 1 (b): RunInstances(ImageId=<AL2023 AMI>, InstanceType="t3.micro", MinCount=1, MaxCount=1, SubnetId=<subnet>, SecurityGroupIds=[<sg>], InstanceMarketOptions={"MarketType":"spot","SpotOptions":{"SpotInstanceType":"one-time","InstanceInterruptionBehavior":"terminate"}}), take Instances[0].SpotInstanceRequestId, and poll DescribeSpotInstanceRequests for it — it never reaches State "active" / Status.Code "fulfilled". Then CancelSpotInstanceRequests on it and poll again — State "cancelled" / Status.Code "request-canceled-and-instance-running" is never reported.

Cause 2: build two VPCs (10.61.0.0/16 and 10.62.0.0/16) each with one public subnet, internet gateway and default route; CreateVpcPeeringConnection, wait for pending-acceptance, AcceptVpcPeeringConnection, wait for active; add the peer route to both route tables; launch one AL2023 instance per side with an SSM-capable instance profile at the fixed addresses 10.61.1.10 and 10.62.1.10; poll SSM DescribeInstanceInformation for PingStatus "Online" on both, then SendCommand(AWS-RunShellScript) on each to curl its own 127.0.0.1:8080/nonce. Observe that the managed-node/in-guest barrier never clears, so no routing leg runs.

Re-replay the three listed checks to confirm the fix.

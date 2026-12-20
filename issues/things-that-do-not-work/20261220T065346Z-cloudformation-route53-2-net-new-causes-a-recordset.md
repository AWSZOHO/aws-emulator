Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected
Issue-Key: cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy|run#25|AssertionError|assert in_east == [['"moved-by-template"']], f"East holds {in_east!r} after the move"
Issue-Key: cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected|run#23|AssertionError|assert refused == "UPDATE_ROLLBACK_COMPLETE", f"the conflicting move ended {refused!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842

# cloudformation__route53: 2 net-new causes — a RecordSet HostedZoneId change erases the record from the zone that held it, and a move into a zone already holding that name/type is accepted instead of refused

> _Note: this issue was identified against the code base at commit `7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Two net-new root causes in the AWS::Route53::RecordSet provisioner's replacement path when HostedZoneId changes. The open issue 20261209T124555Z-cloudformation-route53-route-53-cloudformation-replacement-in-place-updates-of.md describes those updates rolling back as NotImplemented and does not cover either cause below — the updates now run, but they run wrongly. A fixer must close BOTH causes before submitting.

Cause 1 of 2: the replacement deletes the record out of the zone that previously held it.
AWS: HostedZoneId is a create-only property of AWS::Route53::RecordSet, so changing it is a replacement, not an in-place update. CloudFormation creates the record in the newly named zone during the update and then reports the old logical resource DELETE_COMPLETE in the cleanup phase — but because the record set's physical identity is its name, which the template did not change, the copy sitting in the zone that held it is left in place and simply falls outside the stack. After the update: the stack is UPDATE_COMPLETE, the stack Outputs still carry the same two zone ids, BOTH zones answer ListResourceRecordSets with the TXT record carrying the template's value, the resource's event statuses hold exactly one CREATE_COMPLETE and end with [UPDATE_COMPLETE, DELETE_COMPLETE], and DescribeStackResource reports PhysicalResourceId as the record name without its trailing dot.
Emulator: the update reaches UPDATE_COMPLETE, but the previously holding zone answers with no record at all — "AssertionError: East holds [] after the move".
Why: a client that moves a record between zones by template loses the record it still owns in the original zone. On AWS that leftover copy is a real, live record a caller must clean up (it blocks DeleteHostedZone on the old zone); the emulator silently removes it, so any workflow that reads or deletes it afterwards diverges, and the delete the emulator performs is a change to a zone the stack no longer references.
Fix: the AWS::Route53::RecordSet provisioner's replacement handling in the CloudFormation service — a create-only HostedZoneId change must create in the new zone and leave the prior zone's record set untouched when the cleanup-phase delete targets a physical id the replacement now owns.
Traces: check cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy.

Cause 2 of 2: moving a RecordSet into a zone that already holds the same name and type is accepted instead of refused and rolled back.
AWS: the replacement's create is a Route 53 ChangeResourceRecordSets CREATE for a name/type pair the target zone already holds, which Route 53 refuses with InvalidChangeBatch. CloudFormation records the record-set resource UPDATE_FAILED and the stack settles UPDATE_ROLLBACK_COMPLETE; nothing moves — the original record keeps its template value in the old zone and the out-of-band copy keeps its own value in the target zone. Once that conflicting copy is deleted, the identical UpdateStack succeeds (UPDATE_COMPLETE) and the record appears in the target zone.
Emulator: the conflicting move settles UPDATE_COMPLETE — "AssertionError: the conflicting move ended 'UPDATE_COMPLETE'" — so the duplicate create was never refused and no UPDATE_FAILED event was recorded.
Why: a client gets a stack reporting success over a change Route 53 refuses, and whatever value already occupied that name/type in the target zone is silently overwritten or duplicated; the UPDATE_FAILED event and the UPDATE_ROLLBACK_COMPLETE status that deployment tooling keys on never appear.
Fix: route53's ChangeResourceRecordSets duplicate-RRset refusal (an existing name/type in the zone must refuse a CREATE with InvalidChangeBatch), and the AWS::Route53::RecordSet provisioner's propagation of that refusal into UPDATE_FAILED plus a stack rollback.
Traces: check cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected.

## Evidence
Cause 1 — check cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy:
  Expected after UpdateStack repoints HostedZoneId from the East zone to the West zone: UPDATE_COMPLETE; ListResourceRecordSets on West -> [['"moved-by-template"']] and on East -> [['"moved-by-template"']]; the Entry resource's statuses hold one CREATE_COMPLETE and end [UPDATE_COMPLETE, DELETE_COMPLETE]; DescribeStackResource PhysicalResourceId == the record name without the trailing dot.
  Actual: AssertionError: East holds [] after the move.

Cause 2 — check cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected:
  Expected: with a TXT record of the same name already created out of band in the West zone, UpdateStack repointing HostedZoneId to West settles UPDATE_ROLLBACK_COMPLETE, the Entry resource records UPDATE_FAILED, East still holds [['"moved-by-template"']] and West still holds [['"placed-outside-the-stack"']]; after deleting the West copy the same update settles UPDATE_COMPLETE.
  Actual: AssertionError: the conflicting move ended 'UPDATE_COMPLETE'.

## Steps to Reproduce
Shared setup: CreateStack a template that declares two Route 53 hosted zones (exported as Outputs East and West) and one AWS::Route53::RecordSet of type TXT named entry.<zone>. whose HostedZoneId is Fn::Ref of the East zone and whose value is "moved-by-template". Wait for CREATE_COMPLETE.

Cause 1:
1. Confirm the record is in East and absent from West.
2. UpdateStack with the same template, HostedZoneId now pointing at the West zone. Wait for the terminal status.
3. AWS: UPDATE_COMPLETE and BOTH zones list the TXT record. Emulator: UPDATE_COMPLETE but East lists nothing.

Cause 2:
1. Before the move, ChangeResourceRecordSets a CREATE of the same TXT name in the West zone with a different value ("placed-outside-the-stack").
2. UpdateStack repointing HostedZoneId to West. Wait for the terminal status.
3. AWS: UPDATE_ROLLBACK_COMPLETE with the record resource UPDATE_FAILED, both copies intact. Emulator: UPDATE_COMPLETE.
4. Delete the out-of-band West copy and re-run the same UpdateStack: it settles UPDATE_COMPLETE on AWS, which is the control that the move itself is legal.

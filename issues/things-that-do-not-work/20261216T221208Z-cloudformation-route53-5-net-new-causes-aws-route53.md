Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53.deploy-route53-recordset-protection-blocks-record-changes-until-the-stack-drops-it cloudformation__route53.deploy-route53-recordset-protection-comment-change-replaces-the-protection cloudformation__route53.deploy-route53-recordset-protection-dropped-with-a-record-edit-in-one-update-rejected cloudformation__route53.deploy-route53-recordset-protection-second-stack-guarding-the-same-set-rejected cloudformation__route53.deploy-route53-dnssec-tags-unsupported-property-rejected cloudformation__route53.deploy-route53-cidrcollection-template-id-ignored-getatt-reports-service-id cloudformation__route53.deploy-route53-delegationset-template-id-ignored-then-delete-refused-on-the-model-mismatch cloudformation__route53.deploy-route53-hosted-zone-tag-updates-keep-the-zone-id cloudformation__route53.deploy-route53-hosted-zone-unchanged-template-update-rejected cloudformation__route53.deploy-route53-hostedzone-name-transform-keeps-drift-in-sync-until-comment-changes cloudformation__route53.deploy-route53-hostedzone-resource-drift-for-an-undeclared-logical-id-rejected
Issue-Key: cloudformation__route53|CreateStack|ValidationError
Issue-Key: cloudformation__route53.deploy-route53-cidrcollection-template-id-ignored-getatt-reports-service-id|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__route53.deploy-route53-delegationset-template-id-ignored-then-delete-refused-on-the-model-mismatch|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__route53.deploy-route53-hosted-zone-tag-updates-keep-the-zone-id|run#20|AssertionError|assert status == "UPDATE_COMPLETE", f"Owner=v2 update ended {status!r}"
Issue-Key: cloudformation__route53.deploy-route53-hosted-zone-unchanged-template-update-rejected|run#24|AssertionError|assert status == "UPDATE_COMPLETE", f"comment update ended {status!r}"
Issue-Key: cloudformation__route53.deploy-route53-hostedzone-name-transform-keeps-drift-in-sync-until-comment-changes|run#15|AssertionError|assert got == ("DETECTION_COMPLETE", "IN_SYNC", 0), f"first detection ended {got!r}"
Issue-Key: cloudformation__route53.deploy-route53-hostedzone-resource-drift-for-an-undeclared-logical-id-rejected|run#18|AssertionError|assert got == ("Zone", zone_id, "AWS::Route53::HostedZone", "IN_SYNC"), (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# cloudformation__route53: 5 net-new causes — AWS::Route53::RecordSetProtection and ::DNSSEC are unregistered resource types, a read-only Id in a template fails the create, HostedZone in-place updates roll back, and HostedZone drift is reported MODIFIED

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Five net-new root causes under the cloudformation__route53 heading. Each cause is numbered with its own failing check ids; all five must be closed before submitting.

Cause 1 of 5: CloudFormation registers no AWS::Route53::RecordSetProtection resource type, so every template declaring one is refused at CreateStack.
AWS: per the aws-resource-route53-recordsetprotection template reference, AWS::Route53::RecordSetProtection is a supported type: a stack declaring one creates the protection, Route 53 lists it under the resource's normalised Ref and refuses edits to the record set it names; an update dropping it frees the set; a Comment change replaces it delete-first under the same identifier; one update that both drops the protection and edits the record fails on the record and rolls back with the pin intact; and a second stack guarding a name and type another stack already guards fails early validation as a name conflict, leaving the first guard untouched.
Emulator: CreateStack is refused before any resource is attempted — botocore ClientError (ValidationError) "Template format error: Unrecognized resource types: [AWS::Route53::RecordSetProtection]".
Why: none of the protection lifecycle can be expressed in CloudFormation at all; a template that AWS accepts cannot even be submitted, so every stack carrying a record-set protection fails at creation.
Fix: the CloudFormation resource-type registry plus a handler for AWS::Route53::RecordSetProtection (create/update/delete, Ref normalisation and the name-conflict validation).
Traces: cloudformation__route53.deploy-route53-recordset-protection-blocks-record-changes-until-the-stack-drops-it, cloudformation__route53.deploy-route53-recordset-protection-comment-change-replaces-the-protection, cloudformation__route53.deploy-route53-recordset-protection-dropped-with-a-record-edit-in-one-update-rejected, cloudformation__route53.deploy-route53-recordset-protection-second-stack-guarding-the-same-set-rejected.

Cause 2 of 5: CloudFormation registers no AWS::Route53::DNSSEC resource type, so the Tags-validation refusal cannot be observed.
AWS: per the aws-resource-route53-dnssec template reference, AWS::Route53::DNSSEC takes no Tags: a template that gives it Tags fails property validation (the property is not in the resource schema) and nothing is created, while the same template without Tags clears validation and creates its hosted zone.
Emulator: CreateStack answers ValidationError "Template format error: Unrecognized resource types: [AWS::Route53::DNSSEC]", so both the refusal and the positive control are wrong — the valid template is refused too.
Why: a client cannot sign a zone through CloudFormation, and the property-validation error it would get for Tags is replaced by a type error that also rejects correct templates. Related but not covering: open issue 20261117T122437Z-cloudformation-kml-route53-2-net-new-causes-aws.md (filed under the cloudformation__kms__route53 heading) reports the same missing type from a KeySigningKey scenario; this check is listed under cloudformation__route53 and its Tags-validation outcome is not covered there.
Fix: the CloudFormation resource-type registry plus a handler for AWS::Route53::DNSSEC, including per-property schema validation.
Traces: cloudformation__route53.deploy-route53-dnssec-tags-unsupported-property-rejected.

Cause 3 of 5: a template value for a read-only Id property fails the resource create instead of being ignored.
AWS: per the aws-resource-route53-cidrcollection and aws-resource-route53-delegationset template references, Id is read-only on both types: a template value for it is ignored, the resource is created with the id Route 53 assigned, Ref and Fn::GetAtt Id report that service id (the declared id names no collection), and for the delegation set the declared id is kept in the resource model so the stack delete is then refused on the mismatch.
Emulator: the resource itself fails — the stack ends ROLLBACK_COMPLETE with the resource CREATE_FAILED then DELETE_COMPLETE ([('Pool', 'CREATE_FAILED'), ('Pool', 'DELETE_COMPLETE'), ...] for the CIDR collection and [('Servers', 'CREATE_FAILED'), ('Servers', 'DELETE_COMPLETE'), ...] for the delegation set).
Why: templates that AWS deploys (read-only properties left in a template are common in generated and round-tripped templates) cannot be deployed at all, and the id-precedence behaviour a client depends on — service id wins, GetAtt reports it — is unobservable.
Fix: the AWS::Route53::CidrCollection and AWS::Route53::DelegationSet resource handlers — read-only properties must be dropped from the create request and the service-assigned id returned as the physical id.
Traces: cloudformation__route53.deploy-route53-cidrcollection-template-id-ignored-getatt-reports-service-id, cloudformation__route53.deploy-route53-delegationset-template-id-ignored-then-delete-refused-on-the-model-mismatch.

Cause 4 of 5: no-interruption updates of AWS::Route53::HostedZone roll the stack back instead of updating the zone in place.
AWS: HostedZoneTags and HostedZoneConfig.Comment are no-interruption properties: a stack update that only changes or drops HostedZoneTags reaches UPDATE_COMPLETE with the zone id unchanged and Route 53 listing the new tags, and an UpdateStack carrying a changed zone comment reaches UPDATE_COMPLETE with Route 53 showing the new comment (an UpdateStack with the stack's current template is refused with "No updates are to be performed" and leaves Route 53 untouched).
Emulator: both updates end UPDATE_ROLLBACK_COMPLETE ("Owner=v2 update ended 'UPDATE_ROLLBACK_COMPLETE'", "comment update ended 'UPDATE_ROLLBACK_COMPLETE'"), so the zone keeps its old tags and comment.
Why: a stack that owns a hosted zone can never be updated — the ordinary tag/comment edit rolls back, which also masks the no-op-update refusal — so configuration drift cannot be corrected through CloudFormation. Related but not covering: open issue 20261209T124555Z-cloudformation-route53-route-53-cloudformation-replacement-in-place-updates-of.md claims the replacement/NotImplemented family and owns other checks in this run; these two checks are reported with no owner.
Fix: the AWS::Route53::HostedZone resource handler's update path (tag set and HostedZoneConfig.Comment applied in place, physical id preserved) and CloudFormation's no-op update detection.
Traces: cloudformation__route53.deploy-route53-hosted-zone-tag-updates-keep-the-zone-id, cloudformation__route53.deploy-route53-hosted-zone-unchanged-template-update-rejected.

Cause 5 of 5: hosted-zone drift detection reports a declared, unmodified zone as MODIFIED/DRIFTED.
AWS: per the resource-type-model-false-drift guidance, a hosted zone declared with a mixed-case name and no trailing dot reads back lowercased and dotted yet detects IN_SYNC through the Name transform; only an out-of-band change (a comment edit) makes it MODIFIED. DetectStackResourceDrift for a logical id the stack does not declare is refused and records no drift row, while the same call for the declared hosted zone reports it IN_SYNC.
Emulator: the first detection on an untouched stack ends ('DETECTION_COMPLETE', 'DRIFTED', 1) and the declared zone's drift row reads ('Zone', '<zone id>', 'AWS::Route53::HostedZone', 'MODIFIED') where IN_SYNC is due.
Why: drift detection is a correctness signal; a zone reported permanently drifted makes the signal useless — an operator cannot distinguish a real out-of-band edit from the Name normalisation, and remediation tooling re-applies changes forever.
Fix: the AWS::Route53::HostedZone drift comparator — the declared Name must be normalised (lowercased, trailing dot) and defaulted members excluded before comparing with the live zone.
Traces: cloudformation__route53.deploy-route53-hostedzone-name-transform-keeps-drift-in-sync-until-comment-changes, cloudformation__route53.deploy-route53-hostedzone-resource-drift-for-an-undeclared-logical-id-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading cloudformation__route53: 6/26 passed, 20 failing checks, of which 9 are OWNED by open issues and 11 are net-new; those 11 cluster into the five causes above.

Cause 1 — four checks, each: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53::RecordSetProtection].
Cause 2 — botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53::DNSSEC].
Cause 3 — "AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Pool', 'CREATE_FAILED'), ('Pool', 'DELETE_COMPLETE'), ('sim2real-xsvc-r53cidr-id-<id>', 'ROLLBACK_COMPLETE')]" for a template whose AWS::Route53::CidrCollection carries Properties {Name, Id: <uuid>, Locations:[{LocationName: branch, CidrList:[203.0.113.0/24]}]}; and "AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Servers', 'CREATE_FAILED'), ('Servers', 'DELETE_COMPLETE'), ...]" for the delegation-set equivalent. The checks then grade Ref/GetAtt Id/Arn against the ids Route 53 assigned, which never happens.
Cause 4 — "AssertionError: Owner=v2 update ended 'UPDATE_ROLLBACK_COMPLETE'" (HostedZoneTags change) and "AssertionError: comment update ended 'UPDATE_ROLLBACK_COMPLETE'" (HostedZoneConfig.Comment change).
Cause 5 — "AssertionError: first detection ended ('DETECTION_COMPLETE', 'DRIFTED', 1)" on an untouched stack, and "AssertionError: drift of the declared zone ('Zone', 'Z4JD3SH66BWYTOB', 'AWS::Route53::HostedZone', 'MODIFIED')" where IN_SYNC is expected.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### cloudformation__route53'.
3. Cause 1: CreateStack with a template declaring AWS::Route53::RecordSetProtection — it must create the protection and the stack must reach CREATE_COMPLETE; the emulator answers 400 ValidationError naming the type as unrecognized.
4. Cause 2: CreateStack with AWS::Route53::DNSSEC carrying Tags (expect a property-validation failure and nothing created), then the same template without Tags (expect CREATE_COMPLETE with its hosted zone).
5. Cause 3: CreateStack with AWS::Route53::CidrCollection (and separately AWS::Route53::DelegationSet) whose Properties include a read-only Id; the stack must reach CREATE_COMPLETE, Ref/GetAtt Id must report the service-assigned id, and the declared id must name nothing.
6. Cause 4: deploy an AWS::Route53::HostedZone with HostedZoneTags, then UpdateStack changing/dropping the tags, and separately UpdateStack changing HostedZoneConfig.Comment — both must reach UPDATE_COMPLETE with the same zone id; re-submitting the current template must be refused with 'No updates are to be performed'.
7. Cause 5: deploy a hosted zone declared with a mixed-case name and no trailing dot, run DetectStackDrift (expect DETECTION_COMPLETE/IN_SYNC), then DetectStackResourceDrift for the declared logical id (IN_SYNC) and for an undeclared one (refused, no drift row); only after an out-of-band comment edit must the zone read MODIFIED.

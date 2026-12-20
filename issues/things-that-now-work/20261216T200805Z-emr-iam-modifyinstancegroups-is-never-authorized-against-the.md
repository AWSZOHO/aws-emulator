Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-arn-deny emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-tag-deny
Issue-Key: emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-arn-deny|_refusal#26|AssertionError|raise AssertionError(f"the request was expected to be refused, AWS accepted it: {answer!r}")
Issue-Key: emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-tag-deny|_refusal#26|AssertionError|raise AssertionError(f"the request was expected to be refused, AWS accepted it: {answer!r}")
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# emr__iam: ModifyInstanceGroups is never authorized against the cluster resource, so an explicit identity-based Deny on the cluster ARN (or conditioned on the cluster's tag) is ignored and the resize succeeds with 200

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceGroups

## Description
Cause 1 of 1: a ModifyInstanceGroups call that names the denied cluster in ClusterId is accepted instead of being refused by the caller's explicit Deny.
AWS: Smithy: ModifyInstanceGroups(ClusterId @length 0..256, InstanceGroups: InstanceGroupModifyConfigList) -> Unit, with only InternalServerError modeled; authorization refusals arrive as the service-common AccessDeniedException. Recorded behavior: when the calling principal's identity-based policy Allows elasticmapreduce:ModifyInstanceGroups but also carries an explicit Deny scoped to the cluster's ARN — or a Deny conditioned on that cluster's resource tag — a request that names that cluster in ClusterId is refused with HTTP 400 AccessDeniedException whose message is "User: <caller session ARN> is not authorized to perform: elasticmapreduce:ModifyInstanceGroups on resource: <cluster ARN> with an explicit deny in an identity-based policy": the fixed text is "User: ", " is not authorized to perform: ", " on resource: " and " with an explicit deny in an identity-based policy", with the assumed-role session ARN of the caller and the cluster ARN taken from the request and from state. The refused resize changes nothing (the TASK group still requests its previous count). The SAME resize sent WITHOUT ClusterId (group id only) is allowed and applies, and once the Deny is removed — or the guard tag deleted — the identical ClusterId-scoped call is allowed again.
Emulator: the ClusterId-scoped call answers HTTP 200 with an empty body and applies the resize; no AccessDeniedException is produced for either the ARN-scoped Deny or the tag-conditioned Deny. The operation is evidently dispatched without resolving ClusterId into a cluster resource ARN for the authorization decision, and without reading the cluster's tags for policy conditions.
Why: a client using the emulator to validate resource-scoped EMR policies gets a false pass for exactly the guardrail it is testing — an explicit Deny that real AWS enforces is silently ineffective, and the asymmetry the recording establishes (ClusterId denied, group-id-only allowed) disappears, so the policy's blast radius cannot be reasoned about at all.
Fix: the authorization path of ModifyInstanceGroups in the EMR crate — resolve the request's ClusterId to the cluster ARN (and read that cluster's tags) and evaluate the caller's identity-based policy against that resource before mutating any instance group; render the standard explicit-deny AccessDeniedException message above.
Traces: emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-arn-deny, emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-tag-deny.

## Evidence
Behavioral suite replay against the booted emulator (293/329 passed, bootstrap_signal false; emr__iam 0/2, 2 failed). Neither check is marked ALREADY FILED or OWNED. Both checks first prove the positive control — the caller's Allow is in force, since ListInstanceGroups on the same cluster succeeds and shows the TASK group.

1. emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-arn-deny [mismatch]: AssertionError: the request was expected to be refused, AWS accepted it: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}} — expected ('AccessDeniedException', "User: <session ARN> is not authorized to perform: elasticmapreduce:ModifyInstanceGroups on resource: <cluster ARN> with an explicit deny in an identity-based policy").
2. emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-tag-deny [mismatch]: identical 200 with an empty body where the tag-conditioned Deny must produce the same AccessDeniedException.

The request ids and dates in the captured ResponseMetadata are per-run values and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and replay these behavioral checks; both must pass before this issue is closed:
1. emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-arn-deny — launch an emr-6.15.0 cluster with a TASK group of 1 node; create a role whose inline policy Allows elasticmapreduce:ModifyInstanceGroups and explicitly Denies it on the cluster's ARN; assume it; confirm ListInstanceGroups(ClusterId) succeeds; then call ModifyInstanceGroups(ClusterId=<cluster>, InstanceGroups=[{InstanceGroupId: <task>, InstanceCount: 0}]) and assert AccessDeniedException with the explicit-deny message and that the TASK group still requests 1 node. Then assert the group-id-only call applies, and that the ClusterId call is allowed once the Deny is dropped.
2. emr__iam.modify-instance-groups-by-group-id-bypasses-cluster-tag-deny — same, with the Deny conditioned on the cluster's resource tag; assert the same refusal, then that removing the tag re-allows the ClusterId-scoped call.

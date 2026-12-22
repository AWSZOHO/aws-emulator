Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.list-access-entries-max-results-bounds-rejected eks.list-access-policies-page-size-out-of-range-rejected eks.list-associated-access-policies-max-results-out-of-range-rejected eks.list-pod-identity-associations-unissued-next-token-rejected eks.list-pod-identity-associations-max-results-outside-range-rejected eks.update-access-entry-repeated-token-restamps-the-entry eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.list-access-entries-max-results-bounds-rejected|run#22|AssertionError|assert got == ("InvalidParameterException", _BOUNDS_MESSAGE), (
Issue-Key: eks.list-access-policies-page-size-out-of-range-rejected|run#17|AssertionError|assert got == ("InvalidParameterException", _RANGE_MESSAGE), (
Issue-Key: eks.list-associated-access-policies-max-results-out-of-range-rejected|run#24|AssertionError|assert message == "maxResults must be a number between 1 and 100.", (
Issue-Key: eks.list-pod-identity-associations-unissued-next-token-rejected|run#11|AssertionError|assert refused == ("InvalidParameterException", "The nextToken is not valid or expired"), (
Issue-Key: eks.list-pod-identity-associations-max-results-outside-range-rejected|_cluster#7|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Key: eks.update-access-entry-repeated-token-restamps-the-entry|_cluster#6|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 416aeee9c2d579319757d5262cc5b931365ecf91

# eks: 4 net-new causes — maxResults and nextToken refusal sentences are emulator-worded, and the cluster-activation prefix consumes a polling client's whole session on three more flows

> _Note: this issue was identified against the code base at commit `416aeee9c2d579319757d5262cc5b931365ecf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
FOUR net-new root causes in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend). None of the seven failing checks below is marked "ALREADY FILED" or "OWNED by" in the suite report, so none of them carries its replay key on an open issue; the similar open issues are named per cause.

=== Cause 1 of 4: every paginated EKS read refuses an out-of-range maxResults with one shared emulator-authored sentence ===
Failing checks: eks.list-access-entries-max-results-bounds-rejected, eks.list-access-policies-page-size-out-of-range-rejected, eks.list-associated-access-policies-max-results-out-of-range-rejected.

AWS:      Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): ListAccessEntries.maxResults -> ListAccessEntriesRequestMaxResults @range {min 1, max 100}, httpQuery maxResults, modeled error InvalidParameterException (httpError 400); ListAccessPolicies.maxResults -> ListAccessPoliciesRequestMaxResults @range {min 1, max 100}; ListAssociatedAccessPolicies.maxResults -> ListAssociatedAccessPoliciesRequestMaxResults @range {min 1, max 100}. For the access-entry family the recorded refusal is HTTP 400 InvalidParameterException with the message 'maxResults must be a number between 1 and 100.' — the whole sentence is FIXED TEXT, terminal period included; its only variable parts are the two bounds, which are the member's modeled @range min and max (1 and 100 here). Nothing in the sentence comes from the request.
Emulator: HTTP 400 InvalidParameterException with 'maxResults needs to be between 1 and 100' for all three operations — different verb phrase ('needs to be' where AWS says 'must be a number'), and no terminal period. The status and the error code are correct; only the message body diverges, and it is identical across operations, which is the signature of one shared validator emitting one hard-coded sentence.
Why:      InvalidParameterException is the shape EKS states nearly every bad parameter with, so on these operations the message text is the ONLY content that distinguishes a page-size refusal from any other refusal. A client or SDK wrapper that recognises the paging-bound refusal by AWS's sentence (in order to clamp its page size and retry) does not match the emulator's text, and surfaces an unrecognised error to its caller instead of retrying.
Fix:      the shared maxResults range validation used by the EKS list handlers must carry each operation's AWS wording rather than one hard-coded sentence.
Related open issue (does NOT cover these checks — it is wire-corpus and carries no behavioral replay key, and it omits ListAssociatedAccessPolicies entirely): 20261217T083332Z-eks-maxresults-range-refusals-use-one-generic-sentence.md.
Traces:   eks.list-access-entries-max-results-bounds-rejected, eks.list-access-policies-page-size-out-of-range-rejected, eks.list-associated-access-policies-max-results-out-of-range-rejected.

=== Cause 2 of 4: ListPodIdentityAssociations refuses an unissued nextToken with the wrong sentence ===
Failing check: eks.list-pod-identity-associations-unissued-next-token-rejected.

AWS:      Smithy: ListPodIdentityAssociations (GET /clusters/{clusterName}/pod-identity-associations) takes nextToken as a String httpQuery and models InvalidParameterException (httpError 400). A nextToken the service never minted is refused with HTTP 400 InvalidParameterException and the message 'The nextToken is not valid or expired' — recorded behavior for the message text; the sentence is entirely FIXED TEXT, it opens with the article 'The' and carries NO terminal period, and no part of it is taken from the request (the offending token is not echoed).
Emulator: HTTP 400 InvalidParameterException with 'nextToken is not valid or expired.' — the leading 'The ' is dropped and a terminal period is added. Status and code match; only the sentence diverges.
Why:      a paginating client that treats this exact sentence as 'restart the walk from the beginning' (as opposed to a genuine parameter error it must not retry) does not recognise the emulator's variant, so a resumed listing fails hard instead of restarting.
Fix:      the ListPodIdentityAssociations handler's nextToken validation (or the shared cursor-refusal helper it calls) must emit AWS's sentence verbatim.
Traces:   eks.list-pod-identity-associations-unissued-next-token-rejected.

=== Cause 3 of 4: the cluster-activation prefix consumes a polling client's whole session, so two more EKS flows reach no verdict ===
Failing checks: eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry.

AWS:      Smithy: CreateCluster returns a Cluster in status CREATING and the control plane walks to ACTIVE on its own, observable through DescribeCluster (GET /clusters/{name}, 200) with no further prompting; CreateCluster refuses a roleArn it cannot assume with InvalidParameterException (httpError 400), but it stops refusing once the role exists. AWS clusters are slow in absolute terms — that is why a client polls — but the activation stage settles, and it does not consume the budget a client reserved for the rest of its flow. Downstream, CreateAccessEntry/UpdateAccessEntry and CreatePodIdentityAssociation/ListPodIdentityAssociations are all reachable in the same session.
Emulator: both checks die in their cluster-activation prefix, never issuing a single call of the behavior they grade. eks.update-access-entry-repeated-token-restamps-the-entry: 'AssertionError: cluster sim2real-eks-aeit-<id> still \'CREATING\' when its wait ran out' (the cluster name and id are that run's values, not part of the requirement). eks.list-pod-identity-associations-max-results-outside-range-rejected: 'AssertionError: cluster sim2real-eks-lpmr-<id> still \'CREATING\' when its wait ran out'. Both checks compute that wait as max(0.0, min(1500.0, ctx.time_left() - 60.0)), so a wait that is already exhausted at its FIRST poll means under 60 s of the client's session remained by the time the cluster had been created — the prefix (create two IAM roles, attach AmazonEKSClusterPolicy, read the network, CreateCluster inside a retry loop that absorbs InvalidParameterException for up to 10 attempts at up to 20 s a pause, then poll DescribeCluster) had already burned it. Hypothesis (the replay reports the exhausted budget, not which call held it): the emulator keeps answering CreateCluster with InvalidParameterException for tens of seconds after the cluster role already exists, so the retry loop sleeps out the session; the crate's own CLUSTER_ACTIVATION_DELAY (services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs) is 500 ms, so the ACTIVE move itself is not the holder.
Why:      every EKS flow is gated by this same prefix, so a client that creates a cluster and then exercises access entries or pod identity associations never reaches the second half of its own work. Concretely unverified here: that a repeated UpdateAccessEntry with the SAME clientRequestToken is applied again (answering a later modifiedAt while keeping createdAt and the groups) rather than being swallowed as a duplicate, and that ListPodIdentityAssociations bounds its page size on both sides.
Fix:      the eks crate's cluster-creation path — CreateCluster must stop answering InvalidParameterException once the named role exists, so the activation prefix is terminal on a prompt poll instead of consuming the client's session.
Related open issues of the same family (neither carries these checks' replay keys): 20261214T192412Z-eks-the-certificate-authority-lifecycle-after-the-in--r2.md and 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md.
Traces:   eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry.

=== Cause 4 of 4: the add-on configurationValues -> in-cluster workload flow reaches no verdict ===
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

AWS:      Smithy: CreateAddon/UpdateAddon accept configurationValues (a JSON/YAML document validated against the add-on's DescribeAddonConfiguration schema) and the values are applied to the add-on's workload inside the cluster, so a client that installs an add-on with configurationValues and then reads the workload through the cluster's published API server endpoint observes those values. DescribeAddon reports the stored configurationValues; the add-on leaves CREATING for a terminal AddonStatus on its own.
Emulator: the check is killed at its 60 s budget with nothing graded — 'the check timed out: its process outlived its 60s budget and was killed' — so no assertion about the served workload is ever reached. The check drives the control plane and then talks TLS to the cluster endpoint; the emulator gives it no terminal state in time.
Why:      a client cannot confirm that the configuration it installed an add-on with actually reached the add-on, which is the entire point of configurationValues; the add-on data-plane consequence is unobservable.
Fix:      the eks crate's add-on install settlement and the served cluster data plane, so an add-on installed with configurationValues settles and its workload is readable promptly rather than outliving a client's session.
Related open issues of the same family (neither carries this check's replay key): 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (cause: add-on -> in-cluster consequence) and 20261209T003343Z-eks-catalog-reads-omit-and-mis-render-published.md.
Traces:   eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%); service eks 323/359 with 36 failures, of which these seven are the only ones the report marks neither "ALREADY FILED" nor "OWNED by".

Cause 1 — maxResults sentence (status 400 and code InvalidParameterException match in all three; only $.message diverges):
[mismatch] eks.list-access-entries-max-results-bounds-rejected
  AssertionError: maxResults=101 answered ('InvalidParameterException', 'maxResults needs to be between 1 and 100'), expected ('InvalidParameterException', 'maxResults must be a number between 1 and 100.')
[mismatch] eks.list-access-policies-page-size-out-of-range-rejected
  AssertionError: maxResults 0 answered ('InvalidParameterException', 'maxResults needs to be between 1 and 100'), expected InvalidParameterException 'maxResults must be a number between 1 and 100.'
[mismatch] eks.list-associated-access-policies-max-results-out-of-range-rejected
  AssertionError: maxResults=0: message 'maxResults needs to be between 1 and 100'
  (expected 'maxResults must be a number between 1 and 100.')
Fixed text vs values: the whole sentence 'maxResults must be a number between 1 and 100.' is fixed, EXCEPT the two bounds, which come from the member's modeled @range (min 1, max 100 for all three operations). The rejected value (0 or 101) is a per-run request value and is NOT part of AWS's sentence.

Cause 2 — nextToken sentence:
[mismatch] eks.list-pod-identity-associations-unissued-next-token-rejected
  AssertionError: an unissued nextToken was answered with ('InvalidParameterException', 'nextToken is not valid or expired.')
  Expected: ('InvalidParameterException', 'The nextToken is not valid or expired')
Fixed text vs values: the entire sentence is fixed text; the token from the request is not echoed by either side.

Cause 3 — cluster-activation prefix:
[mismatch] eks.list-pod-identity-associations-max-results-outside-range-rejected
  File "check_eks_list_pod_identity_associations_max_results_outside_range_rejected.py", line 147, in _cluster
    assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
  AssertionError: cluster sim2real-eks-lpmr-0b517bcc6b0b still 'CREATING' when its wait ran out
[mismatch] eks.update-access-entry-repeated-token-restamps-the-entry
  File "check_eks_update_access_entry_repeated_token_restamps_the_entry.py", line 137, in _cluster
    assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
  AssertionError: cluster sim2real-eks-aeit-cf947509a8a2 still 'CREATING' when its wait ran out
Both checks' _cluster() helper computes deadline = now + max(0.0, min(1500.0, ctx.time_left() - 60.0)); an exhausted wait at the first poll therefore means ctx.time_left() <= 60.0 by the time CreateCluster returned. The checks intend a 1500 s wait, i.e. they are not impatient. The cluster names/ids above are that run's values. The crate's CLUSTER_ACTIVATION_DELAY is 500 ms, so the CREATING -> ACTIVE move itself is prompt; what consumes the session is the prefix in front of it, whose only sleeping element is the CreateCluster retry loop absorbing InvalidParameterException (10 attempts, pauses doubling to 20 s).

Cause 4 — add-on data-plane flow:
[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed
Nothing in the add-on configurationValues -> workload assertion was graded.

Model grounding (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): ListAccessEntries/ListAccessPolicies/ListAssociatedAccessPolicies/ListPodIdentityAssociations each bind maxResults with @range {min: 1, max: 100} and nextToken as a String httpQuery; InvalidParameterException is httpError 400 and models an optional 'message' member.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 eks client (plus iam/ec2 for fixtures) at it.

Cause 1:
1. GET /clusters/<cluster>/access-entries?maxResults=101 (botocore Config(parameter_validation=False) so the SDK forwards it) -> 400 InvalidParameterException; read $.message. AWS: 'maxResults must be a number between 1 and 100.'; emulator: 'maxResults needs to be between 1 and 100'.
2. GET /access-policies?maxResults=0 -> same divergence.
3. GET /clusters/<cluster>/access-entries/<principalArn>/access-policies?maxResults=0 -> same divergence.
Replay eks.list-access-entries-max-results-bounds-rejected, eks.list-access-policies-page-size-out-of-range-rejected, eks.list-associated-access-policies-max-results-out-of-range-rejected.

Cause 2:
4. GET /clusters/<cluster>/pod-identity-associations?namespace=<ns>&nextToken=<a uuid the service never minted> -> 400 InvalidParameterException; read $.message. AWS: 'The nextToken is not valid or expired'; emulator: 'nextToken is not valid or expired.'
Replay eks.list-pod-identity-associations-unissued-next-token-rejected.

Cause 3:
5. iam.create_role with an eks.amazonaws.com trust policy, attach AmazonEKSClusterPolicy, then immediately eks.create_cluster(name=<new>, roleArn=<that role>, resourcesVpcConfig={'subnetIds': [two AZ-distinct subnets], 'endpointPublicAccess': True}, accessConfig={'authenticationMode': 'API', 'bootstrapClusterCreatorAdminPermissions': False}) retrying ONLY InvalidParameterException. Measure how long CreateCluster keeps answering InvalidParameterException for a role that already exists, and how much wall clock the create-plus-poll-to-ACTIVE prefix consumes.
6. Then poll eks.describe_cluster until 'ACTIVE' and continue with eks.create_access_entry / eks.update_access_entry (same clientRequestToken twice) or eks.create_pod_identity_association / eks.list_pod_identity_associations(maxResults=0|101) — against the emulator the client never reaches step 6.
Replay eks.list-pod-identity-associations-max-results-outside-range-rejected and eks.update-access-entry-repeated-token-restamps-the-entry.

Cause 4:
7. Create a cluster as above, eks.create_addon(clusterName=..., addonName=..., configurationValues=<a document the add-on's DescribeAddonConfiguration schema accepts>), wait for the add-on to leave CREATING, then read the add-on's workload through the cluster's published API server endpoint and confirm the configured values are in force.
Replay eks.addon-configuration-values-reach-the-in-cluster-workload.

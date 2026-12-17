Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__eks.eks-compute-environment-caller-without-describe-cluster-denied batch__eks.eks-compute-environment-deprecated-kubernetes-version-rejected batch__eks.eks-compute-environment-unsupported-kubernetes-version-rejected batch__eks.unsupported-image-kubernetes-version-rejected batch__eks.api-mode-cluster-refuses-disabled-access-entry batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected batch__eks.compute-environment-access-entry-enabled-provisions-and-disabled-removes-cluster-entry batch__eks.submit-job-eks-properties-override-merges-into-job-definition
Issue-Key: batch__eks.eks-compute-environment-caller-without-describe-cluster-denied|_attempt#17|AssertionError|raise AssertionError(f"CreateComputeEnvironment for an absent cluster was accepted: {out!r}")
Issue-Key: batch__eks.eks-compute-environment-deprecated-kubernetes-version-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected CreateComputeEnvironment to be refused, it returned {result!r}")
Issue-Key: batch__eks.eks-compute-environment-unsupported-kubernetes-version-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected CreateComputeEnvironment to be refused, it returned {result!r}")
Issue-Key: batch__eks.unsupported-image-kubernetes-version-rejected|_refusal#17|AssertionError|raise AssertionError(f"the request was accepted, answering {resp!r}")
Issue-Key: batch__eks.api-mode-cluster-refuses-disabled-access-entry|_refusal#16|AssertionError|raise AssertionError(f"the request was accepted, answering {resp!r}")
Issue-Key: batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, the call answered {got!r}")
Issue-Key: batch__eks.compute-environment-access-entry-enabled-provisions-and-disabled-removes-cluster-entry|_until#22|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: batch|SubmitJob|NotImplemented
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# batch__eks: CreateComputeEnvironment validates nothing about its eksConfiguration (absent cluster, unsupported/deprecated Kubernetes version, accessEntry vs authentication mode all accepted), the access entry never provisions, and SubmitJob with eksPropertiesOverride is unimplemented (5 causes)

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
FIVE net-new root causes in the AWS Batch emulator's EKS integration. Four of them share one shape: CreateComputeEnvironment stores whatever eksConfiguration it is handed and answers 200 without ever resolving or checking the referenced EKS cluster; the fifth is an unimplemented SubmitJob path.

Cause 1 of 5: CreateComputeEnvironment accepts an eksConfiguration whose eksClusterArn names a cluster that does not exist (or that the caller cannot DescribeCluster).
AWS:      recorded behavior only (Smithy com.amazonaws.batch: CreateComputeEnvironment -> errors ClientException (httpError 400) and ServerException; eksConfiguration = {eksClusterArn, kubernetesNamespace}). Batch resolves the named cluster through EKS DescribeCluster using the caller's identity BEFORE creating the environment, and refuses the create with a 400 ClientException whose message names the unresolvable cluster. The fixed text is the ClientException sentence Batch uses for an EKS cluster it cannot read; the variable part is the cluster ARN taken from the request.
Emulator: HTTP 200 with a computeEnvironmentName/computeEnvironmentArn for a cluster that is simply not there ("CreateComputeEnvironment for an absent cluster was accepted").
Why:      a client gets a VALID-looking compute environment bound to nothing, and discovers the mistake only when jobs never place. The typo/permission class of error that AWS catches at create time becomes a silent, permanently broken environment.
Failing check: batch__eks.eks-compute-environment-caller-without-describe-cluster-denied.

Cause 2 of 5: CreateComputeEnvironment accepts an EKS cluster whose Kubernetes version Batch does not support, and one whose version is deprecated.
AWS:      recorded behavior only. Batch supports a bounded window of EKS Kubernetes versions; CreateComputeEnvironment against a cluster outside that window is refused with a 400 ClientException whose message names the cluster's Kubernetes version and the versions Batch supports. The same applies to the image/Kubernetes-version pairing an EKS compute environment is created with. Fixed text = Batch's unsupported-version sentence; variable parts = the cluster's version string (and, for the image case, the image/AMI identifier) taken from the referenced cluster and the request.
Emulator: all three variants answer HTTP 200 and create the environment ("expected CreateComputeEnvironment to be refused, it returned {... 'computeEnvironmentArn': ...}").
Why:      Batch's version guard is the only thing that stops a customer from binding a compute environment to a control plane whose node bootstrap Batch cannot drive. Accepting it moves the failure from a 400 at create time to unplaceable jobs with no diagnostic.
Failing checks: batch__eks.eks-compute-environment-unsupported-kubernetes-version-rejected, batch__eks.eks-compute-environment-deprecated-kubernetes-version-rejected, batch__eks.unsupported-image-kubernetes-version-rejected.

Cause 3 of 5: eksConfiguration.accessEntry with desiredState DISABLED is accepted on a cluster whose authenticationMode is API.
AWS:      recorded behavior only. On an EKS cluster in authenticationMode API (no aws-auth ConfigMap path available), Batch MUST manage the access entry, so an eksConfiguration that asks for accessEntry.desiredState DISABLED is refused with a 400 ClientException naming the cluster and its authentication mode. Fixed text = Batch's sentence for a disabled access entry on an API-mode cluster; variable parts = the cluster name/ARN and the authentication mode read from EKS.
Emulator: HTTP 200, environment created ("the request was accepted, answering {...}" / "expected a refusal, the call answered {...}").
Why:      a client is allowed to build the one configuration that cannot work, and Batch's own precondition (that it can grant itself cluster access) is silently dropped.
Failing checks: batch__eks.api-mode-cluster-refuses-disabled-access-entry, batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected.

Cause 4 of 5: with accessEntry desiredState ENABLED, the compute environment's access entry never reports a status and never becomes ACTIVE.
AWS:      recorded behavior only. DescribeComputeEnvironments on an EKS compute environment created with eksConfiguration.accessEntry {desiredState: ENABLED} reports eksConfiguration.accessEntry with a STATUS that settles to ACTIVE once Batch has created the corresponding EKS access entry for its service principal in the cluster; flipping desiredState to DISABLED removes that cluster access entry again.
Emulator: DescribeComputeEnvironments returns eksConfiguration.accessEntry == {'desiredState': 'ENABLED'} with NO status member at all, for the whole wait ("timed out waiting for accessEntry.status ACTIVE"), so neither the provisioning of the EKS access entry nor its removal on DISABLED is ever observable.
Why:      the access entry status is the only signal a client has that Batch actually obtained cluster access; without it the ENABLED->provisioned->DISABLED->removed lifecycle cannot be driven or asserted.
Failing check: batch__eks.compute-environment-access-entry-enabled-provisions-and-disabled-removes-cluster-entry.

Cause 5 of 5: SubmitJob with eksPropertiesOverride (or ecsPropertiesOverride) is a scaffold stub.
AWS:      Smithy com.amazonaws.batch: SubmitJob input carries eksPropertiesOverride (EksPropertiesOverride) and ecsPropertiesOverride; the overrides are MERGED over the registered job definition's eksProperties and the merged result is what DescribeJobs reports for the submitted job. SubmitJob models ClientException/ServerException only — NotImplemented is not a modelled error for it.
Emulator: botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SubmitJob operation: "operation SubmitJob with ecsPropertiesOverride or eksPropertiesOverride is scaffolded but not implemented in this emulator". The suite report marks this failure neither "ALREADY FILED" nor "OWNED by", so it is filed here.
Why:      every per-submission container override (image, command, resources, env) for an EKS job goes through eksPropertiesOverride; with it unimplemented a client cannot submit a parameterised EKS job at all, and receives an error code that is not in the operation's error set, so SDK retry/handling logic cannot classify it.
Fix:      the Batch crate's CreateComputeEnvironment handler and its eksConfiguration validation (resolve eksClusterArn through EKS and refuse an unresolvable cluster, enforce the supported Kubernetes-version window, and reject accessEntry desiredState DISABLED on an API-mode cluster), the compute-environment state slice that must own and settle the accessEntry status, and the SubmitJob handler's override-merge path.
Traces:   the eight failing checks listed in trace_ids.

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; batch__eks 0/10 (0%). Nine of those ten failures are clustered here as five causes; the tenth (batch__eks.config-map-cluster-records-access-entry-state-and-applies-it-after-mode-change) failed inside the runner's own urllib TLS verification ("[SSL: CERTIFICATE_VERIFY_FAILED] self-signed certificate in certificate chain") and is not filed.

Cause 1 — [mismatch] eks-compute-environment-caller-without-describe-cluster-denied, line 143:
  AssertionError: CreateComputeEnvironment for an absent cluster was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'computeEnvironmentName': 'sim2real-xsvc-caller-...', 'computeEnvironmentArn': 'arn:aws:batch:us-west-2:...:compute-environment/sim2real-xsvc-caller-...'}
  Expected (AWS): HTTP 400, code ClientException, message naming the eksClusterArn Batch could not read. Actual: HTTP 200, environment created.

Cause 2 — [mismatch] eks-compute-environment-unsupported-kubernetes-version-rejected (line 77) and eks-compute-environment-deprecated-kubernetes-version-rejected (line 77):
  AssertionError: expected CreateComputeEnvironment to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'computeEnvironmentArn': ...}
  [mismatch] unsupported-image-kubernetes-version-rejected (line 364): AssertionError: the request was accepted, answering {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected (AWS): HTTP 400 ClientException naming the unsupported/deprecated Kubernetes version. Actual: HTTP 200 for all three.

Cause 3 — [mismatch] api-mode-cluster-refuses-disabled-access-entry (line 334) and compute-environment-access-entry-disabled-on-api-mode-cluster-rejected (line 246):
  AssertionError: the request was accepted, answering {...HTTPStatusCode 200...} / expected a refusal, the call answered {...HTTPStatusCode 200...}
  Expected (AWS): HTTP 400 ClientException for accessEntry.desiredState DISABLED on an authenticationMode=API cluster. Actual: HTTP 200.

Cause 4 — [mismatch] compute-environment-access-entry-enabled-provisions-and-disabled-removes-cluster-entry (line 257):
  AssertionError: timed out waiting for accessEntry.status ACTIVE; last read {... 'eksConfiguration': {'eksClusterArn': 'arn:aws:eks:...:cluster/sim2real-xsvc-eks-...', 'kubernetesNamespace': 'sim2real-batch', 'accessEntry': {'desiredState': 'ENABLED'}}, 'status': 'VALID' ...}
  Expected (AWS): eksConfiguration.accessEntry carries a status that settles to ACTIVE. Actual: the accessEntry object contains desiredState only — no status member ever appears.

Cause 5 — [error] submit-job-eks-properties-override-merges-into-job-definition:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SubmitJob operation: operation SubmitJob with ecsPropertiesOverride or eksPropertiesOverride is scaffolded but not implemented in this emulator
  Expected (AWS): 200, with the override merged over the job definition's eksProperties and visible through DescribeJobs. NotImplemented is not in SubmitJob's modelled error set.

## Steps to Reproduce
Boot the emulator and point boto3 batch, eks, ec2 and iam clients at it.
1. Fixtures: VPC + two subnets in two AZs, a security group, an instance profile, an EKS cluster role; create an EKS cluster and wait for ACTIVE.
2. Cause 1: batch.create_compute_environment(type='MANAGED', computeEnvironmentName=<new>, eksConfiguration={'eksClusterArn': 'arn:aws:eks:<region>:<account>:cluster/does-not-exist', 'kubernetesNamespace': 'sim2real-batch'}, computeResources={...}) -> expect 400 ClientException naming the cluster ARN; observed 200.
3. Cause 2: create an EKS cluster at a Kubernetes version outside Batch's supported window (and, separately, a deprecated one), then create_compute_environment against it -> expect 400 ClientException naming that version; observed 200. Same for the unsupported image/Kubernetes-version pairing.
4. Cause 3: with a cluster whose accessConfig.authenticationMode == 'API', create_compute_environment(eksConfiguration={..., 'accessEntry': {'desiredState': 'DISABLED'}}) -> expect 400 ClientException; observed 200.
5. Cause 4: create_compute_environment(eksConfiguration={..., 'accessEntry': {'desiredState': 'ENABLED'}}) and poll batch.describe_compute_environments -> expect eksConfiguration.accessEntry.status to settle to 'ACTIVE' and the matching EKS access entry to appear via eks.list_access_entries; then update_compute_environment to desiredState 'DISABLED' and expect the cluster access entry to be removed. Observed: accessEntry never gains a status member.
6. Cause 5: register an EKS job definition with eksProperties, then batch.submit_job(..., eksPropertiesOverride={'podProperties': {'containers': [{'name': ..., 'image': ..., 'command': [...]}]}}) -> expect 200 and DescribeJobs showing the merged properties; observed NotImplemented.
Replay the eight checks in trace_ids to confirm.

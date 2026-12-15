Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.ekscc-list-access-entries-on-config-map-cluster-rejected eks.hpa-min-replicas-above-max-replicas-rejected eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.ekscc-list-access-entries-on-config-map-cluster-rejected|run#16|AssertionError|assert entries == [caller], (
Issue-Key: eks.hpa-min-replicas-above-max-replicas-rejected|_wait_for#9|Timeout|val = fn()
Issue-Key: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops|_wait_for#8|Timeout|val = fn()
Issue-Key: eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling|_run#14|Timeout|return subprocess.run(
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: b230cfcb6bd1d368fcbb1191647ef6b89151dee5

# eks: 2 net-new root causes — the API_AND_CONFIG_MAP bootstrap grant lists an extra service-linked-role access entry, and the served cluster data plane stands up no HorizontalPodAutoscaler/metrics pipeline

> _Note: this issue was identified against the code base at commit `b230cfcb6bd1d368fcbb1191647ef6b89151dee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
Two net-new root causes in the eks emulator, both reproduced by behavioral checks that no open issue owns. The open issue 20261209T063944Z-eks-2-net-new-root-causes-in-the-29716c.md covers two other kubectl native-client flows (an applied Deployment/Service and an in-pod served body) and does NOT cover the autoscaling resources below; no open issue mentions access-entry bootstrap contents.

Cause 1 of 2: CreateCluster with accessConfig.authenticationMode=API_AND_CONFIG_MAP seeds TWO bootstrap access entries instead of the single one for the creating principal.
AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models ListAccessEntries as GET /clusters/{clusterName}/access-entries -> 200 {accessEntries: StringList, nextToken}. Recorded behavior: when a cluster is created with authenticationMode API_AND_CONFIG_MAP (or API), EKS bootstraps exactly ONE access entry — the principal ARN that called CreateCluster, carrying the cluster-admin bootstrap grant — so ListAccessEntries on a freshly created cluster returns a one-element list whose single member is the caller's ARN as STS GetCallerIdentity reports it. EKS does not create an access entry for its own service-linked role; AWSServiceRoleForAmazonEKS reaches the cluster through the service's own path, not through a customer-visible access entry.
Emulator: ListAccessEntries on a just-created API_AND_CONFIG_MAP cluster returns two entries — the creator plus 'arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS' (account id and the caller ARN are per-environment values; the invented second element is the defect). Observed: got ['arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', 'arn:aws:iam::<account>:user/<caller>'] where exactly ['<caller ARN>'] is required.
Why: a client enumerating who can reach a new cluster sees a principal AWS never grants, so least-privilege audits, 'is the bootstrap grant the only grant' assertions, and any code that treats the single bootstrap entry as the creator's (e.g. taking accessEntries[0]) all read the wrong principal; DescribeAccessEntry/ListAssociatedAccessPolicies on that phantom ARN then succeed where AWS answers ResourceNotFoundException.
Fix: the cluster-create state seeding that materialises bootstrap access entries (the CreateCluster handler's access-entry seeding and the state it writes that ListAccessEntries projects) must seed exactly one entry, for the calling principal, and nothing for the EKS service-linked role.
Traces: eks.ekscc-list-access-entries-on-config-map-cluster-rejected (its CONFIG_MAP refusal and InvalidRequestException wording pass; only the positive control's entry list diverges).

Cause 2 of 2: the served cluster data plane answers nothing for autoscaling/v2 HorizontalPodAutoscaler or the metrics pipeline, so every HPA flow hangs and reaches no verdict.
AWS: recorded behavior only (Kubernetes data plane, not the EKS Smithy surface). An EKS cluster's API server validates a HorizontalPodAutoscaler and REFUSES one whose spec.minReplicas exceeds spec.maxReplicas with a non-zero kubectl exit whose stderr reads as a Kubernetes validation failure ('... is invalid ...') and names spec.maxReplicas as the invalid field, storing nothing under that name (a subsequent GET answers 'not found'); a valid HPA is accepted and a live controller writes status back (status.currentReplicas set, status.currentMetrics carrying a cpu averageUtilization reading, ScalingActive/condition entries), scales the target out under CPU load and back in when the load stops, and refuses to scale a target with no CPU request while reporting that through the HPA's own conditions. `kubectl top pod` reports per-pod CPU in millicores from metrics.k8s.io once the metrics-server add-on is installed.
Emulator: all three flows make no progress and are killed by the harness — 'Check timed out after 60.0s' — after the shared cluster fixture is adopted (sibling checks on the same fixture get past it and fail on assertions), i.e. the apply/GET/status-poll of horizontalpodautoscalers.v2.autoscaling and/or the metrics read never answer.
Why: a client that installs an HPA against an emulated cluster gets neither the validation refusal nor an autoscaler: an invalid manifest is not rejected with Kubernetes' wording, a valid one never acquires a status, replica counts never move with load, and `kubectl top` never yields a reading — so no autoscaling behavior can be exercised and the calls hang rather than fail, stalling the caller.
Fix: the served Kubernetes data plane of the eks crate — register and validate the autoscaling/v2 HorizontalPodAutoscaler resource (including the minReplicas>maxReplicas rejection and its field path), run a controller that writes HPA status and moves the target's replicas, and serve metrics.k8s.io behind the metrics-server add-on; a request for an unserved resource must answer, never hang.
Traces: eks.hpa-min-replicas-above-max-replicas-rejected, eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops, eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling.

## Evidence
Cause 1 — eks.ekscc-list-access-entries-on-config-map-cluster-rejected:
  assert entries == [caller]
  AssertionError: the bootstrap grant is one entry for the creating principal 'arn:aws:iam::000000000000:user/emulator'; got ['arn:aws:iam::000000000000:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', 'arn:aws:iam::000000000000:user/emulator']
  Expected: ListAccessEntries -> 200 with accessEntries == [<CreateCluster caller's ARN>] (one element).
  Actual:   200 with two elements, the extra one being the EKS service-linked role.
  (The same check's CONFIG_MAP leg passes: InvalidRequestException with "The cluster's authentication mode must be set to one of [API, API_AND_CONFIG_MAP] to perform this operation.")

Cause 2 — all three HPA checks:
  eks.hpa-min-replicas-above-max-replicas-rejected        -> Error: Check timed out after 60.0s
  eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops -> Error: Check timed out after 60.0s
  eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling -> Error: Check timed out after 60.0s
  Expected: `kubectl apply` of an HPA with minReplicas>maxReplicas exits non-zero with stderr containing 'is invalid' and 'spec.maxReplicas', a GET of that name answers 'not found', and a valid HPA acquires status.currentReplicas plus a cpu averageUtilization reading from a live controller.
  Actual:   no response at all — the flows never progress past the HPA apply/read and are killed at the harness deadline.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: CreateCluster with accessConfig={'authenticationMode':'API_AND_CONFIG_MAP'}, wait for it to be describable, then call ListAccessEntries(clusterName=<cluster>). Compare the returned accessEntries with sts:GetCallerIdentity's Arn: AWS returns exactly that one ARN; the emulator also returns arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS.
3. Cause 2: against a cluster with a Ready node, `kubectl apply` a Deployment with a 50m CPU request and then a horizontalpodautoscalers.v2.autoscaling with minReplicas=4, maxReplicas=1; observe that the apply neither succeeds nor is refused with a Kubernetes validation error. Then apply a valid HPA (min=1,max=4, 60% CPU target) and poll `kubectl get horizontalpodautoscalers.v2.autoscaling/<name> -o json` for status.currentReplicas, and `kubectl top pod` for a millicore reading: neither ever answers.
4. Replay eks.ekscc-list-access-entries-on-config-map-cluster-rejected, eks.hpa-min-replicas-above-max-replicas-rejected, eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops and eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling to confirm the fix.

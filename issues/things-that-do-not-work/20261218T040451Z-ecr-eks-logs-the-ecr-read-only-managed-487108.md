Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 2a78a6ee4b3272216e7cacb71e88ada7e802e35e

# ecr__eks__logs: the ECR-read-only managed node group never produces an observable runnable data plane, so the pull-through-cache pod scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `2a78a6ee4b3272216e7cacb71e88ada7e802e35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: an EKS managed node group created with a node role carrying AmazonEC2ContainerRegistryReadOnly never settles into a data plane that an API/kubectl observer can see as runnable, so the deploy-and-pull flow never reaches a graded assertion and the check is killed at its budget with nothing decided. Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS: EKS CreateNodegroup (Smithy: POST /clusters/{clusterName}/node-groups, output member `nodegroup` of shape Nodegroup; errors ClientException/InvalidParameterException/InvalidRequestException 400, ResourceInUseException 409, ResourceLimitExceededException 400, ServerException 500, ServiceUnavailableException 503) accepts the node group and then advances it through its lifecycle so that DescribeNodegroup (GET /clusters/{clusterName}/node-groups/{nodegroupName}, output `nodegroup`) reports a terminal status, and the cluster's Kubernetes API reports at least one node whose `Ready` condition has status `True`. Once a node is Ready, a pod whose image is a private ECR pull-through-cache repository URI (registry host taken from the account's own ECR proxyEndpoint, not a host built from the region) is pulled with the node role's ECR read-only permissions and reaches a terminal phase (`Succeeded` or `Failed`). The model states only the shapes and the lifecycle members; the observable progression itself is recorded behavior only.

Emulator: the replay never gets past this point. The check is killed at its 60s budget — reported verdict `mismatch`, detail `the check timed out: its process outlived its 60s budget and was killed` — before any of its assertions is evaluated. The check polls `kubectl get nodes` for a Ready condition (budget 420s) and then the pod phase (budget 900s); neither poll ever observes a Ready node or a terminal pod phase, so no verdict of any kind (pass or fail) is produced for the ECR pull path.

Why: a client that creates a managed node group and waits for a node to become Ready before scheduling work waits forever. Nothing it can poll — DescribeNodegroup status or the cluster's node list — ever announces a runnable node, so every workload that depends on EKS worker capacity (here, pulling an image through an ECR pull-through cache with the node role's read-only ECR grant) stalls instead of succeeding or failing cleanly.

Fix: the EKS nodegroup lifecycle in the eks service — the CreateNodegroup handler and the state that DescribeNodegroup reads must advance a created node group to its terminal status and register a worker node that the cluster's Kubernetes API surface reports with `Ready=True`, so pods scheduled onto it can reach a terminal phase.

Note: several open issues describe this same scenario timing out (20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md, 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md, 20261217T134422Z, 20261217T141759Z, 20261217T154823Z, 20261217T210727Z, 20261218T015133Z, 20261218T030255Z, 20261218T031108Z). None of them carries this check's replay key, and the suite did not mark this failure as owned or already filed, so it is filed here and those issues are named rather than assumed to cover it.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Expected: CreateNodegroup is accepted, DescribeNodegroup reaches a terminal nodegroup status, `kubectl get nodes` reports a node with condition type `Ready` and status `True` within the check's 420s poll, the test pod built on the account's ECR proxyEndpoint pull-through-cache URI reaches phase `Succeeded` within the 900s poll, and the check then grades the pull outcome.

Actual: verdict `mismatch` with detail `the check timed out: its process outlived its 60s budget and was killed`. No node ever reports Ready and no pod phase is ever observed, so none of the check's assertions executes and the ECR pull-through path is left ungraded.

## Steps to Reproduce
1. Replay the behavioral suite check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy against the emulator.
2. The check deploys a CloudFormation stack with an EKS cluster role (AmazonEKSClusterPolicy), a node role carrying AmazonEC2ContainerRegistryReadOnly, the cluster, and a managed node group, then runs `aws eks update-kubeconfig` for the cluster.
3. Poll `kubectl get nodes -o json` for any node with condition type `Ready` and status `True`.
4. Observe no node ever becomes Ready; apply the test pod whose image is `<ecr proxyEndpoint host>/<cache-prefix>/amazonlinux/amazonlinux:latest` and poll `.status.phase` — it never reaches `Succeeded` or `Failed`, and the check is killed at its 60s budget with no verdict.

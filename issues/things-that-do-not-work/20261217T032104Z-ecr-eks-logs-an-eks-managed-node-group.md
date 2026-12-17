Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ecr__eks__logs: an EKS managed node group created with the ECR read-only policy never settles, so the nodegroup scenario is killed at its budget

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup / DescribeNodegroup

## Description
Cause 1 of 1: a managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never reaches an observable terminal state.
AWS: recorded behavior only — CreateNodegroup followed by DescribeNodegroup moves the node group through CREATING to ACTIVE (or to a reported failure) and the nodes it registers become visible; the check polls that transition.
Emulator: nothing settles — the check's process outlived its 60s budget and was killed with no verdict, so no terminal nodegroup status (and no failure reason) is ever reported.
Why: a client that waits on the nodegroup-active waiter, or on DescribeNodegroup status, waits forever; a cluster bring-up script cannot proceed and cannot distinguish a slow create from a broken one, because no failure is reported either.
Fix: the eks nodegroup lifecycle in the eks handler/state — CreateNodegroup must drive the node group to a terminal status.
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy

Note: the open issue 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md carries the control-plane-logging causes for this service and owns other checks; it does not carry this nodegroup check's replay key.

## Evidence
ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: DescribeNodegroup reports a terminal status (ACTIVE, or a failure with a reason) for the created node group.
  Actual: the status never leaves its non-terminal value; the check reaches no verdict.

## Steps to Reproduce
1. Create an EKS cluster and a node role with AmazonEKSWorkerNodePolicy + AmazonEC2ContainerRegistryReadOnly.
2. CreateNodegroup for the cluster with that role and poll DescribeNodegroup — the status never reaches a terminal value inside the budget.

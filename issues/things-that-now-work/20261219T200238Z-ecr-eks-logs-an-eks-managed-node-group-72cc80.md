Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da

# ecr__eks__logs: an EKS managed node group created with AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through-cache pod scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup / DescribeNodegroup

## Description
Cause 1 of 1: a CloudFormation-deployed EKS cluster plus managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never reaches a state in which a pod can be scheduled and run to completion, so the check spends its whole budget waiting and is killed before it can assert anything.
  AWS: recorded behavior only — the scenario's tool prerequisites (kubectl, aws) are present (the check calls require_tools and would have errored, not timed out, had they been missing), and in AWS a managed node group reaches ACTIVE with a registered, Ready worker node, after which a pod pulling from a private ECR pull-through-cache repository runs to a terminal phase. The check asserts that end state; it never got to assert it.
  Emulator: the check is killed at its 60s budget ('the check timed out: its process outlived its 60s budget and was killed') with no assertion reached — the node group / node-registration path never produces the observable runnable data plane the scenario polls for.
  Why: a client cannot provision worker capacity with EKS at all on this emulator: nothing it polls (nodegroup status, node registration, pod phase) ever advances, so any automation that waits for a node group before scheduling work hangs instead of completing or failing.
  Fix: the EKS node-group lifecycle (CreateNodegroup → DescribeNodegroup status progression) and whatever stands up the node/pod observability the scenario reads; the EKS handler's nodegroup state machine is where the stall lives.
  Note: several open issues report this same stall for this same check — the most recent is 20261219T153134Z-ecr-eks-logs-an-eks-managed-node-group-416626.md (see also 20261219T131735Z-, 20261219T120003Z-, 20261219T112948Z-, 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md). None of them carried this check's replay key, so this failure arrived unowned and is filed here with them named; a fixer should treat them as the same root cause and close them together.
  Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy, verdict [mismatch].
Actual (emulator): 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check body was reached, so no EKS/ECR response was ever compared.
Expected (AWS): the deploy completes, the managed node group becomes ACTIVE with a registered Ready node, and a pod that pulls its image from the private ECR pull-through-cache repository reaches a terminal (completed) phase, letting the check assert the pull succeeded under AmazonEC2ContainerRegistryReadOnly.
The other ecr__eks__logs checks in this run fail on separately-owned causes (control-plane log groups, Fargate pod-execution-role delivery), so the stall is specific to the managed-node-group data plane.

## Steps to Reproduce
1. Deploy the check's CloudFormation template: an EKS cluster, a cluster role, a node role carrying AmazonEC2ContainerRegistryReadOnly, and an AWS::EKS::Nodegroup over the default VPC subnets.
2. Poll DescribeNodegroup for status and, via kubectl, poll for a registered Ready node.
3. Create an ECR pull-through-cache rule and a pod that pulls its image through it.
4. Poll the pod for a terminal phase.
5. Observe that step 2 never advances to a runnable data plane and the whole 60s client-sized budget is consumed with no verdict.

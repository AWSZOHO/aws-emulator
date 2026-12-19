Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2__eks: CreateCluster in auto mode naming a nonexistent node role never settles — the refusal flow reaches no verdict

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS auto-mode CreateCluster refusal path for an unknown node role never reaches a terminal state.
AWS: recorded behavior only. CreateCluster with auto mode (compute config) naming a node role ARN that resolves to no IAM role is refused promptly — the call returns an error rather than entering a long-running creation — and the check reaches that verdict well inside its budget.
Emulator: the check's process outlives its 60 s budget and is killed with no verdict at all ("the check timed out: its process outlived its 60s budget and was killed"), so the request is neither refused nor driven to a terminal cluster state.
Why: a client that passes a wrong or deleted node role gets no refusal and no cluster; it blocks on a call AWS answers immediately, and cannot tell a bad role from an unresponsive control plane.
Fix: the CreateCluster handler's compute-config node-role validation — the unknown-role case must be refused at request time instead of leaving the create outstanding.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected

## Evidence
Expected: CreateCluster with an auto-mode node role ARN naming no IAM role is refused, and the check reaches that verdict inside its budget.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no refusal and no cluster state were ever observed.

## Steps to Reproduce
1. Create a VPC with two subnets in different Availability Zones and an EKS cluster role.
2. Call CreateCluster with an auto-mode compute configuration whose node role ARN names an IAM role that does not exist.
3. Observe that the call neither refuses nor settles, and the check is killed at 60 s.

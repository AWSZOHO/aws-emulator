Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# eks: an add-on's configurationValues never reach an in-cluster workload — the CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon flow reaches no verdict and is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1: the flow that installs the metrics-server add-on with configurationValues, then proves the replica count it names becomes the kube-system Deployment's spec.replicas, that UpdateAddon MOVES it, and that DeleteAddon(preserve=false) removes the Deployment, never reaches any verdict — the check process outlives the suite's 60 s budget and is killed. The suite report lists this check under '### eks' and marks it neither ALREADY FILED nor OWNED, so no open issue's replay key carries it.

Relation to what is already filed: several still-open issues describe this same scenario (20261205T033635Z-eks-5-net-new-root-causes-no-multi.md, 20261218T015133Z-eks-2-net-new-causes-the-add-on.md, 20261218T031108Z-eks-an-add-on-s-configurationvalues-never-reach.md, 20261218T112734Z-eks-3-net-new-causes-the-sts-assumerole.md, 20261218T200704Z-eks-an-add-on-s-configurationvalues-never-reach-216f9e.md and 20261219T085916Z-eks-2-causes-the-add-on-configurationvalues-in.md, which owns the sibling HPA check only). None of them carries this replay's key — a killed check emits none — so the report does not mark this check owned and it is filed here rather than left unrun; a fixer should close it together with those. Not a REOPENS: nothing is refused here that a fixed issue claimed to fix; the flow never answers at all.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models CreateAddon as POST /clusters/{clusterName}/addons (members addonName, addonVersion, configurationValues, resolveConflicts, tags), UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update (configurationValues, resolveConflicts), DescribeAddon as GET /clusters/{clusterName}/addons/{addonName} answering addon.status, and DeleteAddon as DELETE /clusters/{clusterName}/addons/{addonName} with the boolean query parameter preserve (default false); every one of them models ResourceNotFoundException at HTTP 404. The rest is recorded behavior only: on AWS, DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) returns at least one addonVersion whose compatibilities name that clusterVersion; DescribeAddonConfiguration returns a JSON schema with exactly one integer replica-count property carrying a default; CreateAddon with configurationValues={"<that property>": <n>} settles to status ACTIVE and the add-on controller writes kube-system/metrics-server with spec.replicas == <n> and converges to <n> readyReplicas; UpdateAddon with a different value moves spec.replicas to the new value (a target that writes the workload once and never reconciles cannot satisfy this); DeleteAddon(preserve=false) takes the add-on to not-found AND removes the Deployment, so GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404 and a subsequent UpdateAddon answers ResourceNotFoundException (HTTP 404). The property name, replica number, cluster name and add-on version of any one run are values filling that template, not part of the requirement.

Emulator: none of it is graded. The replay verdict is 'Error: the check timed out: its process outlived its 60s budget and was killed' — there is no add-on status, no Deployment body, no readyReplicas and no refusal code to compare. Hypothesis (neither the model nor the recording states which wait blocks): the flow's waits are the shared cluster reaching ACTIVE (up to 1500 s), the shared node group reaching ACTIVE (up to 900 s) and each add-on/Deployment convergence step (up to 600 s each) — all far beyond the 60 s budget, so any step that does not settle in seconds consumes the entire session before CreateAddon is even reached.

Why: a client cannot configure an EKS add-on against the emulator and observe the effect. configurationValues appears to be accepted but nothing proves it reached the cluster; UpdateAddon cannot be shown to reconcile; DeleteAddon cannot be shown to remove the workload rather than just the control-plane record. Because the calls neither answer nor fail, a caller's own retry and timeout logic never fires and any pipeline gated on the add-on going ACTIVE hangs until its own budget ends.

Fix: the EKS service's add-on state machine and the served cluster data plane — CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon must settle promptly, the add-on controller must write and reconcile the kube-system Deployment from configurationValues (spec.replicas and readyReplicas both following the configured value on create and on update), DeleteAddon(preserve=false) must delete that Deployment, and a mutation on the deleted add-on must answer ResourceNotFoundException (HTTP 404); the shared cluster and node group must reach ACTIVE without a multi-minute prefix.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no add-on status, no kube-system/metrics-server Deployment, no spec.replicas / readyReplicas and no error code is produced; the check is cut off inside one of its waits.
Expected (AWS), in order: the shared cluster reports status ACTIVE and certificateAuthority.data base64-decodes to a PEM beginning '-----BEGIN CERTIFICATE-----'; the shared node group reports ACTIVE; DescribeAddonVersions(metrics-server, <cluster version>) lists a version whose compatibilities name that clusterVersion; DescribeAddonConfiguration returns a schema with exactly one integer replica property carrying a default; before install, DescribeAddon answers ResourceNotFoundException and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404; after CreateAddon(configurationValues={"<prop>": <n>}) the add-on reaches ACTIVE and that Deployment reports spec.replicas == <n> and status.readyReplicas == <n>; after UpdateAddon(configurationValues={"<prop>": <default>}) the add-on returns to ACTIVE and spec.replicas MOVES to <default>; after DeleteAddon(preserve=false) DescribeAddon answers not-found, the Deployment GET answers 404, and UpdateAddon on the deleted add-on answers error code ResourceNotFoundException (HTTP 404). <prop>, <n>, <default>, the cluster name and the add-on version are per-run values filling that template.
The budgets the flow dies inside: cluster ACTIVE up to 1500 s, node group ACTIVE up to 900 s, each add-on/Deployment convergence up to 600 s, against a 60 s check budget.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite; observe eks.addon-configuration-values-reach-the-in-cluster-workload is killed at its 60 s budget with nothing graded.
2. By hand: create (or adopt) an EKS cluster with authenticationMode API_AND_CONFIG_MAP and bootstrapClusterCreatorAdminPermissions=true over subnets in >=2 AZs, and a managed node group of 2 t3.medium AL2023_x86_64_STANDARD nodes. Time how long each takes to report ACTIVE.
3. Call DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<the cluster's version>) and pick a version whose compatibilities name that clusterVersion; call DescribeAddonConfiguration for it and read the one integer replica property and its default.
4. Confirm the add-on is not installed (DescribeAddon not-found) and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404 through the cluster endpoint, authenticating with a k8s-aws-v1 presigned STS token.
5. CreateAddon with configurationValues={"<prop>": <n>} where <n> differs from the schema default and is <= the Ready node count; wait for status ACTIVE and expect the Deployment to report spec.replicas == <n> and status.readyReplicas == <n>.
6. UpdateAddon with configurationValues={"<prop>": <default>}; expect status back to ACTIVE and spec.replicas to MOVE to <default>.
7. DeleteAddon(preserve=false); expect DescribeAddon to become not-found, the Deployment GET to answer 404, and a further UpdateAddon to answer ResourceNotFoundException.
8. Re-replay eks.addon-configuration-values-reach-the-in-cluster-workload to confirm the fix.

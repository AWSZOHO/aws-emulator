Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7931ecfa72bb42c6f4285474f6e71af72c7814d4

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon/UpdateAddon data-plane flow reaches no verdict (killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `7931ecfa72bb42c6f4285474f6e71af72c7814d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1 — the add-on configurationValues -> in-cluster workload flow never reaches an answer: the cluster/node-group/add-on prefix it needs does not settle inside a client session. Failing check id: eks.addon-configuration-values-reach-the-in-cluster-workload.

AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) models CreateAddon as POST /clusters/{clusterName}/addons -> 200 with `addon`, UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update -> 200 with `update`, and DescribeAddon as GET /clusters/{clusterName}/addons/{addonName} -> 200 with `addon`; all three carry a `configurationValues` string member. On AWS the prefix this flow depends on settles on an observable timescale and each read answers immediately: CreateCluster answers 200/CREATING and DescribeCluster reports status ACTIVE with a certificateAuthority.data that base64-decodes to a PEM beginning `-----BEGIN CERTIFICATE-----` and a reachable `endpoint`; CreateNodegroup settles to ACTIVE; CreateAddon settles to ACTIVE and the add-on's `configurationValues` are rendered into the add-on's in-cluster objects (for metrics-server, the kube-system `metrics-server` Deployment read through the cluster's Kubernetes API), and an UpdateAddon changing configurationValues re-renders them. Recorded behavior only for the exact in-cluster rendering; the control-plane shapes above are from the model.

Emulator: the flow produces no answer at all. The replayed check is killed with `the check timed out: its process outlived its 60s budget and was killed`, so no verdict is reached on the add-on's configurationValues, on the Deployment read, or on the add-on lifecycle. Hypothesis: the shared cluster never reports ACTIVE (or the node group never leaves its transitional state) within a client session, so the check's bounded ACTIVE wait consumes the whole budget before CreateAddon is ever exercised; no per-call status, error code or message was produced to compare.

Why: a client cannot manage EKS add-ons against the emulator. Nothing that first waits for a cluster or node group to become ACTIVE — eksctl, Helm bootstrapping, the EKS console flow, CI that creates a cluster and then an add-on — can proceed, and a client that configures an add-on through configurationValues has no way to see whether its configuration was applied.

Fix: the EKS cluster/node-group state component must advance CREATING -> ACTIVE on a timescale a polling client can observe, and the CreateAddon/UpdateAddon/DescribeAddon handlers must settle the add-on to ACTIVE and render its `configurationValues` into the served in-cluster objects for that add-on (and re-render them on update).

Note: several open issues describe this same add-on configurationValues flow (most recently 20261224T045758Z-eks-an-add-on-s-configurationvalues-never-reach--r2.md, 20261223T182528Z-eks-an-add-on-s-configurationvalues-never-reach-a6a6f4.md and 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md), but the replay report does not mark this check as owned by any of them, so it is filed here and those are named for cross-reference.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Expected (AWS): DescribeCluster on the shared cluster reports status "ACTIVE" with certificateAuthority.data decoding to a PEM; DescribeNodegroup reports "ACTIVE"; CreateAddon(addonName="metrics-server", configurationValues=<json>) answers 200 and settles to ACTIVE, and the kube-system metrics-server Deployment read through the cluster's Kubernetes API reflects those configurationValues; UpdateAddon with new configurationValues answers 200 with `update` and re-renders them.

Actual (emulator): no response is observed for any step — the replayed check is killed: "the check timed out: its process outlived its 60s budget and was killed". The add-on is never created and the in-cluster rendering is never reached.

## Steps to Reproduce
1. Call eks:CreateCluster for a cluster with accessConfig.authenticationMode=API_AND_CONFIG_MAP and subnets in two supported zones (tolerating ResourceInUseException if it exists).
2. Poll eks:DescribeCluster until cluster.status is ACTIVE. Expect this to happen on a timescale a client can poll.
3. Call eks:CreateNodegroup with scalingConfig min/max/desired = 2 and amiType AL2023_x86_64_STANDARD and poll DescribeNodegroup until ACTIVE.
4. Call eks:CreateAddon(clusterName=<cluster>, addonName="metrics-server", configurationValues=<json>) and poll DescribeAddon until ACTIVE.
5. Read /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint and check the configurationValues are reflected; then UpdateAddon with new configurationValues and re-read.
6. Observe instead that the sequence never completes inside a 60 s client session.

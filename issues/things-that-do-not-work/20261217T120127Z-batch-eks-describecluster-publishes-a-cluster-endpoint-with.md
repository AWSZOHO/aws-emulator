Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__eks.eks-compute-environment-without-access-entry-reports-status-only
Issue-Key: batch__eks.eks-compute-environment-without-access-entry-reports-status-only|run#28|AssertionError|assert re.fullmatch(r"https://[A-Za-z0-9.-]+", cluster["endpoint"]), (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: e75257449e26dfe32951eaf19960a479edf058d5

# batch__eks: DescribeCluster publishes a cluster endpoint with an explicit port, so no Kubernetes client can build a kubeconfig from it and the Batch/EKS access-entry scenario stops at the endpoint

> _Note: this issue was identified against the code base at commit `e75257449e26dfe32951eaf19960a479edf058d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
Cause 1 of 1: the `endpoint` an ACTIVE EKS cluster publishes is not a host-only https URL — it carries an explicit `:<port>` authority component.

AWS: Smithy com.amazonaws.eks#Cluster member `endpoint` is documented only as "The endpoint for your Kubernetes API server", so its form is recorded behavior only: DescribeCluster returns an https URL whose authority is a DNS host name alone — no port, no path, no query (the API server is reached on the implicit https port 443, and that URL is what a kubeconfig `cluster.server` field and every Kubernetes client, including the certificate's SAN match, is built from). The recorded run reads that endpoint and goes on to call the cluster's Kubernetes API through it.

Emulator: DescribeCluster publishes an endpoint whose authority includes a port — the replayed value is of the form `https://<host>:<port>` (observed: 'https://127.0.0.1:38073'; the host and port digits themselves are environment values, the presence of the port component is not). It therefore does not match the host-only https form, and the check stops there, before it can grant Batch through the aws-auth ConfigMap and grade the accessEntry status reporting that is the scenario's subject.

Why: a client that feeds `cluster.endpoint` into a kubeconfig, into a tool that expects the EKS endpoint form, or into any code deriving the API server host from it (host-based routing, certificate SAN verification, OIDC/issuer comparisons) gets a value AWS never produces, and consumers that split the authority on ':' or assume port 443 mis-resolve it. The rest of the Batch-on-EKS access-entry behavior behind it is left ungraded.

Fix: the EKS cluster state/serializer that mints `Cluster.endpoint` — publish the cluster's API-server endpoint as an https URL whose authority is a host name with no port and no path, and serve the emulated API server at that address (rather than embedding the local listener's port in the published value).

Related open issue on the same published endpoint that describes a DIFFERENT cause (the certificate served there does not chain to the published certificateAuthority.data): 20261217T054511Z-batch-eks-the-tls-certificate-served-by-an.md. It does not cover the endpoint's URL form.

Traces: batch__eks.eks-compute-environment-without-access-entry-reports-status-only.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: service heading `batch__eks` 0/10, 10 failed; of those, `[mismatch] batch__eks.eks-compute-environment-without-access-entry-reports-status-only` is marked neither ALREADY FILED nor OWNED.

Failure: AssertionError: cluster endpoint should be an https URL with no path: 'https://127.0.0.1:38073' — raised at `assert re.fullmatch(r"https://[A-Za-z0-9.-]+", cluster["endpoint"])`, immediately after the same DescribeCluster response passed the status ACTIVE and cluster-ARN-form assertions. The divergence is the presence of the `:<port>` authority component in the published endpoint, not the particular host or port digits of one run.

Expected (recording): DescribeCluster returns `endpoint` as an https URL whose authority is a host name only, which the check then uses (together with certificateAuthority.data) to reach the cluster's Kubernetes API and patch the aws-auth ConfigMap, before asserting that a Batch compute environment created without an accessEntry reports eksConfiguration.accessEntry == {"status": "INACTIVE"} and that Batch adds no access entry on a CONFIG_MAP-mode cluster.

Model evidence: smithy_query(query='doc', shape='Cluster', member='endpoint') -> "<p>The endpoint for your Kubernetes API server.</p>" — no format constraint, hence recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateCluster with accessConfig.authenticationMode=API_AND_CONFIG_MAP and bootstrapClusterCreatorAdminPermissions=true; poll DescribeCluster until status ACTIVE.
3. Read cluster.endpoint from that response.
4. Observe an https URL carrying an explicit port in its authority (e.g. 'https://<host>:<port>') instead of a host-only https URL (no port, no path) as AWS publishes; a kubeconfig built from it does not name the EKS API-server form.
5. Re-replay batch__eks.eks-compute-environment-without-access-entry-reports-status-only to confirm the check proceeds past the endpoint assertion.

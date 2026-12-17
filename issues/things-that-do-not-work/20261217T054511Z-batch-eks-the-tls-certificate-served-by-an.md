Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__eks.config-map-cluster-records-access-entry-state-and-applies-it-after-mode-change
Issue-Key: batch__eks.config-map-cluster-records-access-entry-state-and-applies-it-after-mode-change|_kube#6|URLError|with urllib.request.urlopen(
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__eks: the TLS certificate served by an EKS cluster's published endpoint does not chain to the certificateAuthority DescribeCluster publishes, so Kubernetes API calls fail verification

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
Cause 1 of 1: a Kubernetes client that trusts the cluster's own published CA cannot reach the cluster endpoint.
AWS: EKS DescribeCluster returns `endpoint` (an https URL) together with `certificateAuthority.data`, the base64 PEM of the CA that signs the certificate served at that endpoint — this pair is exactly what kubectl/kubeconfig and every Kubernetes client use: build a trust store from certificateAuthority.data and connect to endpoint. A request to the cluster's Kubernetes API authenticated with a `k8s-aws-v1.` bearer token then answers normally (the recorded run reads and patches the aws-auth ConfigMap through it).
Emulator: the endpoint it publishes serves a certificate that does not chain to the certificateAuthority.data it publishes — the TLS handshake fails with `[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: self-signed certificate in certificate chain`, so the Kubernetes API is unreachable for any client following the documented DescribeCluster → CA → endpoint path, and the whole config-map/access-entry scenario built on it reaches no verdict.
Why: a client cannot talk to the cluster at all without disabling verification; anything that reads or writes cluster objects (aws-auth ConfigMap, access entries applied through the API) is unusable.
Fix: the EKS cluster state/serializer that mints `certificateAuthority.data` — publish the CA that actually signs the certificate served on the cluster endpoint (or serve a certificate signed by the published CA).
Traces: the check below, which builds its ssl context from `base64decode(cluster['certificateAuthority']['data'])` and then calls the cluster endpoint.

## Evidence
batch__eks.config-map-cluster-records-access-entry-state-and-applies-it-after-mode-change errors with: urllib.error.URLError: <urlopen error [SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: self-signed certificate in certificate chain (_ssl.c:1011)> — raised from the check's _kube() helper, whose ssl context is created with cadata taken from the cluster's own certificateAuthority.data (ssl.create_default_context(cadata=...)). The recorded run completes the same call and continues to the ConfigMap read.

## Steps to Reproduce
Replay batch__eks.config-map-cluster-records-access-entry-state-and-applies-it-after-mode-change: create an EKS cluster with authenticationMode CONFIG_MAP, call DescribeCluster, build an SSL trust store from certificateAuthority.data, and issue a GET to <endpoint>/api/v1/namespaces/kube-system/configmaps/aws-auth with a k8s-aws-v1 bearer token.

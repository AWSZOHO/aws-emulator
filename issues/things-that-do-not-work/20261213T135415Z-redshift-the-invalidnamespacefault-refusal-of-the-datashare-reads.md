Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted
Issue-Key: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted|run#27|AssertionError|assert as_producer == missing, (
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: fef41881221e9e2bfe5df98df77d41aeb9ded033

# redshift: the InvalidNamespaceFault refusal of the datashare reads splices the request's namespace ARN into AWS's fixed message

> _Note: this issue was identified against the code base at commit `fef41881221e9e2bfe5df98df77d41aeb9ded033`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
One net-new root cause in the Redshift control plane's datashare read paths, observed on this run of the behavioral suite.

Related but NOT covering this check: open issue 20261209T113558Z-redshift-nine-net-new-rejection-defects-four-invalid.md describes the same wording divergence as its Cause 3, but it is keyed only to check redshift.datashare-reads-reject-a-namespace-that-does-not-exist; the check below (redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted) is a different check and is not carried by that issue's replay keys, so it is filed here and must be re-replayed to confirm the fix. Open issue 20261210T233216Z-redshift-a-namespace-registered-with-the-data-catalog.md concerns an empty producer list for a catalog-registered namespace, a different cause.

Cause 1 of 1: DescribeDataSharesForProducer (and, on the same code path, DescribeDataSharesForConsumer) interpolate the request's namespace ARN into the InvalidNamespaceFault message.
AWS: Smithy redshift models InvalidNamespaceFault as the only error of DescribeDataSharesForProducer and DescribeDataSharesForConsumer (errorKind client, httpError 400, awsQueryError code InvalidNamespaceFault). The model's documentation for that shape gives the message verbatim and it is entirely fixed text with no variable part: "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace." No ARN, account, region or guid appears in it. The input member is ProducerArn (resp. ConsumerArn), an unconstrained String.
Emulator: the HTTP status (400) and the error code (InvalidNamespaceFault) are correct, but the message is rebuilt with the request's ARN spliced in after the word "namespace": "The namespace <the ProducerArn sent in the request> isn't valid because the namespace doesn't exist. Provide a valid namespace." Observed on a well-formed namespace ARN of the account/region under test that names a namespace that was never created.
Why: the error message is part of the wire contract. A client that matches, branches on, or asserts AWS's text for a missing namespace never matches the emulator's string, so a correctly written caller treats a modelled refusal as an unknown error; conversely, callers are led to expect AWS to echo the ARN back, which AWS deliberately does not do. The whole check fails on this one assertion, so everything it exercises after it (the consumer-side refusal, DescribeEndpointAuthorization listing no grants on a new cluster, and the ClusterNotFound refusal of that read after the cluster is deleted) is left unverified by this run.
Fix: the shared InvalidNamespaceFault construction behind the two datashare read handlers (their namespace-resolution/validation step) must raise the fixed message with no interpolation of the request's ARN, rather than formatting the ARN into it.
Traces: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted.

## Evidence
Cause 1 — check redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted, assertion at line 167 of the check (`assert as_producer == missing`):

Request: DescribeDataSharesForProducer with ProducerArn = `arn:aws:redshift:<region>:<account>:namespace:<guid>` where <guid> is a freshly generated uuid4 naming no namespace that was ever created (the check builds it from the same `arn:aws:redshift:<region>:<account>:namespace:` prefix it verified on a live cluster's ClusterNamespaceArn).

Expected (AWS, per Smithy InvalidNamespaceFault documentation): HTTP 400, Error.Code `InvalidNamespaceFault`, Error.Message "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace." — the message is fixed text in its entirety; it has no variable part.

Actual (emulator): Error.Code `InvalidNamespaceFault` with Error.Message "The namespace arn:aws:redshift:us-west-2:000000000000:namespace:11d32730-bfb5-408a-9ec1-09092f3fdc26 isn't valid because the namespace doesn't exist. Provide a valid namespace."

The region, account and guid in that actual message are per-run values echoed from the request and are not themselves the requirement — the requirement is that no ARN (and no other request value) appears in the message at all. Only the code and message diverge; the status and error code match.

## Steps to Reproduce
1. Replay check redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted.
2. Or by hand: CreateCluster (single-node ra3.large) and wait for ClusterStatus=available, then read its ClusterNamespaceArn to learn the `arn:aws:redshift:<region>:<account>:namespace:` prefix the deployment uses.
3. Call DescribeDataSharesForProducer with ProducerArn set to that prefix followed by a fresh random uuid4 (a namespace that was never created).
4. Observe the refusal: code InvalidNamespaceFault (correct) but the message contains the ARN that was sent. AWS answers the fixed text "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace."
5. Repeat with DescribeDataSharesForConsumer and ConsumerArn set to the same nonexistent namespace ARN — the same shared message path is used.

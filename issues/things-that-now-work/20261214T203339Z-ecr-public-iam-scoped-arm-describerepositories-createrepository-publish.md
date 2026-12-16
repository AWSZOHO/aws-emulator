Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action
Issue-Key: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action|run#30|AssertionError|assert _public_ecr_host(host) and path.count("/") >= 1, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: c6a47c4a502acdc4291a1c4a1b696ddfd753f393

# ECR Public (IAM-scoped arm): DescribeRepositories/CreateRepository publish repositoryUri as the emulator's bare host:port instead of public.ecr.<domain>/<alias>/<name>

> _Note: this issue was identified against the code base at commit `c6a47c4a502acdc4291a1c4a1b696ddfd753f393`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: the ECR Public registry authority is minted from the emulator's listening socket, so repositoryUri carries no `public.ecr.` universal prefix ===
Failing check: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action.

NOTE: an open issue describes the same root cause from the `ecr-public` service's own checks — 20261205T234024Z-ecr-public-registryuri-and-repositoryuri-are-built-from.md — but it carries only the replay keys ecr-public.describe-registries-alias-record-is-fully-populated, ecr-public.repository-uri-and-arn-are-alias-scoped-and-regionless and ecr-public.server-side-repository-uri-server-assigned, not this cross-service check, and the replay report did not mark this failure as owned by it. This issue carries the ecr-public__iam check so the fix is gated on it too.

AWS: Amazon ECR Public is one global registry per account, addressed by a public registry alias rather than by account id and Region. Smithy (com.amazonaws.ecrpublic#Repository.repositoryUri, target Url): "The URI for the repository. You can use this URI for container image push and pull operations." The form AWS returns is `public.ecr.<domain>/<alias>/<repositoryName>`: the first two DNS labels of the authority are literally `public` and `ecr`, followed by the partition's own non-empty domain, with NO port, no account id, no `dkr` label and no Region label (that `<acct>.dkr.ecr.<region>.<domain>/<name>` form belongs to private ECR, and the ecr-public ARN's Region field is correspondingly empty: arn:aws:ecr-public::<acct>:repository/<name>). The alias segment and the repository-name segment follow that prefix, and the URI ends in `/<repositoryName>`. The literal host and port in any one recording are environment-specific and are NOT the requirement; the requirement is the leading `public.ecr.` labels plus a non-empty domain, no port, and the `<alias>/<name>` path.

Emulator: DescribeRepositories (read back by a second, admin principal after the scoped principal created the repository) reports repositoryUri as the emulator's bare listening authority followed by the alias and the name, e.g. `127.0.0.1:33417/<alias>/<repositoryName>`. The alias segment and the name segment are correct and the URI does end in `/<repositoryName>`; only the universal registry prefix is wrong — the raw host:port of the bound listener is emitted where `public.ecr.<domain>` belongs. CreateRepository's own Repository body is minted by the same helper and carries the same authority. Every other assertion of this check now passes (the AccessDeniedException code and message for the un-granted ecr-public:CreateRepository, RepositoryNotFoundException for the absent repository, the restored create, repositoryName and registryId), so the URI prefix is the only remaining divergence in this arm.

Why: clients build `docker push` / `docker pull` targets and image references directly out of repositoryUri. A bare host:port with no `public.ecr.` prefix yields an image reference no registry client can resolve against ECR Public and silently embeds a port in the registry component of an image name. Tooling that splits the authority to recover the registry alias, or that tests for the `public.ecr.` prefix to tell a public repository from a private one, mis-derives the alias or rejects the response outright; and consumers that check `repositoryUri == registryUri + '/' + repositoryName` see a pair derived from wherever the emulator happens to listen.

Fix: the ecr-public URI-construction helper used by the Repository serializer — the one that mints the registry prefix for repositoryUri on CreateRepository, DescribeRepositories and DeleteRepository (and for Registry.registryUri on DescribeRegistries). It must emit the ECR Public universal prefix `public.ecr.<domain>` derived from the target's configured domain/partition — not the incoming Host header, not the bound socket address — and must not append a port. The alias and name segments already appended after the prefix are correct and should be left alone.

Traces: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action (BEAT 6: the harness principal's DescribeRepositories read-back of the repository the scoped principal created).

## Evidence
Failing check ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action (verdict: mismatch).

Replay detail:
  File "check_ecr_public__iam_iam_policy_without_create_repository_blocks_only_that_action.py", line 258, in run
    assert _public_ecr_host(host) and path.count("/") >= 1, (
  AssertionError: the repository's URI is '127.0.0.1:33417/n7v9k4n5/sim2real-behav-ecrpub-iamrepo-20db8c81ebba'; an ECR Public repository is public.ecr.<domain>/<alias>/<name>

Expected (AWS): repository.repositoryUri == "public.ecr.<domain>/<alias>/<repositoryName>" — authority's first two labels exactly `public`.`ecr`, then a non-empty domain, no port; path = "<alias>/<repositoryName>".
Actual (emulator): "<emulator-listen-host>:<port>/<alias>/<repositoryName>" — the host:port and alias values shown above are per-run and illustrative only; the divergence is the missing `public.ecr.` prefix and the presence of a port.

## Steps to Reproduce
1. Point an ecr-public client (region us-east-1) at the emulator.
2. Create an IAM user with an inline policy allowing ecr-public:DescribeRepositories, ecr-public:GetAuthorizationToken and sts:GetServiceBearerToken, plus an access key, and sign a second ecr-public client with it.
3. CreateRepository(repositoryName="some-repo") as that principal is refused AccessDeniedException (expected); add ecr-public:CreateRepository to the inline policy and repeat until it succeeds.
4. As the harness (admin) principal call DescribeRepositories(repositoryNames=["some-repo"]) and read repositories[0].repositoryUri.
5. Observe the URI begins with the emulator's listening host:port, e.g. '127.0.0.1:33417/<alias>/some-repo'; expected 'public.ecr.<domain>/<alias>/some-repo' with no port.
6. CreateRepository's own response body echoes the same wrong authority.

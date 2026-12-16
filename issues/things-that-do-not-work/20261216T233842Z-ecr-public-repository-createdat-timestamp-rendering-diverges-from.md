Issue-Source: trace-sweep-divergence
Issue-Trace: api-tag-resource-tag-list-length-edge
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-tag-resource-tag-list-length-edge ecr-public-create-repository-tag-count-bounds ecr-public-create-repository-tag-key-length-floor describe-repositories-name-member-length-bounds ecr-public-associate-repositories-type-enum ecr-public-image-scan-findings-refused-for-free-repository ecr-public-premium-repository-policy-read-refused ecr-public-premium-repository-products-put-refused
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|CreateRepository|2xx->2xx|$.repository.createdAt
Issue-Key: ecr-public|DescribeRepositories|2xx->2xx|$.repositories[*].createdAt
Issue-Related: 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECR Public Repository createdAt timestamp rendering diverges from recorded shape

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (score 67.3%, emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped). This issue bundles TWO net-new causes that share ONE fault: the Repository structure the emulator serializes carries a createdAt value whose wire form does not match the recorded response, on both the create and the describe path. A fixer MUST close BOTH causes.

Note on scope: each of these two clusters ALSO reports $.repository.repositoryUri / $.repositories[].repositoryUri on the host public.ecr.localhost (host_not_own). That half is the already-open issue 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md and must be fixed there; it is restated here only because the replay reports both keys in the same cluster and these two clusters are NOT marked owned by it. The net-new part of each cause is createdAt.

=== Cause 1 of 2: CreateRepository serializes repository.createdAt in a non-matching timestamp form (fixture api-tag-resource-tag-list-length-edge, step setup#1) ===
AWS: Smithy CreateRepository output member repository -> com.amazonaws.ecrpublic#Repository, whose member createdAt targets CreationTimestamp (type timestamp, no @timestampFormat override) and is documented "The date and time, in JavaScript date format, when the repository was created." The service protocol is awsJson1_1, so the wire form is an epoch-seconds number. Recorded behavior only for the exact rendering: the fixture masks the value (<shaped-not-asserted>) and asserts its SHAPE, which the emulator's value fails. Hypothesis: AWS renders epoch seconds at millisecond granularity (at most three fractional digits), while the emulator emits the raw host clock as a float with microsecond precision.
Emulator: emits createdAt as a bare JSON number carrying six-to-seven fractional digits (observed form: 1797463917.6520689). The exact instant differs per run and is NOT a requirement; the PRECISION/form of the rendering is what diverges.
Why: createdAt is the only creation time a client can read back. A consumer that parses the epoch-seconds number against AWS's documented JavaScript-date form, or round-trips it through a millisecond-precision timestamp type, either loses the trailing digits or rejects the value; strict shape comparison against a recorded AWS response fails on every CreateRepository call, so no fixture asserting repository.createdAt can pass.
Fix: the timestamp serializer used for the ecr-public Repository structure (the CreateRepository response serializer) must render CreationTimestamp in AWS's epoch-seconds form with AWS's precision, rather than emitting the host clock's full float precision.
Traces: api-tag-resource-tag-list-length-edge#setup#1, ecr-public-create-repository-tag-count-bounds#task#5, ecr-public-create-repository-tag-key-length-floor#task#3.

=== Cause 2 of 2: DescribeRepositories serializes repositories[].createdAt in the same non-matching form (fixture describe-repositories-name-member-length-bounds, step task#2) ===
AWS: Smithy DescribeRepositories output member repositories -> RepositoryList of Repository, same createdAt -> CreationTimestamp member as cause 1; recorded behavior only for the rendering, with the value shape-asserted.
Emulator: every element's createdAt is emitted with the same microsecond-precision float rendering (observed form: 1797463900.50388), so a describe of a repository created through this emulator never matches the recorded shape either.
Why: as cause 1, and it also means create and describe cannot be cross-checked by a client that compares the two timestamps against a recorded AWS shape.
Fix: the same serializer, reached from the DescribeRepositories response path — listed as its own cause because it is a distinct fixture/step and the shared fix must be re-replayed on both.
Traces: describe-repositories-name-member-length-bounds#task#2, ecr-public-associate-repositories-type-enum#task#5, ecr-public-image-scan-findings-refused-for-free-repository#task#5, ecr-public-premium-repository-policy-read-refused#task#4, ecr-public-premium-repository-products-put-refused#task#7.

## Evidence
Replay simparity-wire-aws-v1: 425 steps, 286 passed, 139 mismatched, score 67.3%, 28 divergence clusters, all service=ecr-public. These two clusters carry no stub_path and no owned_by (the other five repositoryUri-only clusters ARE owned by 20261215T061659Z-... and were excluded).

Cause 1 [mismatch] api-tag-resource-tag-list-length-edge#setup#1 (CreateRepository), 3 steps, expected_status 200 / actual_status 200:
  $.repository.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797463917.6520689)
  $.repository.repositoryUri: host_not_own (expected host public.ecr.aws/<alias>/<repo>, got public.ecr.localhost/<alias>/<repo>) — owned by 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md
Cause 2 [mismatch] describe-repositories-name-member-length-bounds#task#2 (DescribeRepositories), 5 steps, expected_status 200 / actual_status 200:
  $.repositories[0].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797463900.50388)
  $.repositories[0].repositoryUri: host_not_own (got public.ecr.localhost/<alias>/<repo>) — same owned issue

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): Repository.createdAt -> com.amazonaws.ecrpublic#CreationTimestamp, type timestamp, no @timestampFormat trait, doc "The date and time, in JavaScript date format, when the repository was created."; Repository.repositoryUri -> Url (string). The recorded epoch instants above are per-run environment values and are not part of the requirement.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture api-tag-resource-tag-list-length-edge step setup#1 — CreateRepository for a fresh repository name. Assert HTTP 200 and that $.repository.createdAt matches AWS's epoch-seconds rendering for CreationTimestamp (no sub-millisecond fractional digits); the emulator currently returns a float such as 1797463917.6520689. Do not assert the instant itself — only the form.
3. Cause 2: replay describe-repositories-name-member-length-bounds step task#2 — DescribeRepositories for that repository. Assert every $.repositories[*].createdAt uses the same rendering as step 2.
4. Confirm the fix generalizes across the other members of each cluster: ecr-public-create-repository-tag-count-bounds#task#5 and ecr-public-create-repository-tag-key-length-floor#task#3 for cause 1; ecr-public-associate-repositories-type-enum#task#5, ecr-public-image-scan-findings-refused-for-free-repository#task#5, ecr-public-premium-repository-policy-read-refused#task#4 and ecr-public-premium-repository-products-put-refused#task#7 for cause 2.
5. Note that both clusters will still report $.repository.repositoryUri / $.repositories[].repositoryUri on public.ecr.localhost until the separate open issue 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md is fixed; these steps only pass fully once both that issue and the two causes here are closed.
6. Regression guard: the 286 currently passing steps must still pass, in particular the repository lifecycle fixtures that read createdAt back after a create.

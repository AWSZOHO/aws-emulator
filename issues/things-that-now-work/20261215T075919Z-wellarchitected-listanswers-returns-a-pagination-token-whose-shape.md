Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-pagination-and-limit-validation
Issue-Step: task#7
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-pagination-and-limit-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListAnswers|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 6fd242a21e11566adafd0a6fab4ec4cf686cb211

# wellarchitected ListAnswers returns a pagination token whose shape diverges from AWS's

> _Note: this issue was identified against the code base at commit `6fd242a21e11566adafd0a6fab4ec4cf686cb211`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAnswers

## Description
One net-new root cause in wellarchitected's pagination.

Cause 1 of 1: the NextToken ListAnswers returns on a truncated page does not have the shape AWS's token has — it is a transparent cursor whose leading component is the page's plaintext start index ('0-' followed by the payload), where AWS returns a single opaque token with no client-readable structure.
AWS: Smithy ListAnswers (GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers, 200) is @paginated with inputToken/outputToken NextToken and pageSize MaxResults; ListAnswersOutput.NextToken is a string constrained by @pattern ^[A-Za-z0-9+\/=_-]+$. Recorded behavior only for the token's FORM: AWS emits an opaque token of its own shape, which the fixture asserts by shape rather than by literal value (its recorded value is redacted as <shaped-not-asserted>, since a token's bytes are per-run and are not a requirement).
Emulator: the replayed step reports a divergence on $.NextToken against that shape assertion — the emulator serves a token of the form '<page-start-index>-<payload>', i.e. a cursor that exposes its own offset as a leading decimal component rather than an opaque blob.
Why: the token is contractually opaque, so a client should only round-trip it; but when its form differs from AWS's, anything that validates or normalizes tokens (SDK paginators with token sanity checks, proxies, recorded-request matchers, test fixtures asserting token shape) treats the emulator's page token as not-a-token and pagination stops or errors where AWS continues. It also leaks the emulator's internal offset, so a client can forge a cursor the real service would reject.
Fix: ListAnswers' pagination-token encoder (the shared NextToken serializer for the service's paginated list operations) — emit an opaque token of AWS's form rather than an offset-prefixed cursor; the AnswerSummaries page content itself matched.
Traces: wellarchitected-pagination-and-limit-validation#task#7.

## Evidence
ListAnswers, expected status 200 / actual 200, diverging key $.NextToken: expected '<shaped-not-asserted>' (the recorded token, asserted by shape only), got '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs=' — an 85-character cursor whose first component before the '-' is the page's start index. The literal payload bytes are per-run and are NOT the requirement; the requirement is the token's form (opaque, matching ListAnswersOutput.NextToken's @pattern ^[A-Za-z0-9+\/=_-]+$ with no client-readable offset component). Same step's AnswerSummaries matched, so only the token form diverges.

## Steps to Reproduce
Replay wellarchitected-pagination-and-limit-validation step task#7. By hand: CreateWorkload, then GET /workloads/{WorkloadId}/lensReviews/wellarchitected/answers?MaxResults=<n less than the lens's question count> (ListAnswers) and inspect NextToken in the 200 response — it is returned as '<start-index>-<payload>', exposing the page offset, instead of AWS's opaque token; feed it back as NextToken to see the offset round-trip.

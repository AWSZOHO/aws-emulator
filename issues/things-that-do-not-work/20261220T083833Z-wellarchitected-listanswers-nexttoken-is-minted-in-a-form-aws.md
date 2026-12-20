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
Issue-Commit: 7694e9c397f8cb6992b81e5cfe14f3180ba7348f

# ListAnswers NextToken is minted in a form AWS does not serve

> _Note: this issue was identified against the code base at commit `7694e9c397f8cb6992b81e5cfe14f3180ba7348f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAnswers

## Description
Cause 1 of 1: a truncated ListAnswers page carries a NextToken whose wire FORM is not the form the Well-Architected Tool hands out, so the token is rejected by the recorded shape for that member.

AWS: recorded behavior only. The Smithy model constrains the member no further than `ListAnswersOutput$NextToken` -> `NextToken` @pattern(^[A-Za-z0-9+\/=_-]+$) with no length bound and no documented structure (Smithy: ListAnswers.NextToken, shape NextToken; paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; http GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers, 200). The recording of a page of ListAnswers truncated by MaxResults answers HTTP 200 with a NextToken, and the fixture asserts that member by SHAPE rather than by value (expected '<shaped-not-asserted>'), i.e. the recorded token's form is the requirement and only its per-call content is not. The status (200), the body's other members and the absence of any error are unchanged by this cause.

Emulator: the replay reports, for the same 200 response, `$.NextToken: value_mismatch (expected '<shaped-not-asserted>', got '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs=')` — the value the emulator served does not conform to the shape the recorded token has, so the token's form, not merely its content, diverges. The service mints every cursor through one encoder: a one-member JSON cursor `{"q": "<QuestionId>"}` is AEAD-sealed under a key derived from a module constant and rendered with the URL-safe base64 alphabet, which is why the emitted token is a fixed-width ~84-character string over `A-Za-z0-9-_` plus `=` padding and never uses the `+` or `/` that AWS's recorded token form admits. (Hypothesis, stated by neither the model nor the recording: the emulator's own choice of the URL-safe alphabet and of a cursor document only wide enough for one QuestionId is what puts the minted token outside the recorded form.)

Why: a client that does anything with the token beyond echoing it diverges from production — a caller that validates or classifies the token it caches, a test or SDK fixture that asserts the shape of a continuation token, or a proxy/recorder that round-trips tokens between the emulator and a real endpoint, all see a value production never mints. Because the token is a deterministic function of the page position (one constant key, a nonce derived from the cursor document), it is also stable across runs rather than a per-run value, so this is a form divergence a client can observe repeatedly and not recording noise.

Fix: the service's one cursor mint — the NextToken encoder/renderer shared by every paginated read of this service — and not the ListAnswers handler, which only hands the mint's output through. The handler's page/cursor call sites and the encoder are cited under Traces.

Traces: wellarchitected-pagination-and-limit-validation#task#7 (ListAnswers, expected 200 / actual 200, $.NextToken shape divergence). Code: services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state/cursor_token.rs:73-85 (`cursor_coder`, URL-safe alphabet) and :110-123 (`seal_cursor`); services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state/refusals.rs:229-243 (`encode_cursor`/`encode_keyed_cursor`) and :563-565 (`encode_question_token`), reached from src/ops/list_answers.rs:273-294 and returned at :321. No open issue owns this step: the replay reports `owned_by: []` for it, and the open wellarchitected issue 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md covers only the PillarId ValidationException wording on this same operation, not the token form.

## Evidence
Fixture wellarchitected-pagination-and-limit-validation, step task#7, operation ListAnswers, verdict mismatch, expected_status 200, actual_status 200.
Replay detail, verbatim:
  $.NextToken: value_mismatch (expected '<shaped-not-asserted>', got '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs=')
Expected: a truncated page answers 200 with a NextToken of the form the Well-Architected Tool serves (shape-asserted; the specific characters of any one recorded token are a per-call value, not the requirement).
Actual: 200 with a NextToken that is base64url (alphabet A-Za-z0-9-_ with '=' padding, never '+' or '/') of a 12-byte nonce + AES-GCM-sealed one-key cursor document + 16-byte tag, i.e. a fixed ~84-character value, which fails that shape.
The divergence is deterministic rather than per-run: the sealing key is the digest of the constant CURSOR_KEY_LABEL = b"wellarchitected/next-token/cursor/v1" and the nonce is derived from the cursor document, so the same page position yields the same token on every run and in every instance.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture wellarchitected-pagination-and-limit-validation and stop at step task#7 — or reproduce it directly: create a workload with a lens review whose lens asks more questions than one page holds, then GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers?MaxResults=<n> with <n> smaller than the number of selected questions (1 <= n <= 50).
3. The response is 200 and carries NextToken.
4. Compare that NextToken against the token the recorded AWS response carries for the same truncated page: the emulator's is a URL-safe-base64 sealed cursor (characters from A-Za-z0-9-_ plus '=', ~84 chars, never '+' or '/'), which does not conform to the recorded token's form. Re-running the request yields the identical token, confirming the value is not per-run noise.

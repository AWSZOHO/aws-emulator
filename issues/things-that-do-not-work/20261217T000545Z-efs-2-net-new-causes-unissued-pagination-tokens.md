Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: efs.describe-access-points-unissued-next-token-rejected efs.describe-file-systems-unissued-marker-rejected
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: efs.describe-access-points-unissued-next-token-rejected|run#22|AssertionError|assert (status, code, message) == (400, "BadRequest", "The provided pagination token is invalid."), (
Issue-Key: efs.describe-file-systems-unissued-marker-rejected|run#14|AssertionError|assert (status, code, message) == (400, "BadRequest", "The provided pagination token is invalid."), (
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# efs: 2 net-new causes — unissued pagination tokens on DescribeAccessPoints and DescribeFileSystems are refused with emulator-authored messages

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAccessPoints

## Description
Two net-new root causes, one per paginated read: EFS refuses a pagination token it never issued with the right status and code but its own message text.

Cause 1 of 2: DescribeAccessPoints with an unissued NextToken.
AWS: Smithy (com.amazonaws.efs) models DescribeAccessPoints with NextToken as an httpQuery token (length 1-128) and BadRequest @httpError 400 among its errors. A token EFS never issued is refused with HTTP 400, code BadRequest and the fixed message "The provided pagination token is invalid." — the entire sentence is fixed text; nothing from the request is interpolated and the offending token is never echoed.
Emulator: answers 400 BadRequest (correct) with the message "NextToken <token> does not name an access point of this request's result set" — the emulator's own sentence, with the rejected token and the member name interpolated.
Traces: efs.describe-access-points-unissued-next-token-rejected.

Cause 2 of 2: DescribeFileSystems with an unissued Marker.
AWS: DescribeFileSystems takes Marker as an httpQuery token (length 1-128) and lists BadRequest @httpError 400; an unissued Marker is refused with HTTP 400, code BadRequest and the same fixed message "The provided pagination token is invalid."
Emulator: answers 400 BadRequest with "Marker '<marker>' does not name a file system of this request's result set" — again the emulator's wording with the rejected value quoted into it.
Traces: efs.describe-file-systems-unissued-marker-rejected.

Why: a client that forged, truncated or carried over a pagination token gets a message AWS never emits, so message-matching retry/diagnostic logic does not recognise the condition; and echoing the caller-supplied token back into the error leaks request content into a response AWS keeps value-free. Because both operations' paginators are driven by these tokens, the divergence shows up on every page-boundary error path.
Fix: the pagination-token validation shared by the EFS DescribeAccessPoints and DescribeFileSystems handlers — the BadRequest message both emit must be AWS's fixed sentence, with no interpolation of the rejected token.

## Evidence
Cause 1 — Expected (status, code, message): (400, 'BadRequest', 'The provided pagination token is invalid.'). Actual: (400, 'BadRequest', "NextToken <token> does not name an access point of this request's result set").
Cause 2 — Expected (status, code, message): (400, 'BadRequest', 'The provided pagination token is invalid.'). Actual: (400, 'BadRequest', "Marker '<marker>' does not name a file system of this request's result set"). The token/marker values shown are the per-run strings the request supplied; AWS's message contains neither.

## Steps to Reproduce
1. Call efs DescribeAccessPoints(NextToken='<any string never issued by the service>') and read the HTTP status, Error.Code and Error.Message.
2. Call efs DescribeFileSystems(Marker='<any string never issued by the service>') and read the same three values.

Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeTrafficSources|2xx->2xx|$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: c5a99d3a0a7ffe728d75ed2c1631cdeda500400c

# autoscaling DescribeTrafficSources NextToken is rendered outside AWS's continuation-token value class

> _Note: this issue was identified against the code base at commit `c5a99d3a0a7ffe728d75ed2c1631cdeda500400c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrafficSources

## Description
One net-new cause in autoscaling's paginated traffic-source read path: the continuation token a truncated DescribeTrafficSources page hands back is not of the value class AWS issues for that member, so a step that asserts the member by SHAPE (not by bytes) fails instead of normalising.

Cause 1 of 1: DescribeTrafficSources hands back a NextToken outside the recorded value class for that member.

AWS: Smithy (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json) models DescribeTrafficSources @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxRecords}; DescribeTrafficSourcesResponse$NextToken targets XmlString (@pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$), and the operation models InvalidNextToken (awsQueryError code InvalidNextToken, HTTP 400) for a token the service did not issue, plus ResourceContentionFault (500). Beyond the charset the model says nothing about how the token is RENDERED, so for the rendering this is recorded behavior only: the fixture asserts this member by value class and not by bytes (its expected value is the placeholder '<shaped-not-asserted>'), which is how an opaque per-run, service-minted continuation token is recorded. The recorded AWS response for a truncated traffic-sources page carries a token of that class and the shaped comparison accepts any value in it; the literal bytes of any one run are never a requirement. Hypothesis: the recorded AWS token class does not admit the padded STANDARD base64 alphabet ('+', '/' and the '=' padding), so a token rendered in it falls outside the class however opaque it is.

Emulator: the paging walk answers 200 and pages correctly, but $.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken holds a value the shaped comparison rejects — in this replay a 104-character padded standard-base64 string containing '/' and '+' and ending in '==' ('n7WEhgbqU9HXHJO946KSWJrbUnF1WS71AhROHhu1WWpftW4Lkzy4yaj8VPKox5J3DaYv8E8xk34M0EqpCEO4PW00YaXeS1wr3e4HGOGdUD0RTtJCtNnCRQP24VFOdA=='; the exact bytes are per-run and not the requirement). It is produced by service-common's sealed-cursor rendering (services/common/src/page_tokens.rs sealed_page_token -> ::aws_smithy_types::base64::encode of the AEAD-sealed cursor) reached through the service's own PageCursor::token_for. The status, the member's presence, the page contents and the resume behaviour all match; only the token's value class does not.

Why: a client that stores, round-trips, diffs or asserts the continuation cursor it was handed — SDK paginator tests, replay/fixture tooling, anything persisting a resume cursor and checking it survives transport — receives a value of a different class from the one AWS emits, which is exactly what the recorded step detects. A token carrying '+', '/' and '=' additionally needs escaping wherever a client puts a cursor into a URL, a query string or a filename, which an AWS-class token does not.

Fix: the RENDERING of a sealed cursor shared by this service's paginated reads — services/common/src/page_tokens.rs (sealed_page_token's base64 rendering) together with the autoscaling PageCursor mint/resolve pair in services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/state/pagination.rs (token_for / offset_of), so every paginated read of the service hands back ONE token form. It belongs in that pagination module, not in the DescribeTrafficSources serializer, and the opacity, authentication and selection-binding the current cursor gives the token must be preserved.

Related open issue, which does NOT cover this cause: 20261212T111817Z-autoscaling-describescalingactivities-nexttoken-form-and-describepolicies-listing-diverge.md reports the identical rendering fault on the sibling DescribeScalingActivities member and carries only that operation's replay key, so this DescribeTrafficSources step is exercised by nothing it names. The issue that previously carried this key, 20261209T103655Z-autoscaling-nexttoken-charset-validation-and-invalidnexttoken-contract-diverge.md, is RESOLVED and the member still diverges.

Traces: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: steps_total 2175, steps_passed 2126, steps_mismatched 49, divergence clusters 23, score 97.7%. Twenty-two of the twenty-three clusters are owned by open issues; the cluster below carries owned_by: (none) and stub_path: (none).

Cluster, divergence_key service=autoscaling|DescribeTrafficSources|status=200->200|keys=$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken, verdict mismatch, 1 step affected:
  expected_status 200, actual_status 200
  detail: "$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken: value_mismatch (expected '<shaped-not-asserted>', got 'n7WEhgbqU9HXHJO946KSWJrbUnF1WS71AhROHhu1WWpftW4Lkzy4yaj8VPKox5J3DaYv8E8xk34M0EqpCEO4PW00YaXeS1wr3e4HGOGdUD0RTtJCtNnCRQP24VFOdA==')"
  affected: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11
  Expected side: an opaque AWS continuation token, asserted by value class only. Actual side: padded standard base64 of a nonce plus an AEAD-sealed cursor, containing '/', '+' and '=' padding.
  Model: DescribeTrafficSources paginated {inputToken NextToken, outputToken NextToken, pageSize MaxRecords}; DescribeTrafficSourcesResponse$NextToken target XmlString (@pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$); errors InvalidNextToken (httpError 400, awsQueryError InvalidNextToken) and ResourceContentionFault (500).
  Source: services/common/src/page_tokens.rs lines 181-183 (sealed_page_token renders with ::aws_smithy_types::base64::encode) and services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/state/pagination.rs lines 274-276 (PageCursor::token_for) and 300-305 (page mints the following token).

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay fixture autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups through step task#11: the fixture creates a group with several traffic sources of its own and walks DescribeTrafficSources one page at a time (MaxRecords=1), so a continuation token must follow the truncated page.
3. Observe the 200 response: $.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken holds a padded standard-base64 string containing '+', '/' and '=' characters. The fixture asserts that member by shape ('<shaped-not-asserted>'), and the value is outside the recorded AWS continuation-token value class, so the shaped assertion fails.
4. After fixing, re-replay autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11, confirm the page walk still resumes correctly and still refuses an unissued token with 400 InvalidNextToken, and confirm the whole corpus does not regress (steps_passed 2126 -> higher, divergence clusters 23 -> fewer).

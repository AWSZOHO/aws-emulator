Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront
Issue-Key: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront|run#26|AssertionError|assert match, f"FunctionUrl has an unexpected shape: {url_config['FunctionUrl']!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5

# cloudfront__lambda__logs: CreateFunctionUrlConfig publishes a path-style loopback FunctionUrl instead of AWS's <url-id>.lambda-url.<region> host form, so an OAC-signed Lambda function-URL origin cannot be derived

> _Note: this issue was identified against the code base at commit `4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
One net-new root cause in this service grouping.

Cause 1 of 1: the FunctionUrl published by CreateFunctionUrlConfig does not have the address FORM AWS returns, so an origin domain name cannot be derived from it.

AWS: CreateFunctionUrlConfig returns 201 with a required FunctionUrl member. Smithy: CreateFunctionUrlConfig output FunctionUrl required, target FunctionUrl, @length min 40 max 100; http POST /2021-10-31/functions/{FunctionName}/url, code 201; the same member is returned by GetFunctionUrlConfig and UpdateFunctionUrlConfig. The value is an https URL whose authority is per-config: the FIRST host label is that config's url id, followed by the literal label 'lambda-url', then the region, then the service domain, and the path is exactly '/' — i.e. https://<url-id>.lambda-url.<region>.on.aws/. The fixed parts of the form are the 'lambda-url' label, the region label position and the trailing '/'; the url id, region and domain are values taken from the request and the emulator's own state/environment.

Emulator: returns a path-style loopback address of the form https://<listener-host>:<port>/_aws/lambda-url/<32-hex id>/ — observed as 'https://127.0.0.1:45961/_aws/lambda-url/1fae398d863c4439b572274f0ca6e91d/'. The host is the emulator's shared listener and carries no url-id label, no 'lambda-url' label and no region label at all; the id is in the path instead. The host and port themselves are environment-specific and are NOT the requirement — the divergence is the URL's shape. The check only shape-asserts it (re.fullmatch(r"https://([a-z0-9]+\.lambda-url\.[^/]+)/", FunctionUrl)) and fails with 'AssertionError: FunctionUrl has an unexpected shape', which aborts the whole OAC/resource-policy scenario before any CloudFront origin is configured.

Why: a client cannot parse the url id or the region out of the published URL, and anything that needs the function URL as a per-resource HOST — a CloudFront custom origin's DomainName, an Origin Access Control sigv4 signature over that host, a Host header, SNI, a cookie domain or a CORS origin — has nothing to use. Here it makes the CloudFront-over-function-URL origin undeployable, so every downstream behavior of that pairing (OAC signing, the 403 until lambda:InvokeFunctionUrl is granted, and the 200 after) is unreachable.

Fix: the function-URL address construction shared by the CreateFunctionUrlConfig / GetFunctionUrlConfig / UpdateFunctionUrlConfig handlers in the lambda service — it must mint a per-resource authority of the documented shape (url id as the first label, then 'lambda-url', then the region) while still serving it on the emulator's own listener; it may not move the id into the path.

Related open issues that do NOT carry this check's replay key: 20261209T162038Z-lambda-function-urls-are-published-as-a-path.md describes the same address defect from the wire corpus (service 'lambda'), and 20261221T182558Z-cloudfront-lambda-logs-an-aws-iam-function-url.md covers a LATER step of this same scenario (an AWS_IAM function URL served 200 without a granting resource policy) which this failure prevents from ever being reached. Neither owns this behavioral check, so it is filed here.

Traces: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront.

## Evidence
Expected: CreateFunctionUrlConfig -> 201 with FunctionUrl matching https://<url-id>.lambda-url.<region>.<domain>/ (first host label = the config's url id, then the literal 'lambda-url' label, then the region label, path exactly '/'); the check extracts that authority as the CloudFront origin host.

Actual: FunctionUrl = 'https://127.0.0.1:45961/_aws/lambda-url/1fae398d863c4439b572274f0ca6e91d/' — host is the emulator's shared listener with no url-id/'lambda-url'/region labels, id carried in the path.

Replay output: [mismatch] cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront
  File "check_cloudfront__lambda__logs_lambda_oac_origin_forbidden_until_resource_policy_grants_cloudfront.py", line 312, in run
    assert match, f"FunctionUrl has an unexpected shape: {url_config['FunctionUrl']!r}"
  AssertionError: FunctionUrl has an unexpected shape: 'https://127.0.0.1:45961/_aws/lambda-url/1fae398d863c4439b572274f0ca6e91d/'

The loopback host and the port 45961 and the 32-hex id are per-run values and are not part of the requirement; the missing '<url-id>.lambda-url.<region>' authority and the id-in-path are.

## Steps to Reproduce
1. CreateFunction with any runtime and wait for State=Active.
2. lam.create_function_url_config(FunctionName=<fn>, AuthType='AWS_IAM').
3. Read FunctionUrl from the 201 response and match it against ^https://([a-z0-9]+\.lambda-url\.[^/]+)/$ — AWS matches, the emulator returns a path-style loopback URL and does not.
4. Repeat with GetFunctionUrlConfig and UpdateFunctionUrlConfig for the same config: the same address form is returned.
5. Attempt to use the extracted authority as a CloudFront custom-origin DomainName with an Origin Access Control signing requests to it — nothing can be derived from the emulator's value.

Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront
Issue-Key: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront|run#26|AssertionError|assert match, f"FunctionUrl has an unexpected shape: {url_config['FunctionUrl']!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# cloudfront__lambda__logs: CreateFunctionUrlConfig returns a path-based FunctionUrl instead of a <url-id>.lambda-url.<region> host, so a function URL cannot be used as a CloudFront origin

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
Cause 1 of 1: the FunctionUrl a function URL config publishes has no per-URL host label.
AWS: recorded behavior only (the member is modelled only as a string) — CreateFunctionUrlConfig returns `FunctionUrl` as `https://<url-id>.lambda-url.<region>.<domain>/`: the url id is the FIRST label of the host and `lambda-url` the second, and the path is exactly `/`. A CloudFront distribution takes that HOST as its origin DomainName, so the host — not a path prefix — is what identifies the function URL.
Emulator: FunctionUrl is published as a path-based URL on the emulator's shared front door, of the form `https://<host>:<port>/_aws/lambda-url/<url-id>/` (one recorded value: 'https://127.0.0.1:45849/_aws/lambda-url/3abec4eb79dd45b1b8620fd2134f64ba/'; the host and port are per-environment and are not the defect — the absence of a `<url-id>.lambda-url.` host label is). The check's `re.fullmatch(r"https://([a-z0-9]+\.lambda-url\.[^/]+)/", FunctionUrl)` finds no match and the whole Lambda-OAC origin scenario stops there.
Why: a client cannot derive an origin DomainName from the FunctionUrl, because the identity of the URL lives in the path rather than the host. Any consumer that splits the URL into host + path (CloudFront origins, SigV4 signing over the Host header, OAC `lambda` origin type) builds the wrong request, and the function URL cannot be fronted by a distribution at all. The emulator's own published-URL contract allows a per-resource listener host, so a `<url-id>.lambda-url.<own host>:<port>/` form is serveable.
Fix: CreateFunctionUrlConfig/GetFunctionUrlConfig response construction in the lambda handler, plus the function-URL request router that must accept the url id from the host label rather than from a `/_aws/lambda-url/<id>/` path prefix.
Traces: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront

## Evidence
cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront:
  match = re.fullmatch(r"https://([a-z0-9]+\.lambda-url\.[^/]+)/", url_config["FunctionUrl"])
  assert match, f"FunctionUrl has an unexpected shape: {url_config['FunctionUrl']!r}"
  AssertionError: FunctionUrl has an unexpected shape: 'https://127.0.0.1:45849/_aws/lambda-url/3abec4eb79dd45b1b8620fd2134f64ba/'
  Expected shape: https://<url-id>.lambda-url.<rest-of-host>/ — the url id as the first host label, 'lambda-url' as the second, path '/'.
  Actual shape: the url id in the path under /_aws/lambda-url/, no lambda-url host label.

## Steps to Reproduce
1. CreateFunction with any supported runtime and wait for State=Active.
2. CreateFunctionUrlConfig(FunctionName=<fn>, AuthType='AWS_IAM').
3. Read FunctionUrl from the response: it is 'https://<host>:<port>/_aws/lambda-url/<id>/' rather than 'https://<id>.lambda-url.<host>/'. Splitting it into a host usable as a CloudFront origin DomainName is impossible, so the OAC-signed-origin scenario cannot proceed.

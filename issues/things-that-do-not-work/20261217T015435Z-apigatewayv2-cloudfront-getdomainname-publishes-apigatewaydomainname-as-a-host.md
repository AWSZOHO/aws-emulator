Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin
Issue-Key: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin|run#46|AssertionError|assert labels[0].startswith("d-") and labels[1:3] == ["execute-api", ctx.region], (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2__cloudfront: GetDomainName publishes ApiGatewayDomainName as a host:port authority, so a custom domain cannot be used as a CloudFront origin

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: a custom domain's regional ApiGatewayDomainName is not a DNS name.
  AWS: DomainNameConfigurations[].ApiGatewayDomainName is the regional target a client points DNS (or a CloudFront origin) at. For a REGIONAL apigatewayv2 custom domain it is always a hostname of the form 'd-<id>.execute-api.<region>.amazonaws.com' — a bare DNS name with no port: its first label starts with 'd-', the second label is 'execute-api' and the third is the region. The <id> itself varies per domain; the label structure does not. Recorded behavior only (the Smithy model types the member as a plain string).
  Emulator: GetDomainName/CreateDomainName publish an authority of the form '<ip>:<port>' (observed '127.0.0.1:41801'), which has no labels at all.
  Why: a client cannot create the Route 53 alias/CNAME record or a CloudFront origin for the domain — an origin DomainName must be a DNS name, so every custom-domain-fronted scenario (here: a CloudFront distribution with the API's custom domain as one origin) cannot even be configured, let alone served. Open issues 20261115T205932Z-apigatewayv2-a-custom-domain-s-apigatewaydomainname-is-announced and 20261214T185508Z-acm-apigateway-apigatewayv2-iam-lambda-r-... report the same host:port shape for other replay keys; neither carries this check's key.
  Fix: the CreateDomainName/GetDomainName handlers' DomainNameConfigurations serializer and the domain-name state in the apigatewayv2 service crate — publish a d-<id>.execute-api.<region> hostname (and serve it) instead of the listener's socket address.
  Traces: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin.

## Evidence
AssertionError: ApiGatewayDomainName has an unexpected shape: '127.0.0.1:41801'. The check splits the published value into DNS labels and requires labels[0] to start with 'd-' and labels[1:3] to be ['execute-api', <region>] — i.e. 'd-<id>.execute-api.<region>.amazonaws.com'. The host and port themselves are environment-specific; the requirement is that the value is a DNS name with those labels and no port.

## Steps to Reproduce
1. Request an ACM certificate for a test domain and CreateDomainName(DomainName=<that name>, DomainNameConfigurations=[{EndpointType: 'REGIONAL', CertificateArn: <arn>}]).
2. GetDomainName(DomainName=<that name>) and read DomainNameConfigurations[0].ApiGatewayDomainName -> AWS returns 'd-<id>.execute-api.<region>.amazonaws.com'; the emulator returns '<ip>:<port>'.
3. Use that value as a CloudFront origin DomainName alongside the API's regional target name.

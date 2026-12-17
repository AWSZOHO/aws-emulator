Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda-web.web-function-origin-with-always-signing-oac-rejected
Issue-Key: cloudfront__lambda-web.web-function-origin-with-always-signing-oac-rejected|run#7|AssertionError|assert got == (_REFUSED_CODE, _REFUSED_MESSAGE), (
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: e169566162958e238ccf4b2e1c5e5974a08d8355

# cloudfront: a Lambda Web Function endpoint domain is not classified as a `lambda` OAC origin, so an `always`-signing OAC is refused with the origin-type-mismatch message and an `always-amz-auth` OAC cannot be attached at all

> _Note: this issue was identified against the code base at commit `e169566162958e238ccf4b2e1c5e5974a08d8355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: CreateDistribution does not recognise a Lambda Web Function endpoint's published domainName as a `lambda`-type origin, so every OAC whose OriginAccessControlOriginType is `lambda` attached to such an origin is refused as an origin-type mismatch — both the configuration AWS refuses for a DIFFERENT reason, and the configuration AWS accepts. Failing check: cloudfront__lambda-web.web-function-origin-with-always-signing-oac-rejected.

AWS: Smithy (cloudfront): OriginAccessControlOriginTypes enum = s3 | mediastore | mediapackagev2 | lambda; OriginAccessControlSigningBehaviors enum = never | always | no-override | always-amz-auth; error IllegalOriginAccessConfiguration is errorKind client, httpError 400, documented "An origin cannot contain both an origin access control (OAC) and an origin access identity (OAI)." AWS documents putting CloudFront in front of a Lambda Web Function by attaching a `lambda`-typed OAC to an origin whose DomainName is the web function endpoint's domainName (https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/private-content-restricting-access-to-lambda-web.html). Recorded behavior for that origin kind: an OAC of type `lambda` whose SigningBehavior is `always` is refused 400 IllegalOriginAccessConfiguration with the message "Illegal configuration: Lambda-Web origins require always-amz-auth signing behavior." — that sentence is entirely FIXED text, with no request-derived parts; the only signing behavior accepted for a Lambda-Web origin is `always-amz-auth`, and the same origin carrying an `always-amz-auth` OAC is ACCEPTED and reads back with that DomainName and OriginAccessControlId.

Emulator: the `always` case is refused 400 IllegalOriginAccessConfiguration but with the message "Illegal configuration: The origin type and OAC origin type differ" — the sentence the service reserves for a genuine origin-type mismatch (e.g. a `lambda` OAC on an S3 bucket domain). That is the symptom of the origin classifier mapping a web function endpoint domain to something other than `lambda`: it never reaches the Lambda-Web signing-behavior rule at all. Because the classification, not the signing behavior, is what refuses, the accept half of the scenario (the same origin with an `always-amz-auth` OAC) is unreachable in the emulator too, and so are the follow-on reads (the stored origin's DomainName/OriginAccessControlId, the deletable unused `always` OAC, and OriginAccessControlInUse on the attached one).

Why: the documented way to front a Lambda Web Function with CloudFront cannot be built against the emulator — a client following the AWS guide is told its origin type and OAC type differ when they do not, so it has no actionable signal and no working configuration. A client validating the negative case also mis-learns the rule: it is taught the pairing is an origin-type mismatch instead of a signing-behavior constraint.

Fix: the CreateDistribution (and UpdateDistribution / CreateDistributionWithTags) handler's origin-access-control validation in the cloudfront crate — the predicate that derives an origin's OAC origin type from its DomainName must classify a lambda-web endpoint domain (the host form published by lambda-web GetWebFunctionEndpointResponse$domainName) as `lambda`, and the Lambda-Web branch must then refuse any SigningBehavior other than `always-amz-auth` with IllegalOriginAccessConfiguration (400) and the Lambda-Web sentence above, while accepting `always-amz-auth`. Related and NOT re-filed here: the same classifier gap for MediaPackage v2 egress domains is open as 20261217T003632Z-cloudfront-mediapackagev2-createdistribution-createdistributionwithtags-refuse-a-mediapackagev2-typed-oac-on.md, and the fixed issue 20261117T134237Z-cloudfront-iam-lambda-createdistribution-accepts-an-originaccesscontrol-of-originaccesscontrolorigintype-lambda-on.md added the mismatch refusal this classifier now over-applies; neither covers the Lambda-Web origin classification or the signing-behavior rule.

Traces: cloudfront__lambda-web.web-function-origin-with-always-signing-oac-rejected.

## Evidence
Expected (AWS): CreateDistribution with one CustomOriginConfig origin whose DomainName is the Active web function endpoint's domainName and whose OriginAccessControlId names an OAC {OriginAccessControlOriginType: "lambda", SigningProtocol: "sigv4", SigningBehavior: "always"} is refused 400 with
  Code:    IllegalOriginAccessConfiguration
  Message: Illegal configuration: Lambda-Web origins require always-amz-auth signing behavior.
and the identical request with a SigningBehavior "always-amz-auth" OAC succeeds.

Actual (emulator), verbatim from the replay:
  AssertionError: a web function origin with an `always` OAC: expected IllegalOriginAccessConfiguration, got ('IllegalOriginAccessConfiguration', 'Illegal configuration: The origin type and OAC origin type differ')

Message anatomy: both sentences are entirely fixed text with no values taken from the request or state. The divergence is that the emulator serves the origin-type-mismatch sentence for a pairing whose origin type DOES match, which also means the accept half (`always-amz-auth`) is never exercised.

## Steps to Reproduce
1. lambda-web: CreateWebFunction with a nodejs HTTP server zip in a versioned S3 bucket and endpointConfig {endpointName: "edge", endpointType: "HomeRegion"}; poll GetWebFunctionEndpoint until state == "Active" and keep domainName.
2. cloudfront: CreateOriginAccessControl with OriginAccessControlConfig {OriginAccessControlOriginType: "lambda", SigningProtocol: "sigv4", SigningBehavior: "always"}; keep its Id.
3. cloudfront: CreateOriginAccessControl again with SigningBehavior "always-amz-auth"; keep its Id.
4. cloudfront: CreateDistribution with Enabled=false and one origin {DomainName: the domainName from step 1, CustomOriginConfig https-only/TLSv1.2, OriginAccessControlId: the Id from step 2}.
5. Observed: 400 IllegalOriginAccessConfiguration "Illegal configuration: The origin type and OAC origin type differ". Expected: 400 IllegalOriginAccessConfiguration "Illegal configuration: Lambda-Web origins require always-amz-auth signing behavior."
6. Repeat step 4 with the Id from step 3: expected 201 and a distribution whose origin reads back with that DomainName and OriginAccessControlId; the emulator refuses this too with the same mismatch message.

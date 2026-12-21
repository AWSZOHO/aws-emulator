Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances
Issue-Key: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances|_shaped#15|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2__servicediscovery: CreateVpcLink mints a 10-character VpcLinkId where AWS mints 6 lowercase alphanumerics

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcLink

## Description
Cause 1 of 1: the VpcLinkId the emulator mints has the wrong shape.
  AWS: a VpcLinkId is 6 lowercase alphanumeric characters (apigatewayv2 mints ids of a fixed width per resource kind — 10 for ApiId, 7 for IntegrationId/RouteId, 6 for VpcLinkId). The value differs per link; the width and alphabet do not. Smithy: CreateVpcLink.VpcLinkId targets the shared 'Id' shape with no length or pattern constraint, so this is recorded behavior only.
  Emulator: CreateVpcLink returned a 10-character id ('pq4546l33y' in the replay), i.e. it reuses the ApiId generator.
  Why: clients and templates that validate or store the id (column widths, regex guards, parsers splitting ARNs and ids) reject the emulator's value, and any fixture recorded from AWS cannot be matched. It also blocks the rest of the Cloud Map private-integration scenario, which asserts the shape of every minted id before exercising routing to healthy instances.
  Fix: the CreateVpcLink handler / id-minting in the apigatewayv2 service crate — mint 6 lowercase alphanumerics for VpcLinkId.
  Traces: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances.

## Evidence
AssertionError: VpcLinkId 'pq4546l33y' does not match [a-z0-9]{6} — the check asserts the shape (not the value) of the id returned by CreateVpcLink before it builds the Cloud Map private integration.

## Steps to Reproduce
1. CreateVpcLink(Name=<name>, SubnetIds=[...], SecurityGroupIds=[...]) against the emulator.
2. Read VpcLinkId from the response -> AWS returns 6 lowercase alphanumerics; the emulator returns 10.

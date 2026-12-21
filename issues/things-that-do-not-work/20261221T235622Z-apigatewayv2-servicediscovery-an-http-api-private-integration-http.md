Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances
Issue-Key: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances|_until_only#40|AssertionError|raise AssertionError(f"{what}: never {run} answers in a row from port {port}; "
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 2ed0416c92e868c999f414b452f3a130b414d2f9

# apigatewayv2__servicediscovery: an HTTP API private integration (HTTP_PROXY over a VPC link) whose IntegrationUri is a Cloud Map service ARN never serves — the route answers nothing (1 cause)

> _Note: this issue was identified against the code base at commit `2ed0416c92e868c999f414b452f3a130b414d2f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration

## Description
Cause 1 of 1: an HTTP API route backed by a private integration that targets a Cloud Map (servicediscovery) service never delivers a request to the registered instance — the invoke URL produces no successful answer at all, so health-based instance selection cannot even begin to be graded.

AWS: CreateIntegration accepts IntegrationType=HTTP_PROXY with ConnectionType=VPC_LINK, ConnectionId=<VpcLinkId> and IntegrationUri set to a Cloud Map service ARN (Smithy: CreateIntegration input members IntegrationType (enum, required), ConnectionType (enum ConnectionType), ConnectionId (StringWithLengthBetween1And1024), IntegrationUri (UriWithLengthBetween1And2048), PayloadFormatVersion; POST /v2/apis/{ApiId}/integrations, success 201; errors BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429). Once the VPC link is AVAILABLE and the route/stage are deployed, a GET to the stage invoke URL is forwarded through the link to an instance registered in that Cloud Map service, using the instance's AWS_INSTANCE_IPV4/AWS_INSTANCE_PORT attributes, and the backend's own 200 response (here a JSON body naming the port that served and the path it saw) is returned to the caller. Only instances DiscoverInstances reports HEALTHY receive requests: with a single registered healthy instance every request is answered by it. References: https://docs.aws.amazon.com/apigateway/latest/developerguide/http-api-develop-integrations-private.html and https://docs.aws.amazon.com/cloud-map/latest/api/API_DiscoverInstances.html

Emulator: the control plane calls succeed (VPC link, namespace, service, RegisterInstance, API, integration, route, $default AutoDeploy stage are all created and the ids are well-shaped), but GET <stage invoke URL>/whoami never yields a 200 JSON body from the backend. Every probe over the whole step window produced no servable answer: 'AssertionError: with one instance registered: never 5 answers in a row from port 8080; last answers [None, None, None, None, None, None, None, None, None, None, None, None]' — twelve consecutive probes returned either a connection failure or a non-200, so the private integration is never satisfied.

Why: a client that puts a service behind an HTTP API private integration gets a route that exists in the control plane but delivers nothing on the data plane. Requests are lost rather than refused with a diagnosable gateway error, and every behavior layered on top — Cloud Map health filtering, adding a second registered instance, draining an instance by marking it UNHEALTHY — is unreachable, so no such topology can be exercised against the emulator.

Fix: the apigatewayv2 execute-api data path for private integrations — resolving an IntegrationUri that is a servicediscovery service ARN to the service's registered instances (AWS_INSTANCE_IPV4/AWS_INSTANCE_PORT), filtering by Cloud Map health status, and proxying the request through the VPC link to the selected instance — plus the VPC-link-backed integration's request forwarding in the stage's deployment snapshot. No open issue covers this: the open servicediscovery issues concern GetService/ListServices response fields and namespace lifecycle, not integration routing.

Traces: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances.

## Evidence
Detail from the replay: '[mismatch] apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances — AssertionError: with one instance registered: never 5 answers in a row from port 8080; last answers [None, None, None, None, None, None, None, None, None, None, None, None]' (raised at _until_only, after the VPC link reached AVAILABLE and RegisterInstance's operation reached SUCCESS).

Expected (AWS): GET <$default stage invoke URL>/whoami answers HTTP 200 with the backend's JSON body, whose 'path' member is the requested route path and whose 'port' member is the port of the single registered healthy Cloud Map instance; this holds for every consecutive request while only that instance is registered and healthy.

Actual (emulator): no probe produced a 200 JSON answer — each returned a connection failure or a non-200 status (recorded as None by the check's _served_port helper), for the whole step window.

## Steps to Reproduce
Replay apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances: create a VPC with two subnets and two security groups (link, backend) with backend ingress on 8080-8081 from the link group; run an EC2 instance that serves JSON {"port":...,"path":...} on 8080 and 8081; CreateVpcLink over those subnets and wait for AVAILABLE; CreateHttpNamespace and CreateService (HealthCheckCustomConfig) in Cloud Map and RegisterInstance with AWS_INSTANCE_IPV4=<private ip>, AWS_INSTANCE_PORT=8080; CreateApi (HTTP), CreateIntegration(IntegrationType='HTTP_PROXY', IntegrationMethod='GET', ConnectionType='VPC_LINK', ConnectionId=<link>, IntegrationUri=<service ARN>, PayloadFormatVersion='1.0'), CreateRoute('GET /whoami') and CreateStage('$default', AutoDeploy=True); then GET <stage invoke URL>/whoami repeatedly and observe that no request is answered 200 by port 8080.

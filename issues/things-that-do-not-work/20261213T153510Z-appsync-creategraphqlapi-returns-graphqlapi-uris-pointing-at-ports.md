Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-datasource-function-resolver-pipeline
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-datasource-function-resolver-pipeline appsync-source-api-association-auto-merge-reconfigure
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateGraphqlApi|2xx->2xx|$.graphqlApi.uris.GRAPHQL
Issue-Key: appsync|CreateGraphqlApi|2xx->2xx|$.graphqlApi.uris.REALTIME
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 4e6c26b6834f31280f6453024b6d1204605b8b1f

# AppSync CreateGraphqlApi returns graphqlApi.uris pointing at ports that are not the served endpoint

> _Note: this issue was identified against the code base at commit `4e6c26b6834f31280f6453024b6d1204605b8b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGraphqlApi

## Description
Cause 1 of 1: CreateGraphqlApi's response carries a graphqlApi.uris map whose GRAPHQL and REALTIME entries announce endpoints that are not the endpoint the emulator actually serves on, and that are not even the same endpoint as each other.

AWS: Smithy: CreateGraphqlApi (POST /v1/apis, 200) -> CreateGraphqlApiResponse.graphqlApi: GraphqlApi; GraphqlApi$uris documented only as "The URIs." (a MapOfStringToString keyed GRAPHQL / REALTIME), so beyond the shape this is recorded behavior only. What the recording requires is the invariant, not a literal host: both entries address the one endpoint on which the API is reachable -- on real AWS, host '<apiId>.appsync-api.<region>.amazonaws.com' for GRAPHQL (scheme https) and '<apiId>.appsync-realtime-api.<region>.amazonaws.com' for REALTIME (scheme wss), both with path '/graphql', both resolving to the service's own front door. The fixture asserts the two values through the harness's endpoint placeholders ('{{uris_graphql}}', '{{uris_realtime}}'), i.e. the authority part is required to be the authority the client reached the service on; the variable parts of each URI are the apiId/region (or, for an emulator, the host:port it is reached on) and only the scheme and the '/graphql' path are fixed text.

Emulator: the replayed CreateGraphqlApi answers 200 with $.graphqlApi.uris.GRAPHQL = 'https://127.0.0.1:36367/graphql' and $.graphqlApi.uris.REALTIME = 'wss://127.0.0.1:34471/graphql', while the data listener that accepted the request is a different port entirely (the replay reports the request being served on the :37351 data listener). So the emulator announces two further, distinct addresses, neither of which is the address it is reached on; the harness's endpoint normalisation therefore cannot match either value and both members diverge (expected '{{uris_graphql}}'/'{{uris_realtime}}', got the two 127.0.0.1 URIs). The same wrong uris map is then echoed by the GraphqlApi carried in later reads of the API.

Why: the uris map is the only way a client learns where to send GraphQL queries and where to open the realtime subscription socket. A client (SDK, Amplify config generation, CDK/CloudFormation output wiring, or any app that stores the returned endpoint) takes GRAPHQL/REALTIME verbatim and connects there; against this emulator that connection goes to a port nothing is listening on, so every data-plane query and every subscription from a client that follows the response fails to connect, even though the control-plane call succeeded. Clients that hard-code their own endpoint keep working, which is exactly why this stays invisible until a client is driven from the API response.

Fix: the appsync service crate's GraphqlApi construction -- the handler for CreateGraphqlApi where the uris map is populated, and the shared GraphqlApi projection reused by GetGraphqlApi/UpdateGraphqlApi/ListGraphqlApis so a later read does not re-emit a stale map. Both entries must be derived from the advertised data-plane endpoint the emulator is actually serving (the same host:port the request arrived on), differing only in scheme (https vs wss) and keeping the '/graphql' path; per-API distinction belongs in the host/path derived from apiId, never in a second port.

Traces: appsync-datasource-function-resolver-pipeline#task#1 (representative) and appsync-source-api-association-auto-merge-reconfigure#setup#2 are the two recorded examples of this cluster.

## Evidence
Divergence cluster service=appsync|CreateGraphqlApi|status=200->200|keys=$.graphqlApi.uris.GRAPHQL,$.graphqlApi.uris.REALTIME (verdict: mismatch, expected_status 200, actual_status 200, affected_count 2, owned_by: none, stub_path: none).

Expected (recorded, endpoint-normalised):
  $.graphqlApi.uris.GRAPHQL  = {{uris_graphql}}   -- the https URI on the endpoint the client reached, path /graphql
  $.graphqlApi.uris.REALTIME = {{uris_realtime}}  -- the wss URI on that same endpoint, path /graphql

Actual (emulator):
  $.graphqlApi.uris.GRAPHQL  = 'https://127.0.0.1:36367/graphql'
  $.graphqlApi.uris.REALTIME = 'wss://127.0.0.1:34471/graphql'
  served by the :37351 data listener (per the replay's emulator_detail), i.e. neither announced port is the one serving the call, and the two announced ports differ from each other.

replay detail verbatim:
  $.graphqlApi.uris.REALTIME: value_mismatch (expected '{{uris_realtime}}', got 'wss://127.0.0.1:34471/graphql')
  $.graphqlApi.uris.GRAPHQL: value_mismatch (expected '{{uris_graphql}}', got 'https://127.0.0.1:36367/graphql')

The specific host, ports and apiId above are per-run values and are not themselves the requirement; the requirement is that both URIs address the endpoint the API is served on. No open appsync issue carries this replay key -- the nearest open issues (20261029T200818Z-appsync-apicache-refusal-wording-encryption-flags-and-applied.md, 20261210T040538Z-appsync-type-and-data-source-operations-validate-the.md) concern ApiCache fields and type/data-source validation, not the GraphqlApi uris map.

## Steps to Reproduce
1. Replay fixture appsync-datasource-function-resolver-pipeline, step task#1 (or appsync-source-api-association-auto-merge-reconfigure, step setup#2) against the emulator.
2. POST /v1/apis with a name and authenticationType (CreateGraphqlApi); note the host:port the request was sent to.
3. Read $.graphqlApi.uris.GRAPHQL and $.graphqlApi.uris.REALTIME from the 200 response: both name authorities other than the one the request was just served on, and differ from each other.
4. Connect a GraphQL client to the returned GRAPHQL uri (and a websocket client to REALTIME): nothing is listening there, so the data-plane call fails even though CreateGraphqlApi succeeded.
5. GetGraphqlApi for the same apiId and observe the same uris map echoed back.

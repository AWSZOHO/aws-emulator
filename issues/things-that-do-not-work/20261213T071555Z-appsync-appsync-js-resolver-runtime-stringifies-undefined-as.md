Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.js-util-matches-malformed-pattern-returns-undefined
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.js-util-matches-malformed-pattern-returns-undefined|run#15|AssertionError|assert body == {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}}, (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 33d7b3d98c8f69c41e279618c73f49f399b5c91d

# AppSync APPSYNC_JS resolver runtime stringifies undefined as the literal text "undefined" instead of the empty string, so a malformed util.matches pattern answers "undefined:undefined"

> _Note: this issue was identified against the code base at commit `33d7b3d98c8f69c41e279618c73f49f399b5c91d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolver

## Description
Cause 1 of 1: the APPSYNC_JS resolver runtime converts the JavaScript value `undefined` to the 9-character text "undefined" when it is interpolated into a string, where AWS's APPSYNC_JS runtime converts it to the empty string.

AWS: recorded behavior only — the Smithy model describes only the control-plane surface that installs the code (CreateResolver POST /v1/apis/{apiId}/types/{typeName}/resolvers with `runtime` = AppSyncRuntime {name: APPSYNC_JS, runtimeVersion: 1.0.0} and `code` @length 1..32768); nothing in the model specifies the runtime's value semantics. The recording shows two things about that runtime: (a) `util.matches(pattern, value)` called with a malformed regular expression (e.g. "a[c") returns `undefined` and raises no GraphQL error — `typeof` the result is "undefined" and the response carries no `errors` member; and (b) interpolating that `undefined` into a template literal (`` `${typeof v}:${v}` ``) renders it as the EMPTY STRING. A resolver whose Query.malformed field returns that template therefore answers, with HTTP 200 and no `errors`:
    {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}}
where the well-formed sibling (pattern "a.c" against "abc") is the control that proves the runtime is otherwise live. The fixed text here is the resolver's own template; the only requirement is that `undefined` contributes nothing to the string, while a real boolean contributes "true"/"false".

Emulator: the same request returns HTTP 200 with
    {"data": {"wellFormed": "boolean:true", "malformed": "undefined:undefined"}}
The `typeof` leg is already correct ("undefined"), and the control field is correct, so `util.matches` itself does return `undefined` for a malformed pattern and the defect is purely the runtime's value-to-string conversion: the undefined value stringifies to the literal word "undefined" rather than "".

Why: every APPSYNC_JS resolver that builds a string out of a value that may be absent — util.matches on a client-supplied pattern, an optional `ctx.args` member, a missing `ctx.source` field, an unset `ctx.stash` entry — emits the literal word "undefined" where AWS emits nothing. Clients get that text baked into whatever the resolver composes: DynamoDB partition/sort keys and filter expressions, HTTP data-source paths and query strings, composed display strings and log lines. Guards written against AWS (`if (!s)`, `s === ''`, `s.length === 0`) take the opposite branch because a 9-character truthy string arrives instead of an empty one, so a resolver that AWS treats as "no value" silently writes or queries a key literally containing "undefined".

Fix: the APPSYNC_JS resolver evaluator's JS value→string conversion (the ToString/template-literal-interpolation path) in the appsync data-plane resolver runtime, so an `undefined` operand contributes the empty string on interpolation while `typeof` continues to report "undefined". Not `util.matches` and not the control-plane CreateResolver handler, both of which already behave correctly here. No open appsync issue covers the JS runtime's value-stringification: the nearest neighbours (20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad.md, 20261029T174359Z-appsync-evaluatemappingtemplate-stub.md) are control-plane error codes and an EvaluateMappingTemplate stub, neither of which touches the served resolver's output value.

Traces: appsync.js-util-matches-malformed-pattern-returns-undefined (data-plane POST to the API's GRAPHQL URI with x-api-key, two sibling Query fields on a NONE data source).

## Evidence
Check appsync.js-util-matches-malformed-pattern-returns-undefined, assertion at line 133:
  assert body == {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}}
  AssertionError: the query answered {"data": {"wellFormed": "boolean:true", "malformed": "undefined:undefined"}}

Expected (AWS): HTTP 200, body {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}}, no `errors` member.
Actual (emulator): HTTP 200, body {"data": {"wellFormed": "boolean:true", "malformed": "undefined:undefined"}}.

Resolver code installed on both fields (pattern differs per field):
  import { util } from '@aws-appsync/utils';
  export function request(ctx) { return { payload: null }; }
  export function response(ctx) {
    const verdict = util.matches("a[c", 'abc');   // "a.c" for the wellFormed sibling
    return `${typeof verdict}:${verdict}`;
  }

The divergence is isolated to the second interpolation: `typeof verdict` matches AWS exactly ("undefined"), and the well-formed sibling matches exactly ("boolean:true"), so the only wrong token is the stringification of the `undefined` value ("undefined" vs "").

## Steps to Reproduce
1. appsync CreateGraphqlApi(name=<unique>, authenticationType=API_KEY); note graphqlApi.uris.GRAPHQL and apiId.
2. CreateApiKey(apiId) and keep the key id for the x-api-key header.
3. StartSchemaCreation(apiId, definition="type Query { wellFormed: String, malformed: String }\nschema { query: Query }\n") and poll GetSchemaCreationStatus until SUCCESS.
4. CreateDataSource(apiId, name="local", type="NONE").
5. CreateResolver twice with runtime={name: APPSYNC_JS, runtimeVersion: "1.0.0"}, dataSourceName="local", typeName="Query":
   - fieldName="wellFormed", code calling util.matches("a.c", 'abc')
   - fieldName="malformed", code calling util.matches("a[c", 'abc')
   each resolver's response() returning the template literal `${typeof verdict}:${verdict}`.
6. POST {"query":"query { wellFormed malformed }"} to the GRAPHQL URI with Content-Type: application/json and x-api-key: <key>.
7. Observe the response body. AWS: {"data":{"wellFormed":"boolean:true","malformed":"undefined:"}}. Emulator: the malformed field is "undefined:undefined" — the undefined value renders as the literal word instead of the empty string.

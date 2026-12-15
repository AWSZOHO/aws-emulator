Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb

# A 2009-04-15 query request whose SigV4 header credential fails verification is refused in the modelled restJson1 JSON envelope, the one document the crate says this wire's client cannot read

_Filed: 2026-12-15T10:56:16Z_
_Operation: GetExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`EmulatedService::override_operation` routes a request of the unmodelled Amazon SimpleDB 2009-04-15 API to one of two surfaces: `SignatureVersion2Surface` when `owns_authentication_of` holds (the request carries its credential among its own parameters, or carries none at all), and `SimpleDbQueryApi` — whose `auth_schemes()` names SigV4, so the ROUTER verifies the credential — when the request presents an `Authorization` header.

The crate states one rule for refusals on this wire, and states WHY: a refusal has to be this API's own `<Response><Errors><Error>` XML document, because a client of this wire parses every answer with the query/XML parser, so the modelled surface's JSON document "its parser rejects" and "the error code never reaches the client at all". That is exactly the reason the crate gives for routing a request carrying NO credential to the SigV2 surface rather than letting the router refuse it.

The sibling case is left on the other side of that rule: a 2009-04-15 request that DOES carry an `Authorization` header whose credential does not verify is refused by the router, and — by the crate's own sentence — "a refusal of its credential is the router's own, in this service's modelled envelope, not this API's error document". This service answers `restJson1` (OPERATIONS.md: "**Protocol:** `restJson1`"), so that refusal is the JSON `__type` document the crate's own test suites assert must never appear on this wire. The handler comment admits the gap in those words ("re-rendering the router's own credential refusals on this wire is its own gap") and justifies it with "A conforming client of the 2009-04-15 API presents no such header" — yet this crate's OWN harness for this very API signs its 2009-04-15 requests with exactly such a header (`tests/all/simpledb_query_api.rs:58-64` adds `authorization: AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/.../sdb/aws4_request`), so the path is the one the crate's own client of this API takes.

Nothing new has to be invented to close it: the crate already holds the renderer (`envelope::error_response`) and the surface seam that uses it for the credential-less case.

## Evidence

The rule and its reason, stated for the credential-less case — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/signature_version_2.rs:26-31:
```
//! A request of this API presenting NO credential at all is this surface's too
//! ([`owns_authentication_of`]): its credential could only have travelled among its
//! parameters, where the router's authenticator cannot look, and the refusal it is owed is
//! this API's own error document for an unauthenticated call. Rendering that refusal in the
//! modelled surface's JSON envelope would hand a client of this wire a document its parser
//! rejects, so the error code never reaches the client at all.
```
The admitted exception, in the same file — src/service/sdb_query_api/signature_version_2.rs:110-115:
```
/// The limit of that: a request of this API that DOES present a header credential is the
/// router's, verified under the scheme it presents as every modelled operation of this
/// service is — so a refusal of its credential is the router's own, in this service's
/// modelled envelope, not this API's error document. A conforming client of the 2009-04-15
/// API presents no such header; re-rendering the router's own credential refusals on this
/// wire is its own gap.
```
The routing seam that sends such a request to the SigV4-verified surface — src/service.rs:172-178:
```
        if sdb_query_api::addresses_query_api(req) {
            if sdb_query_api::signature_version_2::owns_authentication_of(req) {
                return Some(&self.sdb_query_api_signature_version_2);
            }
            return Some(&self.sdb_query_api);
        }
        None
```
and the schemes that surface declares — src/service/sdb_query_api.rs:118: `const QUERY_API_AUTH_SCHEMES: &[&str] = &[::emulator_server::aws_credentials::SIGV4_SCHEME];`, with `owns_authentication_of` handing the request to the router as soon as the header exists — signature_version_2.rs:119-121:
```
pub fn owns_authentication_of(req: &RtRequest) -> bool {
    presents_its_own_credential(req) || req.headers().get(AUTHORIZATION_HEADER).is_none()
}
```
The protocol that refusal is rendered in — services/service-com-amazonaws-simpledbv2-simpledbv2/OPERATIONS.md:10: "- **Protocol:** `restJson1`".
The crate's own clients of this API DO present that header — tests/all/simpledb_query_api.rs:58-64:
```
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/20260101/{REGION}/sdb/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
```
Test coverage of the rule, which covers only the two cases routed to the SigV2 surface and never a failing header credential: tests/all/sdb_unauthenticated_query_request.rs:99-107 asserts `!body.contains("__type")` and `body.contains("<Response><Errors><Error>")` for a request presenting NO credential, and tests/all/sdb_signature_version_2_reached_endpoint.rs:9-11 states "every refusal of such a request is that API's own query XML error document (`<Response><Errors><Error><Code>…`), never a JSON `__type` document of the modelled `/v2/*` surface" for requests signed with Signature Version 2.

## Steps to Reproduce

1. Build the assembled router with request authentication ON (the crate's `simpledb_query_api::authenticating_emulator`), which publishes one access key pair.
2. Send a 2009-04-15 request to `POST "/"` with `content-type: application/x-www-form-urlencoded`, body `Action=CreateDomain&Version=2009-04-15&DomainName=header-signed`, and an `Authorization: AWS4-HMAC-SHA256 Credential=.../sdb/aws4_request, SignedHeaders=host, Signature=0000` header whose signature does not verify — i.e. exactly the request shape `tests/all/simpledb_query_api.rs:48-71` builds, against an emulator that actually verifies credentials.
3. `addresses_query_api` accepts it (root path + `Action`), `owns_authentication_of` is false (the header exists and no credential travels in the parameters), so `override_operation` hands it to `SimpleDbQueryApi`, whose `auth_schemes()` is SigV4 and whose credential refusal is therefore the router's.
4. Observe the refusal is rendered in this service's modelled restJson1 envelope (a JSON document carrying `__type`), not this API's `<Response><Errors><Error><Code>…` text/xml document — the outcome signature_version_2.rs:110-115 states and signature_version_2.rs:26-31 says a client of this wire cannot read.
5. Compare with the same emulator's answer to the credential-less variant (drop the `Authorization` header): HTTP 403 with `<Response><Errors><Error><Code>MissingAuthenticationToken</Code>…` as text/xml, per tests/all/sdb_unauthenticated_query_request.rs:83-126.

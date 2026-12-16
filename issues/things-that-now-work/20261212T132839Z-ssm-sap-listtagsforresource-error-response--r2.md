Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 83d83e5074944ffc6f61e4e3d70730b54c3d16b7

# The tagging routes' synthetic InternalFailure body spells its member `message`, breaking the crate's own "one member name whichever refusal of this service it got" rule

_Filed: 2026-12-12T13:28:39Z_
_Operation: ListTagsForResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `83d83e5074944ffc6f61e4e3d70730b54c3d16b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three `/tags/{resourceArn}` operations (`ListTagsForResource`, `TagResource`, `UntagResource`) are the only handlers of this crate that answer through the synthetic error channel in `src/scaffolded.rs`: a missing resource through `Scaffolded::not_found` and an unreachable store through `Scaffolded::internal_failure`.

`scaffolded.rs` states, at the synthetic `NotFoundException`, the rule it chose that shape's member spelling by: the member is `Message`, as every error shape this service's model declares spells it, "so a client reads one member name whichever refusal of this service it got".

The synthetic `InternalFailure` shape in the same file — reached by the same three handlers — spells its member `message` (lower case) instead, and the lower-case spelling is what a restJson1 body carries (`with_xml_name("Message")` only redirects the XML protocols, and this service speaks restJson1). So on one route a 404 answers `{"Message": "Resource was not found"}` while a 500 answers `{"message": "the ssm-sap store is unavailable"}` — two member names for refusals of one service, which is exactly what the quoted rule forbids. The synthetic `ValidationException` in that file carries the same lower-case spelling (no handler of this crate reaches it today).

Nothing else in the crate diverges: every modelled error this service answers (`ValidationException`, `ConflictException`, `ResourceNotFoundException`, `InternalServerException`, `UnauthorizedException`) carries `Message`, and so does the synthetic not-found shape.

## Evidence

The rule, at the synthetic not-found shape — services/service-com-amazonaws-ssmsap-ssmsap/src/scaffolded.rs:244-248:

    /// The `Message` member of the synthetic `NotFoundException` error shape.
    ///
    /// Spelled `Message`, as every error shape this service's model declares spells it
    /// (`smithy_query(query="shape", shape="ResourceNotFoundException")`), so a client reads
    /// one member name whichever refusal of this service it got.

The code that breaks it, in the same file — src/scaffolded.rs:181-192:

    /// The `message` member of the synthetic `InternalFailure` error shape.
    static INTERNAL_FAILURE_MESSAGE: Schema = Schema::new_member(
        ShapeId::from_static(
            "smithy.framework#InternalFailure$message",
            "smithy.framework",
            "message",
        ),
        ShapeType::String,
        "message",
        0,
    )
    .with_xml_name("Message");

and the same lower-case spelling for the synthetic `ValidationException` at src/scaffolded.rs:118-129 (`"smithy.framework#ValidationException$message" ... "message"`).

Both synthetic shapes are reached from the tagging handlers — src/ops/list_tags_for_resource.rs:161-163:

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListTagsForResourceError::internal_failure(crate::state::STORE_UNAVAILABLE_MESSAGE)
        })?;

and src/ops/list_tags_for_resource.rs:185-187:

            return Err(ListTagsForResourceError::not_found(
                crate::state::RESOURCE_NOT_FOUND_MESSAGE,
            ));

(identically at src/ops/tag_resource.rs:168-170 / :198-200 and src/ops/untag_resource.rs:172-174 / :202-205.)

The premise the rule rests on holds: `smithy_query(query="shape", shape="ResourceNotFoundException,ValidationException,InternalServerException,ConflictException,UnauthorizedException")` reports `"members": {"Message": {"target": "String"}}` for every one of this service's error shapes.

Test coverage: tests/all/tagging_error_channel.rs:162-219 (`a_fault_of_the_emulator_is_answered_with_the_cross_service_internal_failure`) drives exactly this 500 over the wire through a `StorelessEngine` router and asserts only the status, the error code and `!message(&reply).is_empty()`. That helper accepts either spelling — tests/all/validation_message_rendering.rs:77-79: `.get("message") ... .or_else(|| reply.body.get("Message")...)` — so no test pins the member name, and correcting it leaves the suite green.

## Steps to Reproduce

1. Mount this service on an engine that holds no store for it, the way tests/all/tagging_error_channel.rs:131-140 does with `StorelessEngine`.
2. Send `GET /tags/arn:aws:ssm-sap:us-east-1:<account>:application/anything` at that router: the reply is HTTP 500 with error code `InternalFailure` and a body whose message member is spelled `message`.
3. Now mount the service on the normal in-memory engine and send `GET /tags/arn:aws:ssm-sap:us-east-1:<account>:application/never-registered`: the reply is HTTP 404 with error code `NotFoundException` and a body whose message member is spelled `Message`.
4. Compare the two bodies: one route of one service answers two different member spellings, although src/scaffolded.rs:244-248 states the spelling was chosen so "a client reads one member name whichever refusal of this service it got".

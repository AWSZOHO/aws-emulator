// SPDX-License-Identifier: CC0-1.0

//! Which call a handler makes is an INVOCATION OF A FUNCTION this emulator then runs — the one
//! call whose wait is another run's work rather than this run's.
//!
//! A handler that invokes a Lambda function synchronously, through the AWS SDK its runtime
//! ships, is blocked until that function has answered. The function it called is RUN by this
//! same emulator, in its own concurrency slot and under its own bounds — its own `Timeout`,
//! its own ceiling on the host time one run may take ([`super::HOST_WAIT_CEILING`]) — so the
//! host time the wait takes is already bounded where it is spent. A caller charged that span a
//! second time, against its own ceiling, makes a chain of nested invocations cost the
//! TOP-LEVEL run the whole chain: past a handful of levels the top of such a chain is given up
//! on for host time before the depth that really bounds it (Lambda's recursive-loop guardrail,
//! `crate::state::recursion`) is reached, so a legitimately bounded chain is never served at
//! all.
//!
//! What a caller DOES spend, on AWS and here, is its own `Timeout`: an invocation waiting for
//! the one it called runs its own span down while it waits ([`super::python::Bounds`] and
//! [`super::node::Bounds`] charge the span there).
//!
//! So what one chain may take of this host stays BOUNDED, by the three bounds that really bound
//! it rather than by one of them spent twice: how DEEP it may go, which is the guardrail's
//! published depth and, before that, the number of runs this process admits at once (one level
//! holds its share of [`super::MAX_CONCURRENT_RUN_MEMORY_MB`] and one of the mount readers for
//! the whole of its run, and a level that finds neither is answered the modelled throttle); how
//! long each LEVEL may take of this host, which is that level's own ceiling; and how long the
//! caller may wait at all, which is its own `Timeout`.
//!
//! The reading is of the CALL — which service and which operation the handler asked for — and
//! of nothing else: no state, no credential and no answer.

/// The SDK token of the service whose invoking operations run a function
/// ([`super::aws_api`]'s token for this service's own model).
const LAMBDA: &str = "lambda";

/// The operations of it that RUN a function and answer what it produced, as this crate's own
/// model names them (`smithy_query(query="list_operations")`): the buffered invocation and the
/// response-streaming one.
const INVOKING_OPERATIONS: [&str; 2] = ["Invoke", "InvokeWithResponseStream"];

/// Whether the call `operation` of `service` names is an invocation of a function this
/// emulator runs and answers — the call whose wait is the invoked run's own host time.
///
/// The names are compared without regard to case, because the name reaching this seam is the
/// one the guest's own client spelled, resolved against the called service's model afterwards.
#[must_use]
pub(super) fn is_a_nested_invocation(service: &str, operation: &str) -> bool {
    service.eq_ignore_ascii_case(LAMBDA)
        && INVOKING_OPERATIONS
            .iter()
            .any(|invoking| operation.eq_ignore_ascii_case(invoking))
}

#[cfg(test)]
mod tests {
    use super::is_a_nested_invocation;

    /// One row per kind of call a handler can make: the two invoking operations of this
    /// service, another operation of it, and another service's operation of the same name.
    #[test]
    fn only_an_invocation_of_a_function_is_one() {
        let rows: &[(&str, &str, &str, bool)] = &[
            ("the buffered invocation", "lambda", "Invoke", true),
            (
                "the response-streaming invocation",
                "lambda",
                "InvokeWithResponseStream",
                true,
            ),
            (
                "the invocation spelled in another case",
                "lambda",
                "invokewithresponsestream",
                true,
            ),
            ("a control-plane read", "lambda", "GetFunction", false),
            (
                "another service's operation of the same name",
                "apigateway",
                "Invoke",
                false,
            ),
        ];
        for (case, service, operation, nested) in rows {
            assert_eq!(
                is_a_nested_invocation(service, operation),
                *nested,
                "case {case:?}: expected {service}.{operation} to be read as nested={nested}"
            );
        }
    }
}

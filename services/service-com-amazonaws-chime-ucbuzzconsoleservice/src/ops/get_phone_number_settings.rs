// SPDX-License-Identifier: CC0-1.0

//! @op GetPhoneNumberSettings
//! Reports the administrator account's own phone number settings: the default outbound
//! calling name the account last had set and the instant that write was made, read from the
//! account setting the Amazon Chime family SHARES
//! ([`::service_common::chime_phone_number_settings::ChimePhoneNumberSettings`], reached
//! through [`crate::state::phone_number_settings`]) — because the Chime SDK Voice model binds
//! these same two routes over it at its own endpoint, and a request that names no family
//! endpoint host is served HERE.
//!
//! Purely reporting: it writes nothing, so two reads answer alike. The operation models no
//! not-found error, so an account that has never had a calling name set is answered the
//! modelled 200 with both optional members ABSENT — an empty document — rather than a
//! failure.
//!
//! Hand-authored rather than scaffolded: the op-stub generator declined this operation
//! because its input is `smithy.api#Unit` (recorded in `src/ops/SKIPPED_STUBS.md`), so it had
//! no handler file and no entry in the service's `operations(...)` allow-list and was answered
//! by the framework's unroutable-operation path — an HTTP 501 that is not one of this
//! operation's modelled outcomes. `build.rs` derives that allow-list from the `//! @op <Name>`
//! header of every `src/ops/*.rs`, so this file is what wires it.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach a store
//! through `crate::state`; never construct an engine in a handler.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetPhoneNumberSettings`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-chime-ucbuzzconsoleservice/smithy-model/com-amazonaws-chime-ucbuzzconsoleservice.json")
//! ```
//!
//! Retrieves the phone number settings for the administrator's AWS account, such as the
//! default outbound calling name.
//!
//! ## Input
//!
//! `smithy.api#Unit` — no members.
//!
//! ## Output
//!
//! * `CallingName` (CallingName, pattern ^$|^[a-zA-Z0-9 ]{2,15}$, @sensitive) — The default
//!   outbound calling name for the account.
//! * `CallingNameUpdatedTimestamp` (Iso8601Timestamp) — The updated outbound calling name
//!   timestamp, in ISO 8601 format.
//!
//! ## Errors
//!
//! * `BadRequestException` (HTTP 400) — The input parameters don't match the service's
//!   restrictions.
//! * `ForbiddenException` (HTTP 403) — The client is permanently forbidden from making the
//!   request.
//! * `ServiceFailureException` (HTTP 500) — The service encountered an unexpected error.
//! * `ServiceUnavailableException` (HTTP 503) — The service is currently unavailable.
//! * `ThrottledClientException` (HTTP 429) — The number of customer requests exceeds the
//!   request rate limit.
//! * `UnauthorizedClientException` (HTTP 401) — The client isn't authorized to request a
//!   resource.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetPhoneNumberSettingsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-chime-ucbuzzconsoleservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation.
#[smithy_macros::operation_error("com.amazonaws.chime#GetPhoneNumberSettings")]
#[derive(Debug)]
pub enum GetPhoneNumberSettingsErrorModeled {
    BadRequestException(BadRequestException),
    ForbiddenException(ForbiddenException),
    ServiceFailureException(ServiceFailureException),
    ServiceUnavailableException(ServiceUnavailableException),
    ThrottledClientException(ThrottledClientException),
    UnauthorizedClientException(UnauthorizedClientException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_phone_number_settings::GetPhoneNumberSettingsError`).
pub type GetPhoneNumberSettingsError =
    crate::scaffolded::Scaffolded<GetPhoneNumberSettingsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so the handler
/// writes `Err(SomeModeledError.into())` rather than naming the wrapper variant.
impl From<GetPhoneNumberSettingsErrorModeled> for GetPhoneNumberSettingsError {
    fn from(modeled: GetPhoneNumberSettingsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetPhoneNumberSettings` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct GetPhoneNumberSettings<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetPhoneNumberSettings<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetPhoneNumberSettings<Eng>
{
    type Input = GetPhoneNumberSettingsInput;
    type Output = GetPhoneNumberSettingsOutput;
    type Error = GetPhoneNumberSettingsError;

    const NAME: &'static str = "GetPhoneNumberSettings";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_PHONE_NUMBER_SETTINGS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_PHONE_NUMBER_SETTINGS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The input is `smithy.api#Unit`, so there is nothing to read from it; `ctx` carries
        // request metadata only, and the signature is verified centrally before dispatch.
        let _ = (&input, ctx);
        let settings = crate::state::phone_number_settings(&*self.engine).ok_or_else(|| {
            GetPhoneNumberSettingsErrorModeled::ServiceFailureException(ServiceFailureException {
                code: Some("ServiceFailure".to_string()),
                message: Some(
                    "the Amazon Chime phone number settings store is unavailable".to_string(),
                ),
            })
        })?;

        // An account with no stored setting has no calling name and no instant one was set
        // at, so BOTH members are absent — the modelled 200 whose body carries neither,
        // rather than a refusal the operation models no error for.
        let store = settings.lock();
        let Some(stored) = store.calling_name() else {
            return Ok(GetPhoneNumberSettingsOutput::default());
        };

        Ok(GetPhoneNumberSettingsOutput {
            calling_name: Some(stored.calling_name.clone()),
            calling_name_updated_timestamp: Some(::aws_smithy_types::DateTime::from(
                stored.updated_at,
            )),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema::serde::SerializableStruct;
    use ::aws_smithy_schema_server::protocol::ServerProtocol;
    use ::aws_smithy_types::date_time::Format;
    use ::aws_smithy_types::DateTime;
    use ::std::time::{Duration, SystemTime};

    /// RULE: the account setting this operation reports is the one the family SHARES, so a
    /// name written through it is the name read back — and an account with no write behind it
    /// reports neither member.
    ///
    /// Asserted on the store itself (the handler's only input beside the request, which
    /// carries no members) over the forms of name the modelled pattern
    /// `^$|^[a-zA-Z0-9 ]{2,15}$` admits; the end-to-end wire path of both endpoints is pinned
    /// by the router suite `chime_account_calling_name_is_one_setting`.
    #[test]
    fn the_shared_setting_is_what_the_read_projects() {
        let mut settings =
            ::service_common::chime_phone_number_settings::ChimePhoneNumberSettings::default();
        assert!(
            settings.calling_name().is_none(),
            "case {:?}: expected no calling name before any write",
            "never written"
        );

        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_730_419_200);
        // Rows: the published length bounds of the pattern, the empty name it admits, and
        // the inner spaces it allows.
        for (case, name) in [
            ("the minimum length 2", "Ab"),
            ("the maximum length 15", "aaaaaaaaaaaaaaa"),
            ("the empty name", ""),
            ("inner spaces", "Acme Support 1"),
        ] {
            settings.set_calling_name(name, at);
            let stored = settings
                .calling_name()
                .unwrap_or_else(|| panic!("case {case:?}: expected a stored calling name"));
            let projected = GetPhoneNumberSettingsOutput {
                calling_name: Some(stored.calling_name.clone()),
                calling_name_updated_timestamp: Some(DateTime::from(stored.updated_at)),
            };
            assert_eq!(
                projected.calling_name.as_deref(),
                Some(name),
                "case {case:?}: expected the stored name, got {:?}",
                projected.calling_name
            );
            assert_eq!(
                projected.calling_name_updated_timestamp,
                Some(DateTime::from(at)),
                "case {case:?}: expected the write's instant, got {:?}",
                projected.calling_name_updated_timestamp
            );
        }
    }

    /// RULE: a timestamp member whose model declares `@timestampFormat("date-time")` is
    /// carried on the JSON wire as an ISO-8601 STRING, never as the epoch-seconds number
    /// `restJson1` defaults to — which is why this service serves the date-time codec at its
    /// protocol seam (`crate::service`).
    ///
    /// The rows differ along whether the instant falls on the second, the dimension the
    /// rendering generalises over.
    #[test]
    fn the_updated_name_timestamp_is_carried_as_an_iso8601_string() {
        let protocol = ::service_common::date_time_json::DateTimeRestJson::new();
        for (case, instant) in [
            ("on the second", DateTime::from_secs(1_730_419_200)),
            ("off the second", DateTime::from_secs_f64(1_730_419_200.25)),
        ] {
            let answered = GetPhoneNumberSettingsOutput {
                calling_name: Some("Acme Support".to_string()),
                calling_name_updated_timestamp: Some(instant),
            };
            let response = protocol
                .serialize_output(
                    &answered as &dyn SerializableStruct,
                    &GetPhoneNumberSettingsOutput::SCHEMA,
                    "GetPhoneNumberSettings",
                    200,
                )
                .unwrap_or_else(|error| panic!("case {case:?}: the codec must serialize it ({error})"));
            let bytes = response
                .body()
                .bytes()
                .expect("the codec answers an in-memory body")
                .to_vec();
            let body: ::serde_json::Value = ::serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: the codec must answer JSON ({error}): {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            });
            let carried = body["CallingNameUpdatedTimestamp"].clone();
            let text = carried.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a date-time string, got {carried}")
            });
            assert!(
                DateTime::from_str(text, Format::DateTime).is_ok(),
                "case {case:?}: expected {text:?} to parse as ISO-8601"
            );
        }
    }
}

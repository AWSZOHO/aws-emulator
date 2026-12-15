// SPDX-License-Identifier: CC0-1.0

//! How this service states a request whose caller request authentication refused, before any
//! handler of it ran.
//!
//! The framework verifies the signature of every signed request and hands the service the
//! STRUCTURAL verdict `Refusal::Unauthenticated`, which says that authentication refused the
//! caller and nothing else: not which credential it refused, and not what was wrong with it.
//! To a caller that is one failure — the credential the request presented is not one this
//! emulator holds as a valid one — and EC2 Instance Connect declares an error for exactly
//! that failure, on every operation it serves: `AuthException`, "Either your AWS credentials
//! are not valid or you do not have access to the EC2 instance."
//! (`smithy_query(query="doc",shape="AuthException")`, listed among this service's common
//! errors by `smithy_query(query="digest")`).
//!
//! Both handlers already answer that shape when the identity store does not hold the
//! request's credential as a valid one
//! ([`crate::state::authorization::Refusal::InvalidCredential`], whose sentence is the one
//! below), so stating the pre-handler refusal with the same shape is what keeps the error
//! code a client branches on from depending on WHICH layer caught the failure — the rule the
//! sibling arm of the same `match` states for a request that breaks the model's own rules.
//!
//! What stays with the layer that answered is the STATUS, as it does on AWS: a refusal taken
//! before any handler ran keeps the 403 the protocol gives an authentication failure — which
//! is also the status the model declares for this shape (`@httpError` 403) — while an error a
//! HANDLER of this service raises goes through [`crate::scaffolded::client_error_status`],
//! the 400 this service's own client errors are answered with.
//!
//! The error code is read off the model's shape rather than written out here, so the code
//! this seam names cannot drift from the shape the handlers construct.

use smithy_server_runtime::Refused;

use crate::ops::types::AuthException;
use crate::state::authorization::INVALID_CREDENTIAL_MESSAGE;

/// This service's statement of a request authentication refused: the modelled `AuthException`,
/// carrying the sentence the model documents for it.
///
/// The framework writes the code and the sentence into its own refusal envelope and keeps the
/// status the protocol gives the refusal (403); the shape itself cannot be serialized from
/// here, because the hook chooses a code and a sentence rather than a body (the sibling
/// `modelled_refusal` module reshapes the refusals it can).
pub(crate) fn refused_authentication() -> Refused {
    Refused {
        code: AuthException::shape_name().to_string(),
        message: INVALID_CREDENTIAL_MESSAGE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::{MultiServiceRouter, Refusal, Refused, Service};

    use crate::state::{Instance, InstanceState, SERIAL_CONSOLE_PORT};

    /// The `X-Amz-Target` values this service's wire protocol names its operations by
    /// (`OPERATIONS.md`: `AWSEC2InstanceConnectService.<OperationName>`).
    const SEND_SSH: &str = "AWSEC2InstanceConnectService.SendSSHPublicKey";
    const SEND_SERIAL: &str = "AWSEC2InstanceConnectService.SendSerialConsoleSSHPublicKey";

    /// The Region every call below is signed for, and the host it is addressed to.
    const REGION: &str = "us-east-1";

    /// An access key id this emulator holds no secret for: nothing minted it and nothing
    /// created it, so the authentication layer can resolve no secret to verify against.
    const UNKNOWN_KEY_ID: &str = "AKIDEXAMPLE";

    /// An `x-amz-date` far outside the 15 minutes the verifier accepts. A constant, so the
    /// row does not depend on how fast the host runs.
    const STALE_AMZ_DATE: &str = "20200101T000000Z";

    /// The instance every served row pushes at: running and Nitro, so neither operation is
    /// refused for the instance itself.
    const INSTANCE_ID: &str = "i-0a1b2c3d4e5f60718";

    /// The zone that instance sits in.
    const ZONE: &str = "us-east-1a";

    /// The OS user every `SendSSHPublicKey` below pushes for.
    const OS_USER: &str = "ec2-user";

    /// The sentence the model documents for `AuthException`
    /// (`smithy_query(query="doc",shape="AuthException")`), which is what every refusal
    /// below must carry.
    const AUTH_EXCEPTION_MESSAGE: &str =
        "Either your AWS credentials are not valid or you do not have access to the EC2 instance.";

    /// How a caller presented the credential it signed with — one row per way request
    /// authentication can refuse a request, each of which the framework's own layer names
    /// differently (an unresolvable key id, a signature that does not match, a request signed
    /// outside the accepted window, a presigned URL whose validity has run out).
    #[derive(Debug, Clone, Copy)]
    enum Presented {
        UnknownKeyId,
        WrongSignature,
        OutsideTheTimeWindow,
        ExpiredPresignedUrl,
    }

    /// Key material satisfying the modelled `SSHPublicKey` length (80..4096).
    fn ssh_key() -> String {
        format!("ssh-ed25519 {} probe@emulator", "A".repeat(80))
    }

    /// `at` in the `YYYYMMDD'T'HHMMSS'Z'` form SigV4 carries in `x-amz-date`, built from the
    /// timestamp type the workspace already renders instants with.
    fn amz_date(at: SystemTime) -> String {
        let seconds = at
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs();
        let rendered = ::aws_smithy_types::DateTime::from_secs(
            i64::try_from(seconds).expect("an instant this century"),
        )
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a formattable instant");
        rendered
            .chars()
            .filter(|c| *c != '-' && *c != ':')
            .collect()
    }

    /// The error code an awsJson1_1 error envelope carries in `__type`, or `""` for a body
    /// that carries none (a success).
    fn error_code(body: &Value) -> String {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `message` an error envelope carries, or `""`.
    fn message(body: &Value) -> String {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// One emulator: a shared engine with only this service mounted, and request
    /// authentication either on or off — the one thing the two tables below differ in.
    struct Emulator {
        engine: Arc<engine::InMemoryEngine>,
        router: MultiServiceRouter,
    }

    impl Emulator {
        fn new(request_authentication: bool) -> Self {
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let mut router = MultiServiceRouter::new();
            router.set_request_authentication(request_authentication);
            router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
            Self { engine, router }
        }

        /// The access key id this emulator process publishes — the one credential whose
        /// secret the authentication layer can resolve.
        fn published_key_id() -> String {
            ::emulator_server::SigV4Authenticator::for_this_process()
                .access_key_id
                .clone()
        }

        /// Register the running, Nitro instance the served rows push at, and turn the
        /// account's serial-console access on, which is what EC2's
        /// `EnableSerialConsoleAccess` does.
        fn register_the_instance(&self) {
            let state = crate::state::service_state(&*self.engine)
                .expect("the service state must be reachable");
            let mut guard = state.lock();
            guard.register_instance(Instance::new(
                INSTANCE_ID,
                ZONE,
                "m5.large",
                InstanceState::Running,
                /* serial_console_supported */ true,
            ));
            guard.serial_console_access_enabled = true;
        }

        /// One push at `target`, with the credential presented as `presented` says.
        async fn push(&self, presented: Presented, target: &str) -> (u16, Value) {
            let body = if target == SEND_SSH {
                json!({
                    "InstanceId": INSTANCE_ID,
                    "InstanceOSUser": OS_USER,
                    "SSHPublicKey": ssh_key(),
                })
            } else {
                json!({
                    "InstanceId": INSTANCE_ID,
                    "SerialPort": SERIAL_CONSOLE_PORT,
                    "SSHPublicKey": ssh_key(),
                })
            };
            let response = self.router.dispatch(request(presented, target, &body)).await;
            let status = response.status().as_u16();
            let parsed: Value = if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            };
            (status, parsed)
        }
    }

    /// The request a caller sends for `presented`: the SigV4 credential scope always names
    /// this service's signing name, so the router claims every row for this service and the
    /// only thing that differs is what the authentication layer can make of the credential.
    fn request(presented: Presented, target: &str, body: &Value) -> http::Request<Bytes> {
        let now = amz_date(SystemTime::now());
        let scope_date = |date: &str| date.split('T').next().unwrap_or(date).to_string();
        let builder = http::Request::builder()
            .method("POST")
            .header("host", format!("ec2-instance-connect.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target);
        let builder = match presented {
            Presented::ExpiredPresignedUrl => builder.uri(format!(
                "/?X-Amz-Algorithm=AWS4-HMAC-SHA256\
                 &X-Amz-Credential={UNKNOWN_KEY_ID}%2F{date}%2F{REGION}%2Fec2-instance-connect\
                 %2Faws4_request&X-Amz-Date={STALE_AMZ_DATE}&X-Amz-Expires=60\
                 &X-Amz-SignedHeaders=host&X-Amz-Signature=00",
                date = scope_date(STALE_AMZ_DATE),
            )),
            header_signed => {
                let (key_id, signed_at) = match header_signed {
                    Presented::UnknownKeyId => (UNKNOWN_KEY_ID.to_string(), now),
                    Presented::OutsideTheTimeWindow => {
                        (Emulator::published_key_id(), STALE_AMZ_DATE.to_string())
                    }
                    _ => (Emulator::published_key_id(), now),
                };
                builder
                    .uri("/")
                    .header("x-amz-date", signed_at.clone())
                    .header(
                        "authorization",
                        format!(
                            "AWS4-HMAC-SHA256 Credential={key_id}/{date}/{REGION}/\
                             ec2-instance-connect/aws4_request, \
                             SignedHeaders=host;x-amz-date;x-amz-target, Signature=00",
                            date = scope_date(&signed_at),
                        ),
                    )
            }
        };
        builder
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request")
    }

    /// RULE: a request this service does not serve because its caller was not authenticated
    /// is answered with the error this service's model declares for a credential that is not
    /// valid — `AuthException`, carrying the sentence the model documents for it — whatever
    /// the authentication layer found wrong with the credential, and whichever operation was
    /// addressed. The code a client branches on is the one failure's, not the layer's.
    ///
    /// The rows span what the rule generalises over: the operation (both of them) and HOW the
    /// credential failed to verify — a key id nothing minted, a signature that does not match
    /// the published credential's secret, a request signed outside the accepted window, and a
    /// presigned URL whose validity has run out. The framework words those four refusals with
    /// four different codes of its own.
    #[tokio::test]
    async fn an_unauthenticated_caller_is_refused_with_the_modelled_auth_exception() {
        let emulator = Emulator::new(/* request_authentication */ true);
        emulator.register_the_instance();
        let presentations = [
            Presented::UnknownKeyId,
            Presented::WrongSignature,
            Presented::OutsideTheTimeWindow,
            Presented::ExpiredPresignedUrl,
        ];
        for target in [SEND_SSH, SEND_SERIAL] {
            for presented in presentations {
                let case = format!("{target} with {presented:?}");
                let (status, answer) = emulator.push(presented, target).await;
                assert_eq!(
                    error_code(&answer),
                    "AuthException",
                    "case {case:?}: expected the modelled AuthException, got {answer}"
                );
                assert_eq!(
                    message(&answer),
                    AUTH_EXCEPTION_MESSAGE,
                    "case {case:?}: expected the sentence the model documents for \
                     AuthException, got {answer}"
                );
                assert_eq!(
                    status, 403,
                    "case {case:?}: expected the 403 an authentication refusal keeps, got \
                     {status} {answer}"
                );
            }
        }
    }

    /// The same four presentations, with request authentication OFF: nothing verifies the
    /// signature, so every one of them reaches the handler and the push is served. Without
    /// this the table above would also pass against a service that answered `AuthException`
    /// to everything.
    #[tokio::test]
    async fn the_same_requests_are_served_once_nothing_verifies_the_signature() {
        let emulator = Emulator::new(/* request_authentication */ false);
        emulator.register_the_instance();
        for target in [SEND_SSH, SEND_SERIAL] {
            for presented in [
                Presented::UnknownKeyId,
                Presented::WrongSignature,
                Presented::OutsideTheTimeWindow,
                Presented::ExpiredPresignedUrl,
            ] {
                let case = format!("{target} with {presented:?}");
                let (status, answer) = emulator.push(presented, target).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the push to be served, got {status} {answer}"
                );
                assert_eq!(
                    answer.get("Success").and_then(Value::as_bool),
                    Some(true),
                    "case {case:?}: expected a served push to report success, got {answer}"
                );
            }
        }
    }

    /// The seam states the two refusal classes this service models an error for as the two
    /// DIFFERENT shapes the model declares for them: a caller that was not authenticated as
    /// `AuthException`, and a request that breaks the model's own rules as
    /// `InvalidArgsException` — so the rewording above did not fold one into the other.
    #[test]
    fn each_refusal_class_is_stated_as_the_shape_the_model_declares_for_it() {
        let service = crate::EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        let violations = vec![
            crate::state::instance_os_user_violation("-not-a-user")
                .expect("the value breaks the member's modelled pattern"),
        ];
        let rows: [(&str, Refusal, &str); 2] = [
            (
                "a caller request authentication refused",
                Refusal::Unauthenticated,
                "AuthException",
            ),
            (
                "a value the model's own rules refuse",
                Refusal::Invalid(violations),
                "InvalidArgsException",
            ),
        ];
        for (case, refusal, expected) in rows {
            let stated: Option<Refused> = service.override_refusal(&refusal);
            let code = stated.as_ref().map(|refused| refused.code.as_str());
            assert_eq!(
                code,
                Some(expected),
                "case {case:?}: expected the modelled {expected}, got {stated:?}"
            );
        }
    }

    /// The sentence the authentication refusal carries is the one the model documents for
    /// `AuthException`, which is the same sentence the handlers answer an invalid credential
    /// with: one failure, one wording, whichever layer caught it.
    #[test]
    fn the_authentication_refusal_carries_the_modelled_sentence() {
        let stated = super::refused_authentication();
        assert_eq!(
            stated.message, AUTH_EXCEPTION_MESSAGE,
            "expected the sentence the model documents for AuthException, got {:?}",
            stated.message
        );
        assert_eq!(
            stated.message,
            crate::state::authorization::INVALID_CREDENTIAL_MESSAGE,
            "expected the sentence the handlers answer an invalid credential with, got {:?}",
            stated.message
        );
    }
}

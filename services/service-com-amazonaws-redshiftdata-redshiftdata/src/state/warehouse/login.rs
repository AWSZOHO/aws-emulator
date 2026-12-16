// SPDX-License-Identifier: CC0-1.0

//! Whether the data warehouse AUTHENTICATES the credentials a request's SECRET
//! holds — asked of the warehouse itself, which is the only thing that knows.
//!
//! A request that authorizes with Secrets Manager hands the Data API a secret
//! which "contains credentials to connect to the database you specify"
//! (`ListTables$SecretArn` and every other operation that takes one), so the
//! call is a database CONNECTION made with that user name and that password. A
//! pair the warehouse does not authenticate never opens a connection at all:
//! the backend ends the attempt with its own fatal line, and the Data API
//! answers the caller with that line as an invalid request — the same way a
//! connection to a database the warehouse has none of is answered
//! ([`super::absent_database_message`]).
//!
//! This emulator does not hold the password: the warehouse's own control plane
//! does, and it never publishes it. What it DOES publish is the endpoint the
//! warehouse answers connections at (`Cluster$Endpoint`, `Workgroup$endpoint`),
//! and that endpoint authenticates a login against the credentials its owner
//! holds — so the question is put where the answer is. The login is presented on
//! that endpoint over the protocol an Amazon Redshift warehouse speaks, through
//! the register of planes an IN-PROCESS client of this emulator reaches
//! ([`::service_common::dialable_data_planes`]): no socket is opened, no name is
//! resolved and nothing leaves this process. The refusal the caller is answered
//! with is the backend's own — its severity and its sentence, as the backend
//! wrote them — and never a sentence composed here.
//!
//! Nothing is decided from silence. The login is judged ONLY when every part of
//! the question is known: a secret this emulator read a value for, a warehouse
//! whose owner reported the administrator it was created with, and an endpoint
//! of that warehouse that answers. And it is judged only for the account the
//! warehouse's own control plane created it with — the one account the warehouse
//! itself authenticates a password for — because a database user a STATEMENT
//! created lives in the database this service runs statements on, which the
//! warehouse's endpoint holds no record of and therefore cannot judge. Every
//! other case leaves the call where it was: admitted, as it is today.

use ::service_common::dialable_data_planes::DialablePlanes;
use ::tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::{TargetFacts, WarehouseEndpoint};
use crate::state::Connection;

/// What the warehouse answered about the credentials one request's secret holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretLogin {
    /// Nothing was established: there is no secret, no value was read for it,
    /// the warehouse's owner reported no administrator or no endpoint, or the
    /// endpoint answered something that is not a verdict on the credentials. The
    /// call is served as it would be with no secret at all.
    Undecided,
    /// The warehouse opened a connection for the credentials.
    Admitted,
    /// The warehouse refused them, carrying the fatal line it ended the
    /// connection attempt on.
    Refused(String),
}

/// How long the login attempt is given before the question is left undecided.
///
/// The exchange is in-process and answers in microseconds, so this is purely a
/// backstop: an endpoint that never answers must not hold a request open, and a
/// request is never refused because an answer was slow.
const LOGIN_BUDGET: ::std::time::Duration = ::std::time::Duration::from_secs(10);

/// How many protocol messages the attempt reads before giving up, so a peer that
/// keeps writing cannot spin this exchange.
const MAX_LOGIN_MESSAGES: usize = 32;

/// The largest message body the attempt reads. The messages of a login are a few
/// hundred bytes; anything past this is not an answer to it.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// The protocol version the startup message asks for: PostgreSQL 3.0, the
/// version an Amazon Redshift endpoint speaks (major 3, minor 0).
const PROTOCOL_VERSION_3: i32 = 196_608;

/// The startup parameter naming the account a login is for.
const USER_PARAMETER: &str = "user";

/// `AuthenticationOk`: the login was accepted.
const AUTHENTICATION_OK: i32 = 0;

/// `AuthenticationCleartextPassword`: the server asks for the password itself,
/// which is what a Redshift endpoint asks a password login for.
const AUTHENTICATION_CLEARTEXT_PASSWORD: i32 = 3;

/// The `SQLSTATE` CLASS of a login the server would not accept the credentials
/// of: class 28, `invalid_authorization_specification` and `invalid_password`
/// (PostgreSQL's "Appendix A. Error Codes", which Amazon Redshift's wire
/// carries). Only a refusal of this class is a verdict on the credentials — one
/// of any other class says something about the connection instead, and decides
/// nothing here.
const AUTHENTICATION_FAILURE_CLASS: &str = "28";

/// Ask the warehouse `facts` describes whether it authenticates the credentials
/// the secret of `connection` holds.
///
/// [`SecretLogin::Refused`] carries the line the backend ended the attempt on,
/// which the caller is answered with; every other verdict leaves the call to be
/// served as it would be without a secret (see the module docs).
pub async fn authenticate_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    connection: &Connection,
    facts: &TargetFacts,
) -> SecretLogin {
    let (Some(secret_arn), Some(admin_user), Some(endpoint)) = (
        connection.secret_arn.as_deref(),
        facts.admin_user.as_deref(),
        facts.endpoint.as_ref(),
    ) else {
        return SecretLogin::Undecided;
    };
    // Read on EVERY call, never cached: a secret whose value has been corrected
    // authenticates the very next call, and one that has been rotated away stops
    // authenticating it.
    let region = super::request_region(ctx);
    let Some(credentials) =
        crate::state::secret_user::secret_credentials(ctx, secret_arn, &region).await
    else {
        return SecretLogin::Undecided;
    };
    if credentials.username.is_empty() || credentials.username != admin_user {
        return SecretLogin::Undecided;
    }
    attempt_login(
        engine,
        endpoint,
        &credentials.username,
        &credentials.password,
    )
    .await
}

/// Present `user` and `password` at `endpoint` and report what the warehouse
/// answered.
async fn attempt_login<Eng: Send + Sync + 'static>(
    engine: &Eng,
    endpoint: &WarehouseEndpoint,
    user: &str,
    password: &str,
) -> SecretLogin {
    let Some(dialed) = DialablePlanes::of(engine)
        .and_then(|planes| planes.dialable(&endpoint.host, endpoint.port))
    else {
        // The warehouse publishes an endpoint this emulator does not serve, so
        // there is nothing to present the login to.
        return SecretLogin::Undecided;
    };
    let exchange = async {
        let mut conn = dialed.plane.dial(None).await.ok()?;
        present_login(&mut conn, user, password).await
    };
    match ::tokio::time::timeout(LOGIN_BUDGET, exchange).await {
        Ok(Some(verdict)) => verdict,
        Ok(None) | Err(_) => {
            ::tracing::debug!(
                "the warehouse's endpoint did not answer the login a request's secret holds, so \
                 whether it authenticates those credentials is not established"
            );
            SecretLogin::Undecided
        }
    }
}

/// Run the login exchange on `stream`: the startup message, the password the
/// server asks for, and the verdict it answers with.
///
/// `None` when the exchange produced no verdict at all — a stream that ended, a
/// message that could not be read, or an authentication method this login cannot
/// answer.
///
/// The startup names the ACCOUNT and no database: what is being established is
/// whether the warehouse authenticates these credentials, and the database a
/// Data API call reads is resolved against that warehouse's own catalogue
/// (`super::TargetFacts`) rather than by this connection.
async fn present_login<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    user: &str,
    password: &str,
) -> Option<SecretLogin> {
    let mut body = Vec::new();
    body.extend_from_slice(&PROTOCOL_VERSION_3.to_be_bytes());
    put_cstring(&mut body, USER_PARAMETER);
    put_cstring(&mut body, user);
    body.push(0);
    let mut startup = Vec::new();
    startup.extend_from_slice(&i32::try_from(body.len() + 4).ok()?.to_be_bytes());
    startup.extend_from_slice(&body);
    stream.write_all(&startup).await.ok()?;
    stream.flush().await.ok()?;

    for _ in 0..MAX_LOGIN_MESSAGES {
        let (kind, body) = read_message(stream).await?;
        match kind {
            // AuthenticationRequest.
            b'R' => {
                let code = i32::from_be_bytes(body.get(..4)?.try_into().ok()?);
                match code {
                    AUTHENTICATION_OK => return Some(admitted(stream).await),
                    AUTHENTICATION_CLEARTEXT_PASSWORD => {
                        let mut message = Vec::new();
                        put_cstring(&mut message, password);
                        send(stream, b'p', &message).await?;
                    }
                    // A method this login cannot answer, which says nothing
                    // about the credentials.
                    _ => return None,
                }
            }
            // ErrorResponse: the attempt ended, in the backend's own words.
            b'E' => return Some(refusal(&body)),
            // ReadyForQuery: the session is open.
            b'Z' => return Some(admitted(stream).await),
            // ParameterStatus, BackendKeyData and anything else the server sends
            // on the way to one of the three answers above.
            _ => {}
        }
    }
    None
}

/// The warehouse authenticated the credentials: the connection it opened is
/// ENDED at once, because what the Data API needed from it was the answer.
async fn admitted<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) -> SecretLogin {
    // Terminate, which is how a client closes a session it is done with. A write
    // that fails changes nothing: dropping the stream ends the session too.
    let _ = send(stream, b'X', &[]).await;
    SecretLogin::Admitted
}

/// What one `ErrorResponse` says about the credentials.
///
/// The fields are the backend's own: the severity it reported, the `SQLSTATE` a
/// client branches on, and the sentence it wrote. Only a refusal of the
/// authentication class is a verdict on the credentials, and the line the caller
/// is answered with is the severity and the sentence exactly as the backend
/// stated them.
fn refusal(body: &[u8]) -> SecretLogin {
    let mut severity = String::new();
    let mut code = String::new();
    let mut message = String::new();
    let mut cursor = 0usize;
    while let Some(field) = body.get(cursor).copied() {
        cursor += 1;
        if field == 0 {
            break;
        }
        let (value, next) = read_cstring(body, cursor);
        cursor = next;
        match field {
            b'S' => severity = value,
            b'C' => code = value,
            b'M' => message = value,
            _ => {}
        }
    }
    if !code.starts_with(AUTHENTICATION_FAILURE_CLASS) || message.is_empty() {
        return SecretLogin::Undecided;
    }
    SecretLogin::Refused(if severity.is_empty() {
        message
    } else {
        format!("{severity}: {message}")
    })
}

/// Read one protocol message: its type byte and its body.
async fn read_message<S: AsyncRead + Unpin>(stream: &mut S) -> Option<(u8, Vec<u8>)> {
    let mut header = [0u8; 5];
    stream.read_exact(&mut header).await.ok()?;
    let length = i32::from_be_bytes([header[1], header[2], header[3], header[4]]);
    let length = usize::try_from(length).ok()?.checked_sub(4)?;
    if length > MAX_MESSAGE_BYTES {
        return None;
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.ok()?;
    Some((header[0], body))
}

/// Write one protocol message of type `kind`.
async fn send<S: AsyncWrite + Unpin>(stream: &mut S, kind: u8, body: &[u8]) -> Option<()> {
    let mut message = vec![kind];
    message.extend_from_slice(&i32::try_from(body.len() + 4).ok()?.to_be_bytes());
    message.extend_from_slice(body);
    stream.write_all(&message).await.ok()?;
    stream.flush().await.ok()
}

/// Append `text` as the protocol's null-terminated string.
fn put_cstring(body: &mut Vec<u8>, text: &str) {
    body.extend_from_slice(text.as_bytes());
    body.push(0);
}

/// Read the null-terminated string starting at `at`, and where the next field
/// begins.
fn read_cstring(body: &[u8], at: usize) -> (String, usize) {
    let rest = body.get(at..).unwrap_or_default();
    let end = rest.iter().position(|byte| *byte == 0);
    let text = String::from_utf8_lossy(&rest[..end.unwrap_or(rest.len())]).into_owned();
    (text, at + end.map_or(rest.len(), |end| end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `ErrorResponse` body, as a backend writes it.
    fn error_body(severity: &str, code: &str, message: &str) -> Vec<u8> {
        let mut body = Vec::new();
        for (field, value) in [(b'S', severity), (b'V', severity), (b'C', code), (b'M', message)] {
            body.push(field);
            put_cstring(&mut body, value);
        }
        body.push(0);
        body
    }

    /// RULE: a refusal of the authentication class is the warehouse's verdict on
    /// the credentials, and what the caller is answered with is the backend's own
    /// severity and sentence; a refusal of any other class decides nothing.
    ///
    /// The rows span the classes a connection attempt ends with: the password
    /// class, the authorization class a warehouse refuses an identity's
    /// credential under, the catalogue class, the class of a server that is not
    /// serving yet, and a refusal carrying no sentence at all.
    #[test]
    fn only_an_authentication_class_refusal_is_a_verdict_on_the_credentials() {
        let rows = [
            (
                "the password class",
                error_body(
                    "FATAL",
                    "28P01",
                    "password authentication failed for user \"ledgerowner\"",
                ),
                SecretLogin::Refused(
                    "FATAL: password authentication failed for user \"ledgerowner\"".to_string(),
                ),
            ),
            (
                "the authorization class",
                error_body(
                    "FATAL",
                    "28000",
                    "IAM authentication failed for user \"IAM:analyst\"",
                ),
                SecretLogin::Refused(
                    "FATAL: IAM authentication failed for user \"IAM:analyst\"".to_string(),
                ),
            ),
            (
                "the catalogue class",
                error_body("FATAL", "3D000", "database \"absent\" does not exist"),
                SecretLogin::Undecided,
            ),
            (
                "a server that is not serving yet",
                error_body("FATAL", "57P03", "the database system is starting up"),
                SecretLogin::Undecided,
            ),
            (
                "a refusal carrying no sentence",
                error_body("FATAL", "28P01", ""),
                SecretLogin::Undecided,
            ),
        ];
        for (case, body, expected) in rows {
            let read = refusal(&body);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the login presents the account the secret names and the password it
    /// holds, and the verdict is the one the endpoint answers — admitted when it
    /// opens the session, refused in the backend's own words when it will not.
    ///
    /// Driven against a backend written here, so what is asserted is the
    /// exchange itself: the startup it reads, the password it is given, and the
    /// verdict each answer produces.
    #[test]
    fn the_endpoints_answer_is_the_verdict_on_the_presented_login() {
        // (case, what the backend answers the password with, the verdict)
        let rows: [(&str, Option<Vec<u8>>, SecretLogin); 3] = [
            (
                "a password the warehouse holds",
                None,
                SecretLogin::Admitted,
            ),
            (
                "a password it does not",
                Some(error_body(
                    "FATAL",
                    "28P01",
                    "password authentication failed for user \"warehouse_owner\"",
                )),
                SecretLogin::Refused(
                    "FATAL: password authentication failed for user \"warehouse_owner\""
                        .to_string(),
                ),
            ),
            (
                "an endpoint that ends the connection without answering",
                Some(Vec::new()),
                SecretLogin::Undecided,
            ),
        ];

        let runtime = ::tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime for the exchange");
        for (case, answer, expected) in rows {
            let read = runtime.block_on(async {
                let (mut client, mut server) = ::tokio::io::duplex(4096);
                let presented = ::std::sync::Arc::new(::std::sync::Mutex::new(Vec::new()));
                let recorded = ::std::sync::Arc::clone(&presented);
                let backend = ::tokio::spawn(async move {
                    // The startup message, whose length prefix stands for
                    // itself.
                    let mut length = [0u8; 4];
                    server.read_exact(&mut length).await.expect("the startup");
                    let bytes = usize::try_from(i32::from_be_bytes(length))
                        .expect("a startup length")
                        - 4;
                    let mut body = vec![0u8; bytes];
                    server.read_exact(&mut body).await.expect("the startup body");
                    // Ask for the password itself, as a warehouse endpoint does.
                    let mut request = vec![b'R'];
                    request.extend_from_slice(&8i32.to_be_bytes());
                    request.extend_from_slice(&AUTHENTICATION_CLEARTEXT_PASSWORD.to_be_bytes());
                    server.write_all(&request).await.expect("the request");
                    let (kind, body) = read_message(&mut server).await.expect("the password");
                    assert_eq!(kind, b'p', "the login presents its password");
                    recorded
                        .lock()
                        .unwrap_or_else(::std::sync::PoisonError::into_inner)
                        .extend_from_slice(&body);
                    match answer {
                        None => {
                            let mut ok = vec![b'R'];
                            ok.extend_from_slice(&8i32.to_be_bytes());
                            ok.extend_from_slice(&AUTHENTICATION_OK.to_be_bytes());
                            server.write_all(&ok).await.expect("the acceptance");
                        }
                        Some(error) if !error.is_empty() => {
                            let mut message = vec![b'E'];
                            message.extend_from_slice(
                                &i32::try_from(error.len() + 4)
                                    .expect("an error length")
                                    .to_be_bytes(),
                            );
                            message.extend_from_slice(&error);
                            server.write_all(&message).await.expect("the refusal");
                        }
                        // The connection simply ends.
                        Some(_) => {}
                    }
                });
                let verdict =
                    present_login(&mut client, "warehouse_owner", "Passw0rd-held").await;
                backend.await.expect("the backend answers");
                let presented = presented
                    .lock()
                    .unwrap_or_else(::std::sync::PoisonError::into_inner)
                    .clone();
                assert_eq!(
                    read_cstring(&presented, 0).0,
                    "Passw0rd-held",
                    "case {case:?}: the login presents the password the secret holds"
                );
                verdict
            });
            let read = read.unwrap_or(SecretLogin::Undecided);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}

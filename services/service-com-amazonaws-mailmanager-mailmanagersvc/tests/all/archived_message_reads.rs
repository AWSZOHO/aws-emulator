// SPDX-License-Identifier: CC0-1.0

//! What `GetArchiveMessage` reports about ONE archived message, end to end over the wire.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` for the modelled
//! operations, and a plain `GET` of the published link for the document — so what it pins is the
//! emulator's HTTP behaviour, not an internal helper.
//!
//! RULE: the read reports the archived copy the `ArchivedMessageId` names, as the path that
//! archived it recorded it — the SMTP `Envelope` of that delivery, the `Metadata` of how the copy
//! reached the archive ("the metadata about the email": its receipt instant, what received and
//! processed it, and what a send through a configuration set stated), a `Thread` of the
//! conversation the archive's documents state, and "a pre-signed URL to temporarily download the
//! full message content" that really serves that message's document; an `ArchivedMessageId` this
//! service holds no archived message under is refused with HTTP 400 and the modelled
//! `ValidationException`, since the operation models no not-found error
//! (`smithy_query(query="operation",operation="GetArchiveMessage")`).
//!
//! The tables span what that generalises over: both paths mail reaches an archive by (a send
//! through a configuration set that archives, and a delivery an ingress endpoint's rule set
//! archived), the sending facts a send may or may not state, documents of several shapes, and
//! every `ArchiveThreadLinkState` and `ArchiveThreadStatus` the model declares.
//!
//! Nothing here waits for a clock or asserts on one: the only instants read are the ones the
//! suite archived the mail at.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::state::archived_message_download::ARCHIVED_MESSAGE_DOWNLOAD_PLANE;
use service_com_amazonaws_mailmanager_mailmanagersvc::state::configuration_set_archiving::{
    archive_sent_message, SentThroughConfigurationSet,
};
use service_com_amazonaws_mailmanager_mailmanagersvc::state::received_message::DeliveredMessage;
use service_com_amazonaws_mailmanager_mailmanagersvc::state::rule_set_execution::deliver_message;
use service_com_amazonaws_mailmanager_mailmanagersvc::state::{self, archived_message};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

/// The host the emulator of this suite publishes its URLs on, as the presigning suite names its
/// own: what a published locator carries is the base the emulator was told it is reached on.
const HOST: &str = "mail-manager.localhost:9297";

/// The region the suite signs for.
const REGION: &str = "eu-west-1";

/// The instant the first message of a table is archived at, in epoch milliseconds. Any instant
/// inside `Timestamp`'s range does; later rows are archived one second apart so their order in a
/// thread is the order they were archived in.
const FIRST_ARCHIVED_AT_MILLIS: i64 = 1_761_000_000_000;

/// One emulator holding one MailManager service on one shared engine, reached on [`HOST`].
struct Harness {
    router: MultiServiceRouter,
    /// The SAME engine the service is mounted on, so the suite can hand this service the mail
    /// only a SEND through a configuration set, or a DELIVERY to an ingress endpoint, would.
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        // The base URL this emulator is reached on, which every URL it hands out names.
        router.set_url_base(
            EndpointUrl::parse(&format!("https://{HOST}")).expect("the suite's base URL parses"),
        );
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", HOST)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must answer 200, and return its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200 for {body}, got {status} {out:?}"
        );
        out
    }

    /// The member `member` a create answered.
    async fn created(&self, case: &str, operation: &str, member: &str, body: Value) -> String {
        let out = self.served(case, operation, body).await;
        out[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: {operation} returned no {member}: {out:?}"))
            .to_string()
    }

    /// Create an archive and answer `(ArchiveId, ArchiveArn)` — the handle the deposits below
    /// address it by, and the ARN a configuration set binds.
    async fn archive(&self, case: &str, name: &str) -> (String, String) {
        let archive_id = self
            .created(case, "CreateArchive", "ArchiveId", json!({ "ArchiveName": name }))
            .await;
        let read = self
            .served(case, "GetArchive", json!({ "ArchiveId": &archive_id }))
            .await;
        let archive_arn = read["ArchiveArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: GetArchive returned no ArchiveArn: {read:?}"))
            .to_string();
        (archive_id, archive_arn)
    }

    /// Hand this service one message an SES surface SENT through a configuration set that
    /// archives into `archive_arn`, through that service's own deposit, and answer the
    /// `ArchivedMessageId` of the copy it wrote.
    fn send_through_configuration_set(&self, case: &str, sent: &Sent<'_>) -> String {
        let store = state::service_state(&*self.engine).expect("this service's store");
        let mut store = store.lock();
        archive_sent_message(
            &mut store,
            &SentThroughConfigurationSet {
                archive_arn: sent.archive_arn,
                source_arn: sent.source_arn,
                sender: sent.sender,
                recipients: sent.recipients,
                message: sent.document.as_bytes(),
                sent_at_millis: sent.sent_at_millis,
                sending_method: sent.sending_method,
                configuration_set: sent.configuration_set,
                source_identity: sent.source_identity,
                sending_pool: sent.sending_pool,
            },
        )
        .unwrap_or_else(|| panic!("case {case:?}: the send must be archived"))
    }

    /// `GET` a published download link, exactly as a client follows a pre-signed one: the URL as
    /// it was handed out, presigning query and all. Answers `(status, content-type, body)`.
    async fn follow(&self, case: &str, url: &str, method: &str) -> (u16, String, Vec<u8>) {
        let path = url
            .split_once(HOST)
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: {url:?} must name the endpoint {HOST:?}"));
        let request = http::Request::builder()
            .method(method)
            .uri(&path)
            .header("host", HOST)
            .body(bytes::Bytes::new())
            .expect("a valid HTTP request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (status, content_type, response.body().to_vec())
    }
}

/// One message a send through a configuration set that archives handed over.
struct Sent<'a> {
    archive_arn: &'a str,
    source_arn: Option<&'a str>,
    sender: &'a str,
    recipients: &'a [String],
    document: String,
    sent_at_millis: i64,
    sending_method: &'a str,
    configuration_set: Option<&'a str>,
    source_identity: Option<&'a str>,
    sending_pool: Option<&'a str>,
}

/// The ARN of the configuration set `name`, as the SES surface that archives through it names
/// one: `configuration-set/<name>` in this account's `ses` namespace. What an archived copy of a
/// message sent through that set reports as its SOURCE.
fn configuration_set_arn(name: &str) -> String {
    format!(
        "arn:aws:ses:{REGION}:{}:configuration-set/{name}",
        engine::emulator_account_id()
    )
}

/// A document carrying `fields` as extra header fields and `body` as its one text part.
fn document(fields: &[String], body: &str) -> String {
    format!(
        "From: alice@example.com\r\nTo: ops@example.com\r\nSubject: Archived\r\n{}\r\n\r\n{body}\r\n",
        fields
            .iter()
            .map(|field| format!("{field}\r\n"))
            .collect::<String>()
    )
}

/// The `Message` of a failure body, whichever casing the protocol put it under.
fn error_message(body: &Value) -> Option<&str> {
    body["Message"].as_str().or_else(|| body["message"].as_str())
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// A read reports the envelope, the metadata and the document of a message a send through a
/// configuration set archived — each as that send stated it, and for an id nothing is archived
/// under it reports no message at all.
#[tokio::test]
async fn a_read_reports_what_the_send_that_archived_the_message_stated() {
    let harness = Harness::new();
    let (_, archive_arn) = harness.archive("the archive of the sends", "sent-mail").await;

    /// One row: the case, the sending facts the send stated, the envelope it carried and the
    /// document it sent.
    struct Row {
        case: &'static str,
        sending_method: &'static str,
        configuration_set: Option<&'static str>,
        source_identity: Option<&'static str>,
        sending_pool: Option<&'static str>,
        sender: &'static str,
        recipients: Vec<String>,
        document: String,
    }

    let rows: Vec<Row> = vec![
        Row {
            case: "a single send through a set with a dedicated pool",
            sending_method: "SendEmail",
            configuration_set: Some("newsletters"),
            source_identity: Some("example.com"),
            sending_pool: Some("transactional-pool"),
            sender: "alice@example.com",
            recipients: vec!["ops@example.com".to_string()],
            document: document(&["Message-ID: <single@example.com>".to_string()], "one"),
        },
        Row {
            case: "a bulk send to several recipients, no pool",
            sending_method: "SendBulkEmail",
            configuration_set: Some("bulk.set-1"),
            source_identity: Some("sender@example.net"),
            sending_pool: None,
            sender: "sender@example.net",
            recipients: vec![
                "first@example.com".to_string(),
                "second@example.com".to_string(),
                "third@example.org".to_string(),
            ],
            document: document(&["Message-ID: <bulk@example.net>".to_string()], "many"),
        },
        Row {
            case: "a send whose identity the surface resolved to nothing",
            sending_method: "SendEmail",
            configuration_set: Some("unverified"),
            source_identity: None,
            sending_pool: None,
            sender: "nobody@example.invalid",
            recipients: vec!["ops@example.com".to_string()],
            document: document(&[], "no identity"),
        },
        Row {
            case: "a multipart document with an attachment",
            sending_method: "SendEmail",
            configuration_set: Some("with.attachments"),
            source_identity: Some("example.com"),
            sending_pool: Some("pool-2"),
            sender: "alice@example.com",
            recipients: vec!["ops@example.com".to_string()],
            document: concat!(
                "From: alice@example.com\r\nTo: ops@example.com\r\n",
                "Subject: Report\r\nMessage-ID: <mixed@example.com>\r\n",
                "Content-Type: multipart/mixed; boundary=b1\r\n\r\n",
                "--b1\r\nContent-Type: text/plain\r\n\r\nsee attached\r\n",
                "--b1\r\nContent-Type: text/csv\r\n",
                "Content-Disposition: attachment; filename=\"rows.csv\"\r\n\r\na,b\r\n",
                "--b1--\r\n"
            )
            .to_string(),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let sent_at_millis = FIRST_ARCHIVED_AT_MILLIS + (index as i64) * 1_000;
        // What the SES surface states as the SOURCE of the copy: the configuration set whose
        // archiving options deposited it.
        let source_arn = row.configuration_set.map(configuration_set_arn);
        let archived_message_id = harness.send_through_configuration_set(
            row.case,
            &Sent {
                archive_arn: &archive_arn,
                source_arn: source_arn.as_deref(),
                sender: row.sender,
                recipients: &row.recipients,
                document: row.document.clone(),
                sent_at_millis,
                sending_method: row.sending_method,
                configuration_set: row.configuration_set,
                source_identity: row.source_identity,
                sending_pool: row.sending_pool,
            },
        );

        let out = harness
            .served(
                row.case,
                "GetArchiveMessage",
                json!({ "ArchivedMessageId": &archived_message_id }),
            )
            .await;

        // The envelope the send stated: its sender, every recipient it was accepted for, and no
        // `Helo` — no SMTP client greeted this service.
        assert_eq!(
            out["Envelope"]["From"].as_str(),
            Some(row.sender),
            "case {:?}: expected the envelope sender {:?}, got {out:?}",
            row.case,
            row.sender
        );
        assert_eq!(
            out["Envelope"]["To"],
            json!(row.recipients),
            "case {:?}: expected the envelope recipients {:?}, got {out:?}",
            row.case,
            row.recipients
        );
        assert!(
            out["Envelope"]["Helo"].is_null(),
            "case {:?}: a send names no HELO, got {out:?}",
            row.case
        );

        // The metadata of the send that archived it, each member as that send stated it.
        let metadata = &out["Metadata"];
        let expected: [(&str, Option<&str>); 5] = [
            ("SendingMethod", Some(row.sending_method)),
            ("ConfigurationSet", row.configuration_set),
            ("SourceIdentity", row.source_identity),
            ("SendingPool", row.sending_pool),
            // "Specifies the archived email source": on this path the set that archived it,
            // never the archive it was deposited in.
            ("SourceArn", source_arn.as_deref()),
        ];
        for (member, value) in expected {
            assert_eq!(
                metadata[member].as_str(),
                value,
                "case {:?}: expected Metadata.{member} {value:?}, got {metadata:?}",
                row.case
            );
        }
        assert_eq!(
            metadata["Timestamp"].as_f64(),
            Some(sent_at_millis as f64 / 1000.0),
            "case {:?}: the metadata reports the instant the copy was archived, got {metadata:?}",
            row.case
        );
        // Nothing of the RECEIVE path: no ingress endpoint, traffic policy or rule set took part
        // in a send.
        for member in ["IngressPointId", "TrafficPolicyId", "RuleSetId"] {
            assert!(
                metadata[member].is_null(),
                "case {:?}: a send reports no Metadata.{member}, got {metadata:?}",
                row.case
            );
        }

        // The published link really serves THIS message's document, byte for byte.
        let link = out["MessageDownloadLink"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageDownloadLink in {out:?}", row.case));
        let prefix = format!("https://{HOST}/_aws/{ARCHIVED_MESSAGE_DOWNLOAD_PLANE}/");
        assert!(
            link.starts_with(&prefix) && link.contains("X-Amz-Signature="),
            "case {:?}: expected a pre-signed link under {prefix:?}, got {link:?}",
            row.case
        );
        let (status, content_type, fetched) = harness.follow(row.case, link, "GET").await;
        assert_eq!(
            status, 200,
            "case {:?}: following {link:?} must serve the document, got {status}",
            row.case
        );
        assert_eq!(
            content_type, "message/rfc822",
            "case {:?}: the document is served as an RFC 5322 message, got {content_type:?}",
            row.case
        );
        assert_eq!(
            String::from_utf8_lossy(&fetched),
            row.document,
            "case {:?}: the link must serve the document that was archived",
            row.case
        );
    }

    // An id no archived message is held under is refused rather than answered with an empty
    // message: the operation models no not-found error, so the refusal is the modelled
    // `ValidationException` naming the member it was handed.
    for (case, archived_message_id) in [
        ("an id nothing is archived under", "am-nothing-is-here"),
        ("an id of one character", "a"),
        ("an id of another store's shape", "0123456789abcdef"),
    ] {
        let (status, out) = harness
            .call(
                "GetArchiveMessage",
                json!({ "ArchivedMessageId": archived_message_id }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an unresolvable ArchivedMessageId must be refused, got {status} \
             {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: unexpected error code, got {out:?}"
        );
        assert_eq!(
            error_message(&out),
            Some("Invalid ArchivedMessageId"),
            "case {case:?}: the refusal names the member it was handed, got {out:?}"
        );
    }
}

/// A read reports what RECEIVED and PROCESSED a message an ingress endpoint's rule set archived:
/// the endpoint it arrived at, the traffic policy in effect and the rule set that processed it.
#[tokio::test]
async fn a_read_reports_what_received_and_processed_a_delivered_message() {
    let harness = Harness::new();
    let case = "a delivery an ingress endpoint's rule set archived";
    let (archive_id, _) = harness.archive(case, "received-mail").await;
    let rule_set_id = harness
        .created(
            case,
            "CreateRuleSet",
            "RuleSetId",
            json!({
                "RuleSetName": "archive-everything",
                "Rules": [{ "Actions": [{ "Archive": { "TargetArchive": &archive_id } }] }],
            }),
        )
        .await;
    let traffic_policy_id = harness
        .created(
            case,
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "admit-everyone",
                "PolicyStatements": [],
                "DefaultAction": "ALLOW",
            }),
        )
        .await;
    let ingress_point_id = harness
        .created(
            case,
            "CreateIngressPoint",
            "IngressPointId",
            json!({
                "IngressPointName": "inbound",
                "Type": "OPEN",
                "RuleSetId": &rule_set_id,
                "TrafficPolicyId": &traffic_policy_id,
            }),
        )
        .await;
    let rule_set_arn = harness
        .served(case, "GetRuleSet", json!({ "RuleSetId": &rule_set_id }))
        .await["RuleSetArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // The delivery that arrives at the endpoint, handed to the receive path this emulator runs a
    // message through once its wire has accepted it.
    let raw = document(&["Message-ID: <delivered@example.net>".to_string()], "hello");
    let delivery = DeliveredMessage {
        ingress_point_id: ingress_point_id.clone(),
        helo: Some("mail.example.net".to_string()),
        mail_from: "bounce@example.net".to_string(),
        recipients: vec!["ops@example.com".to_string()],
        raw: raw.as_bytes().to_vec(),
        over_tls: true,
        tls_wrapped: false,
        authenticated: false,
    };
    let archived_message_id = {
        let store = state::service_state(&*harness.engine).expect("this service's store");
        let mut store = store.lock();
        let outcome = deliver_message(&mut store, &delivery, FIRST_ARCHIVED_AT_MILLIS);
        outcome
            .archived_message_ids
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the delivery must be archived"))
    };

    let out = harness
        .served(
            case,
            "GetArchiveMessage",
            json!({ "ArchivedMessageId": &archived_message_id }),
        )
        .await;
    let metadata = &out["Metadata"];
    let expected: [(&str, Option<&str>); 5] = [
        ("IngressPointId", Some(ingress_point_id.as_str())),
        ("TrafficPolicyId", Some(traffic_policy_id.as_str())),
        ("RuleSetId", Some(rule_set_id.as_str())),
        ("SenderHostname", Some("mail.example.net")),
        ("SourceArn", Some(rule_set_arn.as_str())),
    ];
    for (member, value) in expected {
        assert_eq!(
            metadata[member].as_str(),
            value,
            "case {case:?}: expected Metadata.{member} {value:?}, got {metadata:?}"
        );
    }
    // Nothing of the SEND path: no API call, identity, pool or configuration set took part in a
    // delivery.
    for member in [
        "SendingMethod",
        "SourceIdentity",
        "SendingPool",
        "ConfigurationSet",
    ] {
        assert!(
            metadata[member].is_null(),
            "case {case:?}: a delivery reports no Metadata.{member}, got {metadata:?}"
        );
    }
    assert_eq!(
        out["Envelope"]["Helo"].as_str(),
        Some("mail.example.net"),
        "case {case:?}: the envelope reports the name the sender greeted with, got {out:?}"
    );
    assert_eq!(
        out["Envelope"]["From"].as_str(),
        Some("bounce@example.net"),
        "case {case:?}: the envelope reports the MAIL FROM the sender stated, got {out:?}"
    );

    // The document a sender delivered is what the published link serves, and the link serves
    // nothing but a `GET`.
    let link = out["MessageDownloadLink"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no MessageDownloadLink in {out:?}"))
        .to_string();
    let (status, _, fetched) = harness.follow(case, &link, "GET").await;
    assert_eq!(
        status, 200,
        "case {case:?}: following the link must serve the delivered document, got {status}"
    );
    assert_eq!(
        String::from_utf8_lossy(&fetched),
        raw,
        "case {case:?}: the link must serve the document that arrived"
    );
    let (status, _, _) = harness.follow(case, &link, "PUT").await;
    assert_eq!(
        status, 405,
        "case {case:?}: a download target states which methods it serves, got {status}"
    );

    // A locator this store minted for no message addresses nothing, however well formed it is:
    // the token in the path is the capability, and only one this store minted names a message.
    let (path, query) = link
        .split_once('?')
        .unwrap_or_else(|| panic!("case {case:?}: the link carries a presigning query"));
    let token = path.rsplit('/').next().unwrap_or_default();
    let forged: String = token
        .chars()
        .map(|character| match character {
            '0' => '1',
            _ => '0',
        })
        .collect();
    let (status, _, _) = harness
        .follow(
            case,
            &format!("https://{HOST}/_aws/{ARCHIVED_MESSAGE_DOWNLOAD_PLANE}/{forged}?{query}"),
            "GET",
        )
        .await;
    assert_eq!(
        status, 404,
        "case {case:?}: a token this store did not mint addresses no message, got {status}"
    );
}

/// The thread a read reports is the conversation the archive's own documents state: every
/// archived message reachable from the requested one along `In-Reply-To`/`Message-ID`, ordered by
/// receipt instant, with each entry's `LinkState` saying how it relates to its parent.
#[tokio::test]
async fn the_thread_reports_the_conversation_the_documents_state() {
    let harness = Harness::new();
    let (_, archive_arn) = harness.archive("the archive of the thread", "threads").await;

    // The conversation: a root, two replies to it, a reply to the second of those, a message
    // replying to a document this archive does not hold, and two messages sharing one
    // `Message-ID` with a reply to that id.
    let deposits: [(&str, &str, &str); 7] = [
        ("root", "<root@example.com>", ""),
        ("first reply", "<reply-1@example.com>", "<root@example.com>"),
        ("second reply", "<reply-2@example.com>", "<root@example.com>"),
        (
            "reply to the second reply",
            "<reply-3@example.com>",
            "<reply-2@example.com>",
        ),
        ("orphan", "<orphan@example.com>", "<not-archived@example.com>"),
        ("first twin", "<twin@example.com>", ""),
        ("second twin", "<twin@example.com>", ""),
    ];
    let mut ids: Vec<(String, String)> = Vec::new();
    let source_arn = configuration_set_arn("threads");
    for (index, (case, message_id, in_reply_to)) in deposits.iter().enumerate() {
        let mut fields = vec![format!("Message-ID: {message_id}")];
        if !in_reply_to.is_empty() {
            fields.push(format!("In-Reply-To: {in_reply_to}"));
        }
        let archived_message_id = harness.send_through_configuration_set(
            case,
            &Sent {
                archive_arn: &archive_arn,
                source_arn: Some(&source_arn),
                sender: "alice@example.com",
                recipients: &["ops@example.com".to_string()],
                document: document(&fields, case),
                sent_at_millis: FIRST_ARCHIVED_AT_MILLIS + (index as i64) * 1_000,
                sending_method: "SendEmail",
                configuration_set: Some("threads"),
                source_identity: Some("example.com"),
                sending_pool: None,
            },
        );
        ids.push(((*case).to_string(), archived_message_id));
    }
    // The reply to the twins is deposited last, so both twins are already held when it arrives.
    let conflicting = harness.send_through_configuration_set(
        "reply to the twins",
        &Sent {
            archive_arn: &archive_arn,
            source_arn: Some(&source_arn),
            sender: "alice@example.com",
            recipients: &["ops@example.com".to_string()],
            document: document(
                &[
                    "Message-ID: <conflicted@example.com>".to_string(),
                    "In-Reply-To: <twin@example.com>".to_string(),
                ],
                "which twin?",
            ),
            sent_at_millis: FIRST_ARCHIVED_AT_MILLIS + 7_000,
            sending_method: "SendEmail",
            configuration_set: Some("threads"),
            source_identity: Some("example.com"),
            sending_pool: None,
        },
    );
    ids.push(("reply to the twins".to_string(), conflicting));

    let id_of = |case: &str| -> String {
        ids.iter()
            .find(|(held, _)| held == case)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("the suite archived a message for case {case:?}"))
    };

    /// One row: the message to read, the entries its thread must report in order, and the
    /// `LinkState` and parent each of them must carry.
    type Row = (&'static str, Vec<(&'static str, &'static str, Option<&'static str>)>);

    let conversation_of_the_root: Vec<(&str, &str, Option<&str>)> = vec![
        ("root", "ROOT", None),
        ("first reply", "LINKED", Some("root")),
        ("second reply", "LINKED", Some("root")),
        ("reply to the second reply", "LINKED", Some("second reply")),
    ];
    let conversation_of_the_twins: Vec<(&str, &str, Option<&str>)> = vec![
        ("first twin", "ROOT", None),
        ("second twin", "ROOT", None),
        ("reply to the twins", "CONFLICT", None),
    ];
    let rows: Vec<Row> = vec![
        ("root", conversation_of_the_root.clone()),
        // Any message of a conversation reports the same conversation.
        (
            "reply to the second reply",
            conversation_of_the_root.clone(),
        ),
        // A message replying to a document the archive does not hold is a thread of its own,
        // and its own entry states that the parent it names is not there.
        ("orphan", vec![("orphan", "UNLINKED", None)]),
        ("first twin", conversation_of_the_twins.clone()),
        ("reply to the twins", conversation_of_the_twins),
    ];

    for (case, expected) in rows {
        let out = harness
            .served(
                case,
                "GetArchiveMessage",
                json!({ "ArchivedMessageId": id_of(case) }),
            )
            .await;
        let thread = &out["Thread"];
        assert_eq!(
            thread["Status"].as_str(),
            Some("COMPLETE"),
            "case {case:?}: a conversation inside the modelled bound is reported whole, got \
             {thread:?}"
        );
        let reported: Vec<(String, String, Option<String>)> = thread["Messages"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Messages must be a list, got {thread:?}"))
            .iter()
            .map(|entry| {
                (
                    entry["ArchivedMessageId"].as_str().unwrap_or_default().to_string(),
                    entry["LinkState"].as_str().unwrap_or_default().to_string(),
                    entry["ParentArchivedMessageId"]
                        .as_str()
                        .map(str::to_string),
                )
            })
            .collect();
        let wanted: Vec<(String, String, Option<String>)> = expected
            .iter()
            .map(|(entry, link_state, parent)| {
                (
                    id_of(entry),
                    (*link_state).to_string(),
                    parent.map(&id_of),
                )
            })
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the thread entries {wanted:?}, got {thread:?}"
        );
        // Every entry carries the instant it was received, which is what orders the thread.
        for entry in thread["Messages"].as_array().unwrap_or(&Vec::new()) {
            assert!(
                entry["ReceivedTimestamp"].as_f64().is_some(),
                "case {case:?}: every entry states its ReceivedTimestamp, got {entry:?}"
            );
        }
    }
}

/// A conversation with more archived messages than the modelled bound is reported TRUNCATED, as
/// that many consecutive entries around the message that was read.
#[tokio::test]
async fn a_conversation_past_the_modelled_bound_is_reported_truncated() {
    let harness = Harness::new();
    let (_, archive_arn) = harness.archive("the archive of a long thread", "long").await;

    // One root and one reply per entry past the bound, so the conversation is one entry longer
    // than a thread can report.
    let entries = archived_message::MAX_THREAD_MESSAGES + 1;
    let mut ids: Vec<String> = Vec::new();
    let source_arn = configuration_set_arn("long");
    for index in 0..entries {
        let mut fields = vec![format!("Message-ID: <long-{index}@example.com>")];
        if index > 0 {
            fields.push("In-Reply-To: <long-0@example.com>".to_string());
        }
        ids.push(harness.send_through_configuration_set(
            "a long conversation",
            &Sent {
                archive_arn: &archive_arn,
                source_arn: Some(&source_arn),
                sender: "alice@example.com",
                recipients: &["ops@example.com".to_string()],
                document: document(&fields, "long"),
                sent_at_millis: FIRST_ARCHIVED_AT_MILLIS + (index as i64) * 1_000,
                sending_method: "SendEmail",
                configuration_set: Some("long"),
                source_identity: Some("example.com"),
                sending_pool: None,
            },
        ));
    }

    // Rows: the message read at each end of the conversation and one in the middle. Each must be
    // reported inside the window the read answers with.
    let rows: [(&str, usize); 3] = [
        ("the first message of the conversation", 0),
        ("a message in the middle", entries / 2),
        ("the last message of the conversation", entries - 1),
    ];
    for (case, index) in rows {
        let out = harness
            .served(
                case,
                "GetArchiveMessage",
                json!({ "ArchivedMessageId": &ids[index] }),
            )
            .await;
        let thread = &out["Thread"];
        assert_eq!(
            thread["Status"].as_str(),
            Some("TRUNCATED"),
            "case {case:?}: a conversation past the bound is reported truncated, got {thread:?}"
        );
        let reported: Vec<&str> = thread["Messages"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Messages must be a list, got {thread:?}"))
            .iter()
            .filter_map(|entry| entry["ArchivedMessageId"].as_str())
            .collect();
        assert_eq!(
            reported.len(),
            archived_message::MAX_THREAD_MESSAGES,
            "case {case:?}: expected {} entries, got {}",
            archived_message::MAX_THREAD_MESSAGES,
            reported.len()
        );
        assert!(
            reported.contains(&ids[index].as_str()),
            "case {case:?}: the entries must be the ones around the message that was read, got \
             {reported:?}"
        );
        // Consecutive: the entries are a run of the conversation in its own order.
        let first = ids
            .iter()
            .position(|id| id == reported[0])
            .unwrap_or_else(|| panic!("case {case:?}: the first entry is of this conversation"));
        let expected: Vec<&str> = ids[first..first + reported.len()]
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: the entries must be consecutive in the conversation"
        );
    }
}

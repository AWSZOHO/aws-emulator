// SPDX-License-Identifier: CC0-1.0

//! The Mail Manager ARCHIVE a configuration set archives into: the binding a write of
//! `ArchivingOptions` makes, and the mail a send through such a set deposits there.
//!
//! Every assertion drives the real wire path — `MultiServiceRouter::dispatch`, this service's
//! own REST API for the configuration sets and the sends, and Mail Manager's own `awsJson1_0`
//! API (`POST /` with `X-Amz-Target: MailManagerSvc.<Operation>`) for the archives and the
//! search — with both services mounted on ONE engine, exactly as the assembled router mounts
//! them. Nothing is written into a store by hand: every archive is made by `CreateArchive` and
//! every archived copy is produced by a send.
//!
//! The rule these rows pin: `ArchivingOptions$ArchiveArn` names another service's resource, so
//! a write of it is resolved against that service's own store BEFORE the set is written — an
//! ARN whose Region field is not the Region the call executes in is refused with
//! `BadRequestException` naming the Region the destination has to be in, an ARN that resolves
//! to no archive this account holds is refused with `BadRequestException` as non-existent, and
//! neither refusal leaves a configuration set behind. An ARN that resolves is persisted on the
//! set, read back by `GetConfigurationSet`, and every message sent through the set is deposited
//! into that archive, where an archive search finds it; a set bound to no archive deposits
//! nothing.
//!
//! The rows span what that generalises over: an ARN of a live archive, of a second live archive
//! (so no row is keyed to one value), of an archive live in ANOTHER Region, of an archive id
//! this account never minted, of one minted and then permanently gone, an `ArchivingOptions`
//! that states no ARN at all and a request that states no `ArchivingOptions`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::ComAmazonawsSesv2SimpleemailserviceV2State;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every configuration set below is created in.
const HOME: &str = "us-east-1";

/// Another Region, where a row makes an archive the home Region cannot archive into.
const ABROAD: &str = "eu-west-1";

/// The verified sending domain, and the two mailboxes on it every send below uses: both are
/// on an identity the account holds, so a send is weighed on its sending identity alone.
const SENDER_DOMAIN: &str = "senders.example.com";
const SENDER: &str = "sender@senders.example.com";
const RECIPIENT: &str = "rcpt@senders.example.com";

/// The `SearchState` a search job reports once its completion has fallen due.
const SEARCH_STATE_COMPLETED: &str = "COMPLETED";

/// How long a row waits for a search job's completion to fall due before giving up.
///
/// Generously past the span the service owes that completion: what a row asserts is the rows
/// the search reports, never how quickly it reported them, so a loaded host makes this wait
/// more patient and never less.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a row waits between two reads while waiting for that condition.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Both services on one engine: this one, which owns the configuration sets, and Mail Manager,
/// which owns the archives they bind.
struct Emulator {
    router: MultiServiceRouter,
    /// The engine both services share, which is where the sending identity whose verification
    /// this suite stands in for lives.
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request: its status and its parsed body.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The modelled error code the body names, or an empty string on success.
    fn error_code(&self) -> String {
        let raw = self
            .body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        raw.split('#').next_back().unwrap_or(raw).to_string()
    }

    /// The message the error carried.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

impl Emulator {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These rows exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router, engine }
    }

    /// One call of THIS service's REST API, signed for `region`.
    async fn ses(&self, method: &str, region: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{region}.amazonaws.com{path}"))
            .header("host", format!("email.{region}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization(region))
            .body(payload)
            .expect("build request");
        self.answered(request).await
    }

    /// One call of MAIL MANAGER's own `awsJson1_0` API, signed for `region`.
    async fn mail_manager(&self, region: &str, operation: &str, body: Value) -> Reply {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://mail-manager.{region}.amazonaws.com/"))
            .header("host", format!("mail-manager.{region}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header("authorization", authorization(region))
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize body"),
            ))
            .expect("build request");
        self.answered(request).await
    }

    async fn answered(&self, request: http::Request<bytes::Bytes>) -> Reply {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// An archive of `region`, answering the ARN Mail Manager reports for it.
    async fn given_archive(&self, case: &str, region: &str, name: &str) -> String {
        let created = self
            .mail_manager(region, "CreateArchive", json!({ "ArchiveName": name }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateArchive({name}) must answer 200, got {} {:?}",
            created.status, created.body
        );
        let archive_id = created.body["ArchiveId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: CreateArchive returned no ArchiveId: {:?}",
                    created.body
                )
            })
            .to_string();
        let read = self
            .mail_manager(region, "GetArchive", json!({ "ArchiveId": archive_id }))
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetArchive must answer 200, got {} {:?}",
            read.status, read.body
        );
        read.body["ArchiveArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: GetArchive returned no ArchiveArn: {:?}",
                    read.body
                )
            })
            .to_string()
    }

    /// The account with [`SENDER_DOMAIN`] as a verified domain identity.
    ///
    /// A domain identity is verified by the Easy DKIM records its owner publishes, and this
    /// suite serves no DNS, so it stands in for that publication the way every other suite of
    /// this crate does: the verification instant the record carries is moved into the past, on
    /// the record every operation reads.
    async fn given_verified_sender(&self, case: &str) {
        let created = self
            .ses(
                "POST",
                HOME,
                "/v2/email/identities",
                Some(json!({ "EmailIdentity": SENDER_DOMAIN })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the sending domain must be created first, got {} {:?}",
            created.status, created.body
        );
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let past = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant before now");
        for record in store.identities.values_mut() {
            record.verification_due_at = past;
        }
        store.settle(SystemTime::now());
        drop(store);
        // These rows are about what a send DEPOSITS, not about the sandbox: the account is
        // given production access, so its sends are weighed on their sending identity alone
        // (`send_sandbox_destination_gate.rs`).
        crate::send_sandbox_destination_gate::given_production_access(&self.engine);
    }

    /// `CreateConfigurationSet` for `name`, carrying `archiving_options` when the row states
    /// any.
    async fn create_set(&self, name: &str, archiving_options: Option<Value>) -> Reply {
        let mut body = json!({ "ConfigurationSetName": name });
        if let Some(options) = archiving_options {
            body["ArchivingOptions"] = options;
        }
        self.ses("POST", HOME, "/v2/email/configuration-sets", Some(body))
            .await
    }

    /// `GetConfigurationSet` for `name`.
    async fn read_set(&self, name: &str) -> Reply {
        self.ses(
            "GET",
            HOME,
            &format!("/v2/email/configuration-sets/{name}"),
            None,
        )
        .await
    }

    /// `SendEmail` of a simple message with `subject`, through `configuration_set` when the
    /// row names one.
    async fn send(&self, case: &str, subject: &str, configuration_set: Option<&str>) {
        let mut body = json!({
            "FromEmailAddress": SENDER,
            "Destination": { "ToAddresses": [RECIPIENT] },
            "Content": { "Simple": {
                "Subject": { "Data": subject },
                "Body": { "Text": { "Data": format!("the body of {subject}") } },
            }},
        });
        if let Some(set_name) = configuration_set {
            body["ConfigurationSetName"] = Value::String(set_name.to_string());
        }
        let sent = self
            .ses("POST", HOME, "/v2/email/outbound-emails", Some(body))
            .await;
        assert_eq!(
            sent.status, 200,
            "case {case:?}: SendEmail({subject}) must answer 200, got {} {:?}",
            sent.status, sent.body
        );
    }

    /// The `Row`s an archive search over `archive_arn`'s archive reports, waited for until the
    /// job's completion has fallen due.
    ///
    /// The CONDITION — the job reporting itself completed — is what is waited for, never a span
    /// of time.
    async fn archived_rows(&self, case: &str, archive_id: &str) -> Vec<Value> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs() as i64;
        let started = self
            .mail_manager(
                HOME,
                "StartArchiveSearch",
                json!({
                    "ArchiveId": archive_id,
                    "FromTimestamp": now - 3_600,
                    "ToTimestamp": now + 3_600,
                    "MaxResults": 10,
                }),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartArchiveSearch must answer 200, got {} {:?}",
            started.status, started.body
        );
        let search_id = started.body["SearchId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: StartArchiveSearch returned no SearchId: {:?}",
                    started.body
                )
            })
            .to_string();
        let deadline = Instant::now() + COMPLETION_DEADLINE;
        loop {
            let read = self
                .mail_manager(HOME, "GetArchiveSearch", json!({ "SearchId": search_id }))
                .await;
            if read.body["Status"]["State"].as_str() == Some(SEARCH_STATE_COMPLETED) {
                let results = self
                    .mail_manager(
                        HOME,
                        "GetArchiveSearchResults",
                        json!({ "SearchId": search_id }),
                    )
                    .await;
                assert_eq!(
                    results.status, 200,
                    "case {case:?}: GetArchiveSearchResults must answer 200, got {} {:?}",
                    results.status, results.body
                );
                return results.body["Rows"].as_array().cloned().unwrap_or_default();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the search never reported {SEARCH_STATE_COMPLETED} within \
                 {deadline_secs}s, last read {:?}",
                read.body,
                deadline_secs = COMPLETION_DEADLINE.as_secs()
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The credential scope every call here carries: the signing name both services share, and the
/// Region the call executes in.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR0000000/20260101/{region}/ses/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// An archive ARN of `region` whose archive id is `id`, in the form Mail Manager issues one in
/// and the form `ArchiveArn`'s own pattern admits
/// (`^arn:(aws|aws-[a-z-]+):ses:[a-z]{2,4}-[a-z-]+-[0-9]:[0-9]{1,20}:mailmanager-archive/a-[a-z0-9]{24,62}$`,
/// `smithy_query(query="shape",shape="ArchiveArn")`).
fn archive_arn_of(region: &str, id: &str) -> String {
    format!(
        "arn:aws:ses:{region}:{account}:mailmanager-archive/a-{id}",
        account = engine::EMULATOR_ACCOUNT_ID
    )
}

/// How this service words the refusal of an `ArchiveArn` that resolves to no archive, spelled
/// out here rather than read off the implementation so a change of wording fails this suite.
fn does_not_exist(archive_arn: &str) -> String {
    format!("Archive <{archive_arn}> does not exists")
}

/// How it words the refusal of an `ArchiveArn` naming another Region; see [`does_not_exist`].
fn out_of_region(region: &str) -> String {
    format!("Invalid Archive destination, must be in region <{region}>.")
}

/// How it words a configuration set it does not hold; see [`does_not_exist`].
fn no_such_set(name: &str) -> String {
    format!("Configuration set <{name}> does not exist.")
}

/// Which archive a row's `ArchiveArn` names.
enum Destination {
    /// The archive this account holds in the home Region.
    Live,
    /// A second archive it holds there.
    Second,
    /// An archive it holds in another Region.
    Abroad,
    /// A well-formed ARN whose archive id this account never minted.
    Ghost(&'static str),
    /// No `ArchivingOptions` member at all.
    Unstated,
    /// An `ArchivingOptions` that states no `ArchiveArn`.
    StatedEmpty,
}

/// One row of the create table.
struct Row {
    case: &'static str,
    set: &'static str,
    destination: Destination,
}

/// An `ArchiveArn` a configuration set binds is resolved against Mail Manager's own store
/// before the set is created: a resolvable one is persisted and read back, and neither refusal
/// leaves a set behind.
#[tokio::test]
async fn a_bound_archive_arn_is_resolved_against_mail_manager_before_the_set_is_created() {
    let rows = [
        Row {
            case: "an archive of this Region",
            set: "archiving-set",
            destination: Destination::Live,
        },
        Row {
            case: "another archive of this Region",
            set: "second-archiving-set",
            destination: Destination::Second,
        },
        Row {
            case: "an archive of another Region",
            set: "foreign-archive-set",
            destination: Destination::Abroad,
        },
        Row {
            case: "an archive id this account never minted",
            set: "ghost-archive-set",
            destination: Destination::Ghost("0123456789abcdef0123456789abcdef"),
        },
        Row {
            case: "another archive id this account never minted",
            set: "second-ghost-archive-set",
            destination: Destination::Ghost("fedcba9876543210fedcba9876543210"),
        },
        Row {
            case: "archiving options stating no archive at all",
            set: "empty-options-set",
            destination: Destination::StatedEmpty,
        },
        Row {
            case: "no archiving options at all",
            set: "no-options-set",
            destination: Destination::Unstated,
        },
    ];

    let emulator = Emulator::new();
    let live = emulator.given_archive("setup", HOME, "home-archive").await;
    let second = emulator.given_archive("setup", HOME, "second-archive").await;
    let abroad = emulator
        .given_archive("setup", ABROAD, "foreign-archive")
        .await;

    for row in rows {
        let case = row.case;
        let (options, expected) = match &row.destination {
            Destination::Live => (
                Some(json!({ "ArchiveArn": live })),
                Ok(Some(live.clone())),
            ),
            Destination::Second => (
                Some(json!({ "ArchiveArn": second })),
                Ok(Some(second.clone())),
            ),
            Destination::Abroad => (
                Some(json!({ "ArchiveArn": abroad })),
                Err(out_of_region(HOME)),
            ),
            Destination::Ghost(id) => {
                let arn = archive_arn_of(HOME, id);
                (
                    Some(json!({ "ArchiveArn": arn })),
                    Err(does_not_exist(&arn)),
                )
            }
            Destination::StatedEmpty => (Some(json!({})), Ok(None)),
            Destination::Unstated => (None, Ok(None)),
        };

        let created = emulator.create_set(row.set, options).await;
        match expected {
            Ok(bound) => {
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: expected the set to be created, got {} {:?}",
                    created.status, created.body
                );
                // ROUND TRIP: the archive the set was bound to is what every read of the set
                // reports, and a set bound to none reports no `ArchivingOptions` at all.
                let read = emulator.read_set(row.set).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: expected the set to read back, got {} {:?}",
                    read.status, read.body
                );
                let reported = read.body.get("ArchivingOptions").cloned();
                let wanted = bound.map(|arn| json!({ "ArchiveArn": arn }));
                assert_eq!(
                    reported, wanted,
                    "case {case:?}: expected ArchivingOptions {wanted:?}, got {reported:?}"
                );
            }
            Err(message) => {
                assert_eq!(
                    created.status, 400,
                    "case {case:?}: expected the modelled input refusal, got {} {:?}",
                    created.status, created.body
                );
                assert_eq!(
                    created.error_code(),
                    "BadRequestException",
                    "case {case:?}: expected BadRequestException, got {:?}",
                    created.body
                );
                assert_eq!(
                    created.message(),
                    message,
                    "case {case:?}: expected {message:?}, got {:?}",
                    created.message()
                );
                // NOTHING was created: the set the refused request named does not exist.
                let read = emulator.read_set(row.set).await;
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: expected no set of that name to exist, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.error_code(),
                    "NotFoundException",
                    "case {case:?}: expected NotFoundException, got {:?}",
                    read.body
                );
                assert_eq!(
                    read.message(),
                    no_such_set(row.set),
                    "case {case:?}: expected {:?}, got {:?}",
                    no_such_set(row.set),
                    read.message()
                );
            }
        }
    }
}

/// An archive on its way out resolves to no destination: the same ARN that bound a set while
/// the archive was active is refused once `DeleteArchive` has marked it for deletion, which is
/// what makes the refusal a reading of Mail Manager's store rather than of the value's shape.
#[tokio::test]
async fn an_arn_whose_archive_takes_no_mail_binds_nothing() {
    let case = "an archive marked for deletion after it was minted";
    let emulator = Emulator::new();
    let archive = emulator
        .given_archive(case, HOME, "transient-archive")
        .await;
    let archive_id = archive
        .rsplit('/')
        .next()
        .expect("an archive ARN names its id")
        .to_string();

    let bound = emulator
        .create_set("bound-while-live", Some(json!({ "ArchiveArn": archive })))
        .await;
    assert_eq!(
        bound.status, 200,
        "case {case:?}: expected the live archive to bind, got {} {:?}",
        bound.status, bound.body
    );

    // "The archive has been marked for deletion … No further modifications can be made in this
    // state": from here the archive takes no mail, so it is no destination to bind.
    let deleted = emulator
        .mail_manager(HOME, "DeleteArchive", json!({ "ArchiveId": archive_id }))
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteArchive must answer 200, got {} {:?}",
        deleted.status, deleted.body
    );

    let refused = emulator
        .create_set("bound-when-gone", Some(json!({ "ArchiveArn": archive })))
        .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected the modelled input refusal, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.message(),
        does_not_exist(&archive),
        "case {case:?}: expected {:?}, got {:?}",
        does_not_exist(&archive),
        refused.message()
    );
}

/// Every message sent through a set bound to an archive is deposited into that archive, where
/// an archive search finds it — and a message sent through a set bound to none is not.
#[tokio::test]
async fn mail_sent_through_a_set_that_archives_is_deposited_in_its_archive() {
    let case = "a send through an archiving set and a send through a plain one";
    let archived_subject = "Quarterly report";
    let unarchived_subject = "Lunch plans";

    let emulator = Emulator::new();
    let archive = emulator.given_archive(case, HOME, "sent-mail").await;
    let archive_id = archive
        .rsplit('/')
        .next()
        .expect("an archive ARN names its id")
        .to_string();
    emulator.given_verified_sender(case).await;

    let archiving = emulator
        .create_set("archiving", Some(json!({ "ArchiveArn": archive })))
        .await;
    assert_eq!(
        archiving.status, 200,
        "case {case:?}: expected the archiving set to be created, got {} {:?}",
        archiving.status, archiving.body
    );
    let plain = emulator.create_set("plain", None).await;
    assert_eq!(
        plain.status, 200,
        "case {case:?}: expected the plain set to be created, got {} {:?}",
        plain.status, plain.body
    );

    emulator
        .send(case, archived_subject, Some("archiving"))
        .await;
    emulator.send(case, unarchived_subject, Some("plain")).await;

    let rows = emulator.archived_rows(case, &archive_id).await;
    let subjects: Vec<String> = rows
        .iter()
        .map(|row| {
            row["Subject"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a row carries its subject, got {row:?}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        subjects,
        vec![archived_subject.to_string()],
        "case {case:?}: expected only the message sent through the archiving set to be \
         archived, got {rows:?}"
    );

    let row = &rows[0];
    assert_eq!(
        row["From"].as_str(),
        Some(SENDER),
        "case {case:?}: expected the archived copy to carry its sender, got {row:?}"
    );
    assert_eq!(
        row["To"].as_str(),
        Some(RECIPIENT),
        "case {case:?}: expected the archived copy to carry its recipient, got {row:?}"
    );
    assert_eq!(
        row["Envelope"]["To"].as_array().cloned().unwrap_or_default(),
        vec![Value::String(RECIPIENT.to_string())],
        "case {case:?}: expected the envelope to name every recipient the send was accepted \
         for, got {row:?}"
    );
    assert_eq!(
        row["Envelope"]["From"].as_str(),
        Some(SENDER),
        "case {case:?}: expected the envelope to name the sending identity, got {row:?}"
    );
    assert!(
        row["ArchivedMessageId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the archived copy to carry an ArchivedMessageId, got {row:?}"
    );

    // The body the send carried is what the archive serves back for that copy.
    let archived_message_id = row["ArchivedMessageId"]
        .as_str()
        .expect("the row carries its id");
    let content = emulator
        .mail_manager(
            HOME,
            "GetArchiveMessageContent",
            json!({ "ArchivedMessageId": archived_message_id }),
        )
        .await;
    assert_eq!(
        content.status, 200,
        "case {case:?}: GetArchiveMessageContent must answer 200, got {} {:?}",
        content.status, content.body
    );
    let text = content.body["Body"]["Text"].as_str().unwrap_or_default();
    assert!(
        text.contains(&format!("the body of {archived_subject}")),
        "case {case:?}: expected the archived copy to hold the body that was sent, got {:?}",
        content.body
    );
}

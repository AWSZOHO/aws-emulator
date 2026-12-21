// SPDX-License-Identifier: CC0-1.0

//! A Data API call that authorizes with SECRETS MANAGER is served only when the
//! data warehouse AUTHENTICATES the credentials that secret holds — driven
//! end-to-end over the wire against the Data API mounted beside the control
//! plane that owns the warehouse and the service that owns the secret.
//!
//! The RULE under test: `SecretArn` names a secret that "contains credentials to
//! connect to the database you specify", so the call is a database CONNECTION
//! made with the user name and password that secret holds. A pair the warehouse
//! does not authenticate opens no connection: the backend ends the attempt with
//! its own fatal line, and the Data API answers a catalogue read with that line
//! as a `ValidationException` (HTTP 400) and a submitted statement as a
//! statement that FAILED carrying it. Each call reads the secret's value AS IT
//! STANDS, so a corrected secret authenticates the very next call and no call
//! before it.
//!
//! The rows span what the rule generalises over: the password the secret holds
//! (another password, the same one in another case, none at all, the one the
//! warehouse holds), the operation the credentials are presented through (both
//! catalogue readers, the single submit and the batch submit), and whether the
//! secret has since been corrected. A warehouse whose admin password the control
//! plane MANAGES is the other end of it: the secret that control plane minted for
//! the namespace holds that administrator's real credentials, so a call
//! authorizing with it is authenticated and its statement finishes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_redshiftdata_redshiftdata::EmulatedService;

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The warehouse this suite reads the catalogue of: a serverless workgroup, the
/// namespace it is the compute of, the database that namespace is created with
/// and the administrator it is created under.
const WORKGROUP: &str = "ledger-wg";
const NAMESPACE: &str = "ledger-ns";
const DATABASE: &str = "ledgerdb";
const ADMIN_USER: &str = "ledgerowner";

/// The administrator's password, which only the warehouse's own control plane
/// holds — and the ones that are not it.
const ADMIN_PASSWORD: &str = "Pw9xZqLedger1";
const ANOTHER_PASSWORD: &str = "Pw9xZqLedger2";

/// The table the catalogue readers report, and the columns it is declared with.
const TABLE: &str = "ledger_items";
const COLUMNS: [&str; 2] = ["item_code", "amount"];

/// How long a wait for the workgroup to finish being created keeps looking, and
/// how often it looks. Generous: what is asserted is that the workgroup becomes
/// available at all, never how fast the host runs.
const AVAILABLE_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The statuses a statement's lifecycle ends at.
const TERMINAL: [&str; 3] = ["FINISHED", "FAILED", "ABORTED"];

/// The line a backend ends a connection attempt on when it will not authenticate
/// `user`.
///
/// Written here rather than read from the service, so a wrong sentence in the
/// implementation cannot make this suite pass. The fixed text is PostgreSQL's
/// own for an invalid password, which an Amazon Redshift endpoint carries, with
/// the severity the backend reports it under; the only variable part is the
/// account the login named.
fn authentication_failure(user: &str) -> String {
    format!("FATAL: password authentication failed for user \"{user}\"")
}

/// One router carrying the Data API beside Amazon Redshift Serverless and
/// Secrets Manager, over one shared engine — the way the assembled emulator runs
/// them, so the workgroup a request names is a workgroup that service really
/// serves and the secret it names is a secret that one really holds.
struct Warehouse {
    router: MultiServiceRouter,
}

impl Warehouse {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_redshiftserverless_redshiftserverless::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson1_1` call to the service whose signing name and target prefix
    /// are given.
    async fn json(
        &self,
        service: &str,
        prefix: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{service}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{prefix}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Data API call.
    async fn data(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.json("redshift-data", "RedshiftData", operation, body)
            .await
    }

    /// One Data API call that must answer 200.
    async fn data_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.data(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: {operation} must succeed for {body}, got {status} {response}"
        );
        response
    }

    /// One Amazon Redshift Serverless call that must answer 200.
    async fn serverless_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json("redshift-serverless", "RedshiftServerless", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: {operation} must succeed for {body}, got {status} {response}"
        );
        response
    }

    /// One Secrets Manager call that must answer 200.
    async fn secrets_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json("secretsmanager", "secretsmanager", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: {operation} must succeed for {body}, got {status} {response}"
        );
        response
    }

    /// Create the namespace and the workgroup this suite reads, and wait until
    /// the workgroup reports it is available — only an available workgroup
    /// serves a connection, and a create leaves it in a transient status that
    /// settles on its own with nobody calling.
    async fn create_warehouse(&self) {
        self.create_warehouse_named(
            NAMESPACE,
            WORKGROUP,
            &json!({
                "namespaceName": NAMESPACE,
                "dbName": DATABASE,
                "adminUsername": ADMIN_USER,
                "adminUserPassword": ADMIN_PASSWORD,
            }),
        )
        .await;
    }

    /// Create the namespace `create` describes and the workgroup `workgroup` on it, and wait
    /// until that workgroup reports it is available.
    async fn create_warehouse_named(&self, namespace: &str, workgroup: &str, create: &Value) {
        self.serverless_ok("the warehouse", "CreateNamespace", create)
            .await;
        self.serverless_ok(
            "the warehouse",
            "CreateWorkgroup",
            &json!({"workgroupName": workgroup, "namespaceName": namespace}),
        )
        .await;
        let deadline = Instant::now() + AVAILABLE_DEADLINE;
        loop {
            let read = self
                .serverless_ok(
                    "the warehouse",
                    "GetWorkgroup",
                    &json!({"workgroupName": workgroup}),
                )
                .await;
            if read["workgroup"]["status"] == json!("AVAILABLE") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the workgroup never reported AVAILABLE, last read {read}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Create a secret named `name` holding `username`/`password`, and answer its
    /// ARN.
    ///
    /// `ClientRequestToken` is required by that service and has to be a version
    /// id of its modelled length (32..64), so it is built from the secret's own
    /// name.
    async fn create_secret(&self, name: &str, username: &str, password: &str) -> String {
        let created = self
            .secrets_ok(
                name,
                "CreateSecret",
                &json!({
                    "Name": name,
                    "SecretString": credentials(username, password).to_string(),
                    "ClientRequestToken": version_token(name, "created"),
                }),
            )
            .await;
        created["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("a created secret carries its ARN: {created}"))
            .to_string()
    }

    /// Write a new value into the secret `name`: the credentials
    /// `username`/`password`, which is what a rotation or a correction does.
    async fn put_secret(&self, case: &str, name: &str, username: &str, password: &str) {
        self.secrets_ok(
            case,
            "PutSecretValue",
            &json!({
                "SecretId": name,
                "SecretString": credentials(username, password).to_string(),
                "ClientRequestToken": version_token(name, case),
            }),
        )
        .await;
    }

    /// Submit `sql` authenticating with `secret`, wait for the statement to
    /// reach a terminal status, and answer the record `DescribeStatement`
    /// reports for it.
    async fn submit(&self, case: &str, operation: &str, secret: &str, sql: &str) -> Value {
        self.submit_on(case, operation, WORKGROUP, DATABASE, secret, sql)
            .await
    }

    /// [`Self::submit`] against the workgroup and database named here.
    async fn submit_on(
        &self,
        case: &str,
        operation: &str,
        workgroup: &str,
        database: &str,
        secret: &str,
        sql: &str,
    ) -> Value {
        let mut request = json!({
            "WorkgroupName": workgroup,
            "Database": database,
            "SecretArn": secret,
            "WaitTimeSeconds": 30,
        });
        if operation == "BatchExecuteStatement" {
            request["Sqls"] = json!([sql, "SELECT 1"]);
        } else {
            request["Sql"] = json!(sql);
        }
        let submitted = self.data_ok(case, operation, &request).await;
        let id = submitted["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a submission carries its Id: {submitted}"))
            .to_string();
        let deadline = Instant::now() + AVAILABLE_DEADLINE;
        loop {
            let described = self
                .data_ok(case, "DescribeStatement", &json!({"Id": &id}))
                .await;
            let status = described["Status"].as_str().unwrap_or_default().to_string();
            if TERMINAL.contains(&status.as_str()) {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: {sql} never reached a terminal status, last read {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// `ListTables` and `DescribeTable` for the table this suite created,
    /// authenticating with `secret`.
    fn catalogue_reads(secret: &str) -> [(&'static str, Value); 2] {
        [
            (
                "ListTables",
                json!({
                    "WorkgroupName": WORKGROUP,
                    "Database": DATABASE,
                    "SecretArn": secret,
                    "SchemaPattern": "public",
                    "TablePattern": TABLE,
                }),
            ),
            (
                "DescribeTable",
                json!({
                    "WorkgroupName": WORKGROUP,
                    "Database": DATABASE,
                    "SecretArn": secret,
                    "Schema": "public",
                    "Table": TABLE,
                }),
            ),
        ]
    }
}

/// The credentials document a secret holds.
fn credentials(username: &str, password: &str) -> Value {
    json!({"username": username, "password": password})
}

/// A version id of the length Secrets Manager models (32..64), built from the
/// secret's name and what is being written.
fn version_token(name: &str, label: &str) -> String {
    format!("{:0<36}", format!("{name}-{label}").replace('/', "-"))
}

/// The wire error code of an error body (`__type` without its namespace).
fn error_code(response: &Value) -> String {
    response["__type"]
        .as_str()
        .or_else(|| response["code"].as_str())
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The table names `ListTables` reported.
fn listed_tables(response: &Value) -> Vec<String> {
    response["Tables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|table| table["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The column names `DescribeTable` reported.
fn described_columns(response: &Value) -> Vec<String> {
    response["ColumnList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|column| column["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: a catalogue read authorizing with a secret is served only when the
/// warehouse authenticates the credentials that secret holds; one it does not is
/// refused with the backend's own fatal line as a `ValidationException` (400) —
/// and the secret's value is read on every call, so correcting it heals the very
/// same calls.
#[tokio::test]
async fn a_catalogue_read_is_served_only_through_credentials_the_warehouse_authenticates() {
    let warehouse = Warehouse::new();
    warehouse.create_warehouse().await;

    let right = warehouse
        .create_secret("warehouse/right", ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let created = warehouse
        .submit(
            "the table",
            "ExecuteStatement",
            &right,
            &format!(
                "create table {TABLE} ({} varchar(16), {} bigint)",
                COLUMNS[0], COLUMNS[1]
            ),
        )
        .await;
    assert_eq!(
        created["Status"], "FINISHED",
        "the table must be created through the correct secret, got {created}"
    );

    // What the correct secret reads, which is what a corrected one must read too.
    let mut served: Vec<(&str, Value)> = Vec::new();
    for (operation, request) in Warehouse::catalogue_reads(&right) {
        let read = warehouse.data_ok("the correct secret", operation, &request).await;
        served.push((operation, read));
    }
    assert_eq!(
        listed_tables(&served[0].1),
        vec![TABLE.to_string()],
        "the correct secret lists the table, got {}",
        served[0].1
    );
    assert_eq!(
        described_columns(&served[1].1),
        COLUMNS.map(str::to_string).to_vec(),
        "the correct secret describes the table's columns, got {}",
        served[1].1
    );

    // Each row is a secret whose password is not the administrator's, and whose
    // every catalogue read must therefore be refused. The rows differ in HOW the
    // password differs: another password, the same one in another case, and no
    // password at all.
    let rows = [
        ("another password", "warehouse/wrong", ANOTHER_PASSWORD),
        (
            "the password in another case",
            "warehouse/wrong-case",
            &ADMIN_PASSWORD.to_uppercase(),
        ),
        ("no password at all", "warehouse/empty", ""),
    ];
    let expected = authentication_failure(ADMIN_USER);
    for (case, name, password) in rows {
        let secret = warehouse.create_secret(name, ADMIN_USER, password).await;
        for (operation, request) in Warehouse::catalogue_reads(&secret) {
            let (status, refused) = warehouse.data(operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {operation} must be refused, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: {operation} expected ValidationException, got {refused}"
            );
            assert_eq!(
                refused["message"].as_str().or(refused["Message"].as_str()),
                Some(expected.as_str()),
                "case {case:?}: {operation} expected {expected:?}, got {refused}"
            );
        }

        // Correcting the secret heals exactly those calls: the same requests
        // now read the same catalogue the correct secret reads.
        warehouse
            .put_secret(case, name, ADMIN_USER, ADMIN_PASSWORD)
            .await;
        for (operation, request) in Warehouse::catalogue_reads(&secret) {
            let read = warehouse.data_ok(case, operation, &request).await;
            let (_, through_right) = served
                .iter()
                .find(|(served, _)| *served == operation)
                .expect("the correct secret read this operation too");
            assert_eq!(
                &read, through_right,
                "case {case:?}: a corrected secret must read what the correct secret reads \
                 ({through_right}), got {read}"
            );
        }
    }
}

/// RULE: a SUBMITTED statement is accepted and its connection made when it runs,
/// so credentials the warehouse does not authenticate are a statement that FAILED
/// carrying the backend's own fatal line — for a single submission and for a
/// batch alike — while the same submission through a secret it does
/// authenticate finishes.
#[tokio::test]
async fn a_submitted_statement_fails_on_credentials_the_warehouse_refuses() {
    let warehouse = Warehouse::new();
    warehouse.create_warehouse().await;

    let right = warehouse
        .create_secret("warehouse/submit-right", ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let wrong = warehouse
        .create_secret("warehouse/submit-wrong", ADMIN_USER, ANOTHER_PASSWORD)
        .await;
    let expected = authentication_failure(ADMIN_USER);

    for operation in ["ExecuteStatement", "BatchExecuteStatement"] {
        let refused = warehouse
            .submit(operation, operation, &wrong, "SELECT 1")
            .await;
        assert_eq!(
            refused["Status"], "FAILED",
            "case {operation}: a statement whose credentials the warehouse refuses must fail, \
             got {refused}"
        );
        // Every statement of the submission carries the backend's line, and so
        // does the submission itself: no statement of a batch whose connection
        // was refused ever ran, so the batch reports that refusal rather than a
        // summary of its queries.
        let reported: Vec<String> = match refused["SubStatements"].as_array() {
            Some(statements) => statements
                .iter()
                .map(|statement| statement["Error"].as_str().unwrap_or_default().to_string())
                .collect(),
            None => vec![refused["Error"].as_str().unwrap_or_default().to_string()],
        };
        assert!(
            !reported.is_empty() && reported.iter().all(|error| *error == expected),
            "case {operation}: every statement must carry the backend's fatal line \
             {expected:?}, got {reported:?} in {refused}"
        );
        assert_eq!(
            refused["Error"].as_str(),
            Some(expected.as_str()),
            "case {operation}: the submission itself must report the login the warehouse \
             refused, got {refused}"
        );

        let served = warehouse
            .submit(operation, operation, &right, "SELECT 1")
            .await;
        assert_eq!(
            served["Status"], "FINISHED",
            "case {operation}: the same submission through the warehouse's own credentials must \
             finish, got {served}"
        );
    }
}

/// The namespace, workgroup, database and administrator of the warehouse whose admin password
/// the control plane MANAGES — the namespace that supplies its own secret.
const MANAGED_NAMESPACE: &str = "managed-ns";
const MANAGED_WORKGROUP: &str = "managed-wg";
const MANAGED_DATABASE: &str = "managedledger";
const MANAGED_ADMIN_USER: &str = "pageowner";

/// RULE: a namespace whose admin password Amazon Redshift manages (`manageAdminPassword`)
/// reports a secret holding that admin user's REAL credentials — the service generated the
/// password and the caller supplied none, so the secret is the only way to obtain them — and
/// the warehouse authenticates them. A Data API call authorizing with that very secret is
/// therefore served: its statement reaches `FINISHED` with no error, and the catalogue it
/// wrote is readable through the same secret.
#[tokio::test]
async fn a_namespaces_own_managed_admin_secret_authenticates_every_data_api_call() {
    let warehouse = Warehouse::new();
    warehouse
        .create_warehouse_named(
            MANAGED_NAMESPACE,
            MANAGED_WORKGROUP,
            &json!({
                "namespaceName": MANAGED_NAMESPACE,
                "dbName": MANAGED_DATABASE,
                "adminUsername": MANAGED_ADMIN_USER,
                // The credential handling AWS recommends, and the one the console and the CDK
                // default to: the service manages the admin password.
                "manageAdminPassword": true,
            }),
        )
        .await;

    // The handle the namespace itself reports, taken exactly as a client takes it.
    let namespace = warehouse
        .serverless_ok(
            "the managed warehouse",
            "GetNamespace",
            &json!({"namespaceName": MANAGED_NAMESPACE}),
        )
        .await;
    let secret = namespace["namespace"]["adminPasswordSecretArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("a managed-password namespace reports its secret: {namespace}")
        })
        .to_string();

    // Each row is a statement submitted through that secret, through both submitting
    // operations: a database created, and a read of what the warehouse holds.
    let created_database = "managed_restore_target";
    let rows = [
        (
            "a database created through the managed secret",
            "ExecuteStatement",
            format!("CREATE DATABASE {created_database}"),
        ),
        (
            "a query submitted through the managed secret",
            "BatchExecuteStatement",
            "SELECT 1".to_string(),
        ),
    ];
    for (case, operation, sql) in rows {
        let ran = warehouse
            .submit_on(
                case,
                operation,
                MANAGED_WORKGROUP,
                MANAGED_DATABASE,
                &secret,
                &sql,
            )
            .await;
        assert_eq!(
            ran["Status"], "FINISHED",
            "case {case}: {sql} must finish through the namespace's own managed credentials, \
             got {ran}"
        );
        assert_eq!(
            ran["Error"].as_str(),
            None,
            "case {case}: a statement that finished carries no error, got {ran}"
        );
    }

    // The same secret authorizes a catalogue read, which names the database the statement
    // above created beside the one the namespace was provisioned with.
    let listed = warehouse
        .data_ok(
            "the managed secret",
            "ListDatabases",
            &json!({
                "WorkgroupName": MANAGED_WORKGROUP,
                "Database": MANAGED_DATABASE,
                "SecretArn": &secret,
            }),
        )
        .await;
    let databases: Vec<String> = listed["Databases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|database| database.as_str().unwrap_or_default().to_string())
        .collect();
    for expected in [MANAGED_DATABASE, created_database] {
        assert!(
            databases.iter().any(|database| database == expected),
            "the managed secret must list {expected:?}, got {databases:?}"
        );
    }

    // The other side of the rule: the same administrator with a password its managed secret
    // does not hold is still refused, in the backend's own words.
    let wrong = warehouse
        .create_secret("warehouse/managed-wrong", MANAGED_ADMIN_USER, ANOTHER_PASSWORD)
        .await;
    let refused = warehouse
        .submit_on(
            "a password the managed secret does not hold",
            "ExecuteStatement",
            MANAGED_WORKGROUP,
            MANAGED_DATABASE,
            &wrong,
            "SELECT 1",
        )
        .await;
    assert_eq!(
        refused["Status"], "FAILED",
        "a statement whose credentials the warehouse refuses must fail, got {refused}"
    );
    assert_eq!(
        refused["Error"].as_str(),
        Some(authentication_failure(MANAGED_ADMIN_USER).as_str()),
        "the refusal must carry the backend's own fatal line, got {refused}"
    );
}

// SPDX-License-Identifier: CC0-1.0

//! The analytics plane of an instance — `CreateAnalyticsWidget` and
//! `CreateAnalyticsDashboard`, the two halves each of them is updated by, the reads, the
//! listings, the searches and the deletes — driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one call:
//!
//! * a create stores what the request describes the resource by and the read reports it back,
//!   with the identifiers and the type the service derives — the widget's and the dashboard's
//!   ARN hanging off the instance's own, and the customer-managed type a caller's resource
//!   carries;
//! * each resource is updated in two halves, so a content update leaves the metadata as stored
//!   and a metadata update leaves the content as stored, and a member an update leaves out
//!   keeps its stored value;
//! * a name is unique within its instance, in the sentence each operation's own modelled shape
//!   states, and a rename onto the resource's own name is not a duplicate;
//! * a create carrying a `ClientToken` is idempotent in it;
//! * a listing narrows by `type` and pages over the stored resources in identifier order; a
//!   search narrows by the documented string fields, by a datetime property and by tags;
//! * a dashboard's widget that LINKS a saved widget names one of the instance's own, a widget
//!   a dashboard links cannot be deleted while the link stands, and a delete of either
//!   resource is observable through the read behind it.

use serde_json::{json, Value};

use super::harness::{connect_managed, looks_like_a_uuid, Answer, Connect, ABSENT_ID,
    RESOURCE_NOT_FOUND};

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// The smallest metric configuration a widget is defined by: one metric naming the measure it
/// renders (`smithy_query(query="shape",shape="AnalyticsWidgetMetricConfiguration")` -> only
/// `Metrics` is required, and only `MetricDefinition` inside each of its entries).
fn metric_configuration(metric_id: &str) -> Value {
    json!({ "Metrics": [{ "MetricDefinition": { "MetricId": metric_id } }] })
}

/// A widget presentation, as the member's documentation describes one: a JSON string naming
/// the presentation type and its spans.
fn presentation(presentation_type: &str, col_span: u32) -> String {
    json!({ "Type": presentation_type, "ColSpan": col_span, "RowSpan": 1 }).to_string()
}

impl Connect {
    /// `CreateAnalyticsWidget`: `PUT /analytics-widgets/{InstanceId}`.
    async fn create_widget(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/analytics-widgets/{instance_id}"),
            Some(body),
        )
        .await
    }

    /// `DescribeAnalyticsWidget`: `GET /analytics-widgets/{InstanceId}/{WidgetId}`.
    async fn describe_widget(&self, instance_id: &str, widget_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/analytics-widgets/{instance_id}/{widget_id}"),
            None,
        )
        .await
    }

    /// `UpdateAnalyticsWidgetContent`: `POST /analytics-widgets/{InstanceId}/{WidgetId}/content`.
    async fn update_widget_content(&self, instance_id: &str, widget_id: &str, body: Value) -> Answer {
        self.send_answer(
            "POST",
            &format!("/analytics-widgets/{instance_id}/{widget_id}/content"),
            Some(body),
        )
        .await
    }

    /// `UpdateAnalyticsWidgetMetadata`:
    /// `POST /analytics-widgets/{InstanceId}/{WidgetId}/metadata`.
    async fn update_widget_metadata(
        &self,
        instance_id: &str,
        widget_id: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/analytics-widgets/{instance_id}/{widget_id}/metadata"),
            Some(body),
        )
        .await
    }

    /// `DeleteAnalyticsWidget`: `DELETE /analytics-widgets/{InstanceId}/{WidgetId}`.
    async fn delete_widget(&self, instance_id: &str, widget_id: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/analytics-widgets/{instance_id}/{widget_id}"),
            None,
        )
        .await
    }

    /// `ListAnalyticsWidgets`: `GET /analytics-widgets/{InstanceId}` with its query string.
    async fn list_widgets(&self, instance_id: &str, query: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/analytics-widgets/{instance_id}{query}"),
            None,
        )
        .await
    }

    /// `SearchAnalyticsWidgets`: `POST /search-analytics-widgets`, request in the body.
    async fn search_widgets(&self, body: Value) -> Answer {
        self.send_answer("POST", "/search-analytics-widgets", Some(body))
            .await
    }

    /// `CreateAnalyticsDashboard`: `PUT /analytics-dashboards/{InstanceId}`.
    async fn create_dashboard(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/analytics-dashboards/{instance_id}"),
            Some(body),
        )
        .await
    }

    /// `DescribeAnalyticsDashboard`: `GET /analytics-dashboards/{InstanceId}/{DashboardId}`.
    async fn describe_dashboard(&self, instance_id: &str, dashboard_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/analytics-dashboards/{instance_id}/{dashboard_id}"),
            None,
        )
        .await
    }

    /// `UpdateAnalyticsDashboardContent`:
    /// `POST /analytics-dashboards/{InstanceId}/{DashboardId}/content`.
    async fn update_dashboard_content(
        &self,
        instance_id: &str,
        dashboard_id: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/analytics-dashboards/{instance_id}/{dashboard_id}/content"),
            Some(body),
        )
        .await
    }

    /// `UpdateAnalyticsDashboardMetadata`:
    /// `POST /analytics-dashboards/{InstanceId}/{DashboardId}/metadata`.
    async fn update_dashboard_metadata(
        &self,
        instance_id: &str,
        dashboard_id: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/analytics-dashboards/{instance_id}/{dashboard_id}/metadata"),
            Some(body),
        )
        .await
    }

    /// `DeleteAnalyticsDashboard`: `DELETE /analytics-dashboards/{InstanceId}/{DashboardId}`.
    async fn delete_dashboard(&self, instance_id: &str, dashboard_id: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/analytics-dashboards/{instance_id}/{dashboard_id}"),
            None,
        )
        .await
    }

    /// `ListAnalyticsDashboards`: `GET /analytics-dashboards/{InstanceId}` with its query.
    async fn list_dashboards(&self, instance_id: &str, query: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/analytics-dashboards/{instance_id}{query}"),
            None,
        )
        .await
    }

    /// `SearchAnalyticsDashboards`: `POST /search-analytics-dashboards`.
    async fn search_dashboards(&self, body: Value) -> Answer {
        self.send_answer("POST", "/search-analytics-dashboards", Some(body))
            .await
    }

    /// A widget this suite needs stored, handing back its `(WidgetId, WidgetArn)`.
    async fn stored_widget(&self, instance_id: &str, body: Value) -> (String, String) {
        let created = self.create_widget(instance_id, body.clone()).await;
        assert_eq!(
            created.status,
            200,
            "CreateAnalyticsWidget {body}: got {} {}",
            created.status,
            message_of(&created)
        );
        let member = |key: &str| {
            created.body[key]
                .as_str()
                .unwrap_or_else(|| panic!("CreateAnalyticsWidget answers {key}, got {}", created.body))
                .to_string()
        };
        (member("WidgetId"), member("WidgetArn"))
    }
}

/// A `CreateAnalyticsWidget` body, with the optional members a row carries.
fn widget_body(name: &str, status: &str, metric_id: &str, extra: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Status": status,
        "Presentation": presentation("TABLE", 2),
        "MetricConfiguration": metric_configuration(metric_id),
    });
    if let Some(members) = extra.as_object() {
        for (key, value) in members {
            body[key] = value.clone();
        }
    }
    body
}

/// RULE: a create stores the widget the request describes and the read reports it back — every
/// member as sent, the identifiers and the type the service derives, and no member the request
/// did not carry.
///
/// The rows differ along the optional members a create may carry (a description, a managed
/// template and its version, tags) and along the status values the model's enum declares, the
/// smallest create being one row of them.
#[tokio::test]
async fn a_created_widget_reads_back_as_it_was_created() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("awcreate")).await;

    let cases: [(&str, &str, &str, Value); 4] = [
        ("the smallest create", "PUBLISHED", "CONTACTS_HANDLED", json!({})),
        (
            "a saved draft with a description",
            "SAVED",
            "CONTACTS_QUEUED",
            json!({ "Description": "the queue table" }),
        ),
        (
            "a widget from a managed template",
            "PUBLISHED",
            "AVG_QUEUE_ANSWER_TIME",
            json!({ "TemplateType": "QUEUE_PERFORMANCE", "TemplateVersion": 3 }),
        ),
        (
            "a tagged widget",
            "PUBLISHED",
            "CONTACTS_ABANDONED",
            json!({ "Tags": { "team": "sales" } }),
        ),
    ];

    for (case, status, metric_id, extra) in cases {
        let body = widget_body(case, status, metric_id, extra);
        let (id, arn) = connect.stored_widget(&instance_id, body.clone()).await;
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: the widget's identifier has the form this service mints, got {id:?}"
        );
        let expected_arn = format!("{instance_arn}/analytics-widget/{id}");
        assert_eq!(
            arn, expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {arn:?}"
        );

        let read = connect.describe_widget(&instance_id, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: DescribeAnalyticsWidget got {} {}",
            read.status,
            message_of(&read)
        );
        let widget = &read.body["Widget"];
        assert_eq!(
            widget["Id"].as_str(),
            Some(id.as_str()),
            "case {case:?}: the read reports the created identifier, got {widget}"
        );
        assert_eq!(
            widget["Arn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: the read reports the created ARN, got {widget}"
        );
        assert_eq!(
            widget["Name"].as_str(),
            Some(case),
            "case {case:?}: the read reports the created name, got {widget}"
        );
        assert_eq!(
            widget["Status"].as_str(),
            Some(status),
            "case {case:?}: the read reports the created status, got {widget}"
        );
        assert_eq!(
            widget["Type"].as_str(),
            Some("CUSTOMER_MANAGED"),
            "case {case:?}: a widget a caller minted is customer-managed, got {widget}"
        );
        assert_eq!(
            widget["Presentation"].as_str(),
            body["Presentation"].as_str(),
            "case {case:?}: the read reports the created presentation, got {widget}"
        );
        assert_eq!(
            widget["MetricConfiguration"], body["MetricConfiguration"],
            "case {case:?}: the read reports the created metric configuration, got {widget}"
        );
        for member in ["Description", "TemplateType", "TemplateVersion", "Tags"] {
            assert_eq!(
                widget.get(member).cloned().unwrap_or(Value::Null),
                body.get(member).cloned().unwrap_or(Value::Null),
                "case {case:?}: {member} is reported exactly as the create carried it, got \
                 {widget}"
            );
        }
        assert!(
            widget["CreatedTime"].as_f64().is_some() && widget["LastModifiedTime"].as_f64().is_some(),
            "case {case:?}: the read reports when the widget was created and last modified, got \
             {widget}"
        );
        assert_eq!(
            widget["LastModifiedRegion"].as_str(),
            Some("us-east-1"),
            "case {case:?}: the read reports the region the write was signed for, got {widget}"
        );
    }
}

/// RULE: a widget is updated in two halves — the content update changes what it renders and the
/// metadata update changes what it is found by — and a member an update leaves out keeps the
/// value the store holds.
///
/// The rows differ along which half is updated and along which members of that half the
/// request carries.
#[tokio::test]
async fn each_widget_update_changes_only_its_own_half() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awupdate")).await;

    // (case, content members, metadata members, expected read members)
    let cases: [(&str, Value, Value, Value); 5] = [
        (
            "a presentation alone",
            json!({ "Presentation": presentation("CHART", 4) }),
            Value::Null,
            json!({ "Presentation": presentation("CHART", 4), "Name": "widget", "Status": "SAVED" }),
        ),
        (
            "a metric configuration alone",
            json!({ "MetricConfiguration": metric_configuration("CONTACTS_QUEUED") }),
            Value::Null,
            json!({
                "MetricConfiguration": metric_configuration("CONTACTS_QUEUED"),
                "Presentation": presentation("TABLE", 2),
                "Name": "widget",
            }),
        ),
        (
            "a name alone",
            Value::Null,
            json!({ "Name": "renamed widget" }),
            json!({
                "Name": "renamed widget",
                "Status": "SAVED",
                "Presentation": presentation("TABLE", 2),
            }),
        ),
        (
            "a status and a description",
            Value::Null,
            json!({ "Status": "PUBLISHED", "Description": "now published" }),
            json!({
                "Status": "PUBLISHED",
                "Description": "now published",
                "Name": "widget",
                "Presentation": presentation("TABLE", 2),
            }),
        ),
        (
            "both halves in turn",
            json!({ "TemplateType": "QUEUE_PERFORMANCE", "TemplateVersion": 2 }),
            json!({ "Name": "both halves" }),
            json!({
                "TemplateType": "QUEUE_PERFORMANCE",
                "TemplateVersion": 2,
                "Name": "both halves",
                "Status": "SAVED",
                "Presentation": presentation("TABLE", 2),
            }),
        ),
    ];

    for (case, content, metadata, expected) in cases {
        let (id, _) = connect
            .stored_widget(
                &instance_id,
                widget_body(
                    "widget",
                    "SAVED",
                    "CONTACTS_HANDLED",
                    json!({ "Description": "as created" }),
                ),
            )
            .await;

        if let Some(members) = content.as_object() {
            let answered = connect
                .update_widget_content(&instance_id, &id, Value::Object(members.clone()))
                .await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: UpdateAnalyticsWidgetContent got {} {}",
                answered.status,
                message_of(&answered)
            );
        }
        if let Some(members) = metadata.as_object() {
            let answered = connect
                .update_widget_metadata(&instance_id, &id, Value::Object(members.clone()))
                .await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: UpdateAnalyticsWidgetMetadata got {} {}",
                answered.status,
                message_of(&answered)
            );
        }

        let read = connect.describe_widget(&instance_id, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: DescribeAnalyticsWidget got {} {}",
            read.status,
            message_of(&read)
        );
        let widget = &read.body["Widget"];
        for (member, value) in expected.as_object().expect("the row's expected members") {
            assert_eq!(
                &widget[member.as_str()],
                value,
                "case {case:?}: expected {member} to read back as {value}, got {widget}"
            );
        }
        // The description is the one member every row created, so an update that does not
        // carry it leaves it standing.
        if metadata["Description"].is_null() {
            assert_eq!(
                widget["Description"].as_str(),
                Some("as created"),
                "case {case:?}: a member no update carried keeps its stored value, got {widget}"
            );
        }

        // Each row starts from its own widget, so the name it may rename onto is free again.
        let dropped = connect.delete_widget(&instance_id, &id).await;
        assert_eq!(
            dropped.status,
            200,
            "case {case:?}: DeleteAnalyticsWidget got {} {}",
            dropped.status,
            message_of(&dropped)
        );
    }
}

/// RULE: a widget's and a dashboard's name is unique within its instance — a create onto a name
/// the instance holds is the conflict its own modelled shape states, a rename onto a name
/// ANOTHER resource holds is the duplicate the metadata update's shape states, and a rename
/// onto the resource's own name changes nothing.
#[tokio::test]
async fn a_name_is_unique_within_the_instance_it_is_created_in() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awnames")).await;

    let (first, _) = connect
        .stored_widget(
            &instance_id,
            widget_body("taken", "SAVED", "CONTACTS_HANDLED", json!({})),
        )
        .await;
    let (second, _) = connect
        .stored_widget(
            &instance_id,
            widget_body("free", "SAVED", "CONTACTS_HANDLED", json!({})),
        )
        .await;

    let conflict = connect
        .create_widget(
            &instance_id,
            widget_body("taken", "SAVED", "CONTACTS_HANDLED", json!({})),
        )
        .await;
    assert_eq!(
        (conflict.status, conflict.error_code.as_str()),
        (409, "ResourceConflictException"),
        "a create onto a taken name: expected the modelled 409, got {} {} {}",
        conflict.status,
        conflict.error_code,
        conflict.body
    );
    assert_eq!(
        message_of(&conflict),
        "A resource already has that name.",
        "a create onto a taken name states this plane's sentence, got {}",
        conflict.body
    );

    let duplicate = connect
        .update_widget_metadata(&instance_id, &second, json!({ "Name": "taken" }))
        .await;
    assert_eq!(
        (duplicate.status, duplicate.error_code.as_str()),
        (409, "DuplicateResourceException"),
        "a rename onto another widget's name: expected the modelled 409, got {} {} {}",
        duplicate.status,
        duplicate.error_code,
        duplicate.body
    );
    assert_eq!(
        message_of(&duplicate),
        "A resource with the specified name already exists.",
        "a rename onto another widget's name states the metadata update's sentence, got {}",
        duplicate.body
    );

    let itself = connect
        .update_widget_metadata(&instance_id, &first, json!({ "Name": "taken" }))
        .await;
    assert_eq!(
        itself.status,
        200,
        "a rename onto the widget's own name is not a duplicate, got {} {}",
        itself.status,
        message_of(&itself)
    );

    // The same rule, in the dashboard plane's own two shapes.
    let dashboard = connect
        .create_dashboard(&instance_id, json!({ "Name": "board", "Status": "SAVED" }))
        .await;
    assert_eq!(
        dashboard.status,
        200,
        "CreateAnalyticsDashboard: got {} {}",
        dashboard.status,
        message_of(&dashboard)
    );
    let again = connect
        .create_dashboard(&instance_id, json!({ "Name": "board", "Status": "SAVED" }))
        .await;
    assert_eq!(
        (again.status, again.error_code.as_str()),
        (409, "ResourceConflictException"),
        "a dashboard create onto a taken name: expected the modelled 409, got {} {} {}",
        again.status,
        again.error_code,
        again.body
    );
}

/// RULE: a create carrying a `ClientToken` is idempotent in it — a repeat of that create reports
/// the resource the first call minted, and the collection holds one.
#[tokio::test]
async fn a_client_token_makes_a_create_idempotent() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awtoken")).await;
    let body = widget_body(
        "idempotent",
        "SAVED",
        "CONTACTS_HANDLED",
        json!({ "ClientToken": "a-caller-chosen-token" }),
    );

    let (first, first_arn) = connect.stored_widget(&instance_id, body.clone()).await;
    let (again, again_arn) = connect.stored_widget(&instance_id, body.clone()).await;
    assert_eq!(
        (again.as_str(), again_arn.as_str()),
        (first.as_str(), first_arn.as_str()),
        "a repeated create reports the widget the first call minted, got {again} {again_arn}"
    );

    let listed = connect.list_widgets(&instance_id, "").await;
    assert_eq!(
        listed.body["WidgetSummaryList"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "a repeated create leaves one widget behind, got {}",
        listed.body
    );

    // A create carrying no token is a create of its own, however alike the rest of it is.
    let (other, _) = connect
        .stored_widget(
            &instance_id,
            widget_body("another", "SAVED", "CONTACTS_HANDLED", json!({})),
        )
        .await;
    assert_ne!(
        other, first,
        "a create carrying no token mints its own widget, got {other}"
    );
}

/// RULE: a listing reports the stored resources of the instance it is scoped to as summaries,
/// narrowed by `type` where the request names one, in ascending identifier order, cutting a
/// page of at most the size the request asked for and carrying a token only while results
/// remain.
#[tokio::test]
async fn the_listings_page_over_what_is_stored() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awlist")).await;

    let mut stored: Vec<String> = Vec::new();
    for index in 0..4 {
        let (id, _) = connect
            .stored_widget(
                &instance_id,
                widget_body(
                    &format!("widget {index}"),
                    "SAVED",
                    "CONTACTS_HANDLED",
                    json!({}),
                ),
            )
            .await;
        stored.push(id);
    }
    stored.sort();

    for page_size in [1_usize, 2, 4, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match token.as_deref() {
                Some(cursor) => format!("?maxResults={page_size}&nextToken={cursor}"),
                None => format!("?maxResults={page_size}"),
            };
            let answer = connect.list_widgets(&instance_id, &query).await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: ListAnalyticsWidgets got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = answer.body["WidgetSummaryList"]
                .as_array()
                .unwrap_or_else(|| panic!("a WidgetSummaryList, got {}", answer.body));
            assert!(
                page.len() <= page_size,
                "case page size {page_size}: a page carries at most {page_size} summaries, got {}",
                page.len()
            );
            for entry in page {
                assert_eq!(
                    entry["Type"].as_str(),
                    Some("CUSTOMER_MANAGED"),
                    "case page size {page_size}: a summary reports the widget's type, got {entry}"
                );
                walked.push(
                    entry["Id"]
                        .as_str()
                        .unwrap_or_else(|| panic!("an Id on every summary, got {entry}"))
                        .to_string(),
                );
            }
            pages += 1;
            assert!(
                pages <= stored.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, stored,
            "case page size {page_size}: expected every widget once in identifier order, got \
             {walked:?}"
        );
    }

    // The type filter admits the kind it names and nothing else; a dashboard listing reads the
    // same way over its own collection.
    let created = connect
        .create_dashboard(&instance_id, json!({ "Name": "board", "Status": "SAVED" }))
        .await;
    assert_eq!(
        created.status,
        200,
        "CreateAnalyticsDashboard: got {} {}",
        created.status,
        message_of(&created)
    );
    let cases: [(&str, &str, usize); 4] = [
        ("the kind a caller's resources carry", "CUSTOMER_MANAGED", 4),
        ("the kind Amazon Web Services publishes", "AWS_MANAGED", 0),
        ("no filter at all", "", 4),
        ("the dashboard collection", "dashboards", 1),
    ];
    for (case, filter, expected) in cases {
        let answer = match filter {
            "dashboards" => connect.list_dashboards(&instance_id, "").await,
            "" => connect.list_widgets(&instance_id, "").await,
            kind => {
                connect
                    .list_widgets(&instance_id, &format!("?type={kind}"))
                    .await
            }
        };
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status,
            message_of(&answer)
        );
        let key = if filter == "dashboards" {
            "DashboardSummaryList"
        } else {
            "WidgetSummaryList"
        };
        let count = answer.body[key].as_array().map(Vec::len).unwrap_or_default();
        assert_eq!(
            count, expected,
            "case {case:?}: expected {expected} summaries, got {}",
            answer.body
        );
    }

    // A cursor this service never issued names no position in the scan.
    let refused = connect
        .list_widgets(&instance_id, "?nextToken=not-a-cursor")
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (400, "InvalidRequestException"),
        "an unissued cursor is refused, got {} {} {}",
        refused.status,
        refused.error_code,
        refused.body
    );
}

/// A leaf criteria node on `field`, comparing `value` the way `comparison` names.
fn on(field: &str, value: &str, comparison: &str) -> Value {
    json!({
        "StringCondition": {
            "FieldName": field,
            "Value": value,
            "ComparisonType": comparison,
        }
    })
}

/// The widget names a search answered with, sorted so a row states a SET.
fn searched_names(answer: &Answer, key: &str) -> Vec<String> {
    let mut names: Vec<String> = answer.body[key]
        .as_array()
        .unwrap_or_else(|| panic!("a {key} list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("a Name on every entry, got {entry}"))
                .to_string()
        })
        .collect();
    names.sort();
    names
}

/// The names a row expects, sorted the same way.
fn want(names: &[&str]) -> Vec<String> {
    let mut want: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    want.sort();
    want
}

/// RULE: a search reports the stored resources of the instance it is scoped to that its
/// criteria and its tag filter admit — a string condition on one of the documented fields, a
/// datetime condition on a property the resource publishes, and tag conditions read as an OR of
/// ANDs — counting every match rather than the page.
///
/// The rows cross the documented string fields with the comparisons the model's enum declares,
/// the datetime comparisons with a bound the stored resources fall inside and outside of, and a
/// field and a property no widget publishes.
#[tokio::test]
async fn the_search_admits_the_widgets_its_conditions_name() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awsearch")).await;
    let fixtures: [(&str, &str, Value); 3] = [
        (
            "Queue table",
            "PUBLISHED",
            json!({ "Description": "the queue table", "Tags": { "team": "sales" } }),
        ),
        (
            "Queue chart",
            "SAVED",
            json!({ "Description": "the queue chart", "Tags": { "team": "support" } }),
        ),
        ("Agent table", "SAVED", json!({})),
    ];
    for (name, status, extra) in fixtures {
        connect
            .stored_widget(
                &instance_id,
                widget_body(name, status, "CONTACTS_HANDLED", extra),
            )
            .await;
    }

    // A bound every stored widget was created after, and one it was created before: the store
    // is written by this test, so both sit on either side of its own run rather than naming any
    // recorded instant.
    let before_the_run = "2020-01-01T00:00:00Z";
    let after_the_run = "2999-01-01T00:00:00Z";
    let date_on = |field: &str, comparison: &str, minimum: &str, maximum: &str| {
        let mut condition = json!({ "FieldName": field, "ComparisonType": comparison });
        if !minimum.is_empty() {
            condition["MinValue"] = json!(minimum);
        }
        if !maximum.is_empty() {
            condition["MaxValue"] = json!(maximum);
        }
        json!({ "DateTimeCondition": condition })
    };

    let cases: [(&str, Value, Vec<String>); 15] = [
        (
            "no criteria at all",
            Value::Null,
            want(&["Queue table", "Queue chart", "Agent table"]),
        ),
        (
            "an exact name",
            on("name", "Queue table", "EXACT"),
            want(&["Queue table"]),
        ),
        (
            "a name prefix",
            on("name", "Queue", "STARTS_WITH"),
            want(&["Queue table", "Queue chart"]),
        ),
        (
            "a name fragment",
            on("name", "table", "CONTAINS"),
            want(&["Queue table", "Agent table"]),
        ),
        (
            "a description fragment",
            on("description", "chart", "CONTAINS"),
            want(&["Queue chart"]),
        ),
        (
            "a status",
            on("status", "SAVED", "EXACT"),
            want(&["Queue chart", "Agent table"]),
        ),
        (
            "the type a caller's widgets carry",
            on("type", "CUSTOMER_MANAGED", "EXACT"),
            want(&["Queue table", "Queue chart", "Agent table"]),
        ),
        (
            "an identity this service records for nothing",
            on("createdUser", "anyone", "CONTAINS"),
            want(&[]),
        ),
        (
            "an AND of a name and a status",
            json!({
                "AndConditions": [
                    on("name", "Queue", "STARTS_WITH"),
                    on("status", "SAVED", "EXACT"),
                ]
            }),
            want(&["Queue chart"]),
        ),
        (
            "an OR of two names",
            json!({
                "OrConditions": [
                    on("name", "Agent table", "EXACT"),
                    on("name", "Queue chart", "EXACT"),
                ]
            }),
            want(&["Agent table", "Queue chart"]),
        ),
        (
            "created at or after a bound they are all past",
            date_on("createdTime", "GREATER_THAN_OR_EQUAL_TO", before_the_run, ""),
            want(&["Queue table", "Queue chart", "Agent table"]),
        ),
        (
            "created before a bound none of them reaches",
            date_on("createdTime", "LESS_THAN", "", before_the_run),
            want(&[]),
        ),
        (
            "created inside a range around the run",
            date_on("createdTime", "RANGE", before_the_run, after_the_run),
            want(&["Queue table", "Queue chart", "Agent table"]),
        ),
        (
            "last modified at or after that bound",
            date_on("lastModifiedTime", "GREATER_THAN", before_the_run, ""),
            want(&["Queue table", "Queue chart", "Agent table"]),
        ),
        (
            "a datetime property no widget publishes",
            date_on("deletedTime", "GREATER_THAN", before_the_run, ""),
            want(&[]),
        ),
    ];

    for (case, criteria, expected) in cases {
        let mut body = json!({ "InstanceId": instance_id });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        let answer = connect.search_widgets(body).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status,
            message_of(&answer)
        );
        let actual = searched_names(&answer, "Widgets");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert_eq!(
            answer.body["ApproximateTotalCount"].as_i64(),
            Some(i64::try_from(expected.len()).expect("a small count")),
            "case {case:?}: the count is every match, got {}",
            answer.body
        );
    }

    // The tag filter narrows the same answer the criteria do.
    let tagged = connect
        .search_widgets(json!({
            "InstanceId": instance_id,
            "SearchFilter": { "TagFilter": { "TagCondition": { "TagKey": "team", "TagValue": "sales" } } },
        }))
        .await;
    assert_eq!(
        searched_names(&tagged, "Widgets"),
        want(&["Queue table"]),
        "a tag condition admits the widget carrying it, got {}",
        tagged.body
    );
}

/// RULE: a dashboard's widget that LINKS a saved widget names a widget of the same instance, so
/// a link to a widget nothing holds is refused rather than stored, a widget a dashboard links
/// cannot be deleted while the link stands, and a read reports the widgets the dashboard was
/// laid out with.
#[tokio::test]
async fn a_dashboard_links_the_saved_widgets_of_its_instance() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("adlinks")).await;
    let (widget_id, widget_arn) = connect
        .stored_widget(
            &instance_id,
            widget_body("linked", "PUBLISHED", "CONTACTS_HANDLED", json!({})),
        )
        .await;

    // A link to a widget this instance does not hold describes a dashboard that would report a
    // widget nothing holds.
    let unlinkable = connect
        .create_dashboard(
            &instance_id,
            json!({
                "Name": "broken",
                "Status": "SAVED",
                "Widgets": [{ "Id": ABSENT_ID }],
            }),
        )
        .await;
    assert_eq!(
        (unlinkable.status, unlinkable.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "a link to an absent widget: expected the modelled 404, got {} {} {}",
        unlinkable.status,
        unlinkable.error_code,
        unlinkable.body
    );
    assert_eq!(
        message_of(&unlinkable),
        RESOURCE_NOT_FOUND,
        "a link to an absent widget states this service's not-found sentence, got {}",
        unlinkable.body
    );
    let listed = connect.list_dashboards(&instance_id, "").await;
    assert_eq!(
        listed.body["DashboardSummaryList"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        0,
        "a refused create stores no dashboard, got {}",
        listed.body
    );

    // A dashboard laid out with one linked and one inline widget.
    let created = connect
        .create_dashboard(
            &instance_id,
            json!({
                "Name": "board",
                "Status": "PUBLISHED",
                "Widgets": [
                    { "Id": widget_id, "RefId": "linked-1" },
                    {
                        "Name": "inline",
                        "Presentation": presentation("SUMMARY_ROW", 1),
                        "MetricConfiguration": { "Metrics": [
                            { "MetricDefinition": { "MetricId": "CONTACTS_QUEUED" } }
                        ] },
                    },
                ],
            }),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "CreateAnalyticsDashboard: got {} {}",
        created.status,
        message_of(&created)
    );
    let dashboard_id = created.body["DashboardId"]
        .as_str()
        .unwrap_or_else(|| panic!("a DashboardId, got {}", created.body))
        .to_string();
    assert_eq!(
        created.body["DashboardArn"].as_str(),
        Some(format!("{instance_arn}/analytics-dashboard/{dashboard_id}").as_str()),
        "the dashboard's ARN hangs off the instance's own, got {}",
        created.body
    );

    let read = connect.describe_dashboard(&instance_id, &dashboard_id).await;
    assert_eq!(
        read.status,
        200,
        "DescribeAnalyticsDashboard: got {} {}",
        read.status,
        message_of(&read)
    );
    let widgets = read.body["Dashboard"]["Widgets"]
        .as_array()
        .unwrap_or_else(|| panic!("the widgets laid out on the dashboard, got {}", read.body));
    assert_eq!(
        widgets.len(),
        2,
        "the read reports the widgets the create laid out, got {}",
        read.body
    );
    assert_eq!(
        widgets[0]["Id"].as_str(),
        Some(widget_id.as_str()),
        "the first widget links the saved widget, got {}",
        read.body
    );
    assert_eq!(
        widgets[1]["Name"].as_str(),
        Some("inline"),
        "the second widget is the inline one, got {}",
        read.body
    );

    // While the link stands, the widget is in use.
    let in_use = connect.delete_widget(&instance_id, &widget_id).await;
    assert_eq!(
        (in_use.status, in_use.error_code.as_str()),
        (409, "ResourceInUseException"),
        "a linked widget cannot be deleted: expected the modelled 409, got {} {} {}",
        in_use.status,
        in_use.error_code,
        in_use.body
    );
    assert_eq!(
        in_use.body["ResourceId"].as_str(),
        Some(widget_arn.as_str()),
        "the refusal names the ARN of the widget in use, got {}",
        in_use.body
    );
    let still_there = connect.describe_widget(&instance_id, &widget_id).await;
    assert_eq!(
        still_there.status, 200,
        "a refused delete drops nothing, got {} {}",
        still_there.status, still_there.body
    );

    // An update that lays the dashboard out without the link releases the widget.
    let relaid = connect
        .update_dashboard_content(
            &instance_id,
            &dashboard_id,
            json!({
                "Widgets": [{
                    "Name": "inline",
                    "Presentation": presentation("SUMMARY_ROW", 1),
                }],
            }),
        )
        .await;
    assert_eq!(
        relaid.status,
        200,
        "UpdateAnalyticsDashboardContent: got {} {}",
        relaid.status,
        message_of(&relaid)
    );
    let dropped = connect.delete_widget(&instance_id, &widget_id).await;
    assert_eq!(
        dropped.status,
        200,
        "a widget no dashboard links is deletable, got {} {}",
        dropped.status,
        message_of(&dropped)
    );
    let gone = connect.describe_widget(&instance_id, &widget_id).await;
    assert_eq!(
        (gone.status, message_of(&gone).as_str()),
        (404, RESOURCE_NOT_FOUND),
        "the deleted widget is gone from the read behind it, got {} {}",
        gone.status,
        gone.body
    );

    // The dashboard's own delete is observable the same way.
    let deleted = connect
        .delete_dashboard(&instance_id, &dashboard_id)
        .await;
    assert_eq!(
        deleted.status,
        200,
        "DeleteAnalyticsDashboard: got {} {}",
        deleted.status,
        message_of(&deleted)
    );
    let absent = connect.describe_dashboard(&instance_id, &dashboard_id).await;
    assert_eq!(
        (absent.status, message_of(&absent).as_str()),
        (404, RESOURCE_NOT_FOUND),
        "the deleted dashboard is gone from the read behind it, got {} {}",
        absent.status,
        absent.body
    );
}

/// RULE: every operation of this plane resolves the instance it addresses and then the resource
/// inside it, so an instance this account does not hold and a resource that instance does not
/// hold are each this service's not-found refusal — never a success and never an empty answer.
///
/// The rows cross the two resources with the operations that address one.
#[tokio::test]
async fn an_unresolved_identifier_is_this_services_not_found_refusal() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("awmissing")).await;
    let (widget_id, _) = connect
        .stored_widget(
            &instance_id,
            widget_body("held", "SAVED", "CONTACTS_HANDLED", json!({})),
        )
        .await;
    let dashboard = connect
        .create_dashboard(&instance_id, json!({ "Name": "held", "Status": "SAVED" }))
        .await;
    let dashboard_id = dashboard.body["DashboardId"]
        .as_str()
        .unwrap_or_else(|| panic!("a DashboardId, got {}", dashboard.body))
        .to_string();

    let held_instance = instance_id.clone();
    let absent = ABSENT_ID.to_string();
    let cases: [(&str, String, String); 4] = [
        (
            "an instance this account does not hold",
            absent.clone(),
            widget_id.clone(),
        ),
        (
            "a widget the instance does not hold",
            held_instance.clone(),
            absent.clone(),
        ),
        (
            "an instance this account does not hold, for a dashboard",
            absent.clone(),
            dashboard_id.clone(),
        ),
        (
            "a dashboard the instance does not hold",
            held_instance.clone(),
            absent.clone(),
        ),
    ];

    for (index, (case, instance, resource)) in cases.into_iter().enumerate() {
        let widget_plane = index < 2;
        let answers = if widget_plane {
            vec![
                ("DescribeAnalyticsWidget", connect.describe_widget(&instance, &resource).await),
                (
                    "UpdateAnalyticsWidgetContent",
                    connect
                        .update_widget_content(
                            &instance,
                            &resource,
                            json!({ "Presentation": presentation("CHART", 1) }),
                        )
                        .await,
                ),
                (
                    "UpdateAnalyticsWidgetMetadata",
                    connect
                        .update_widget_metadata(&instance, &resource, json!({ "Status": "SAVED" }))
                        .await,
                ),
                ("DeleteAnalyticsWidget", connect.delete_widget(&instance, &resource).await),
            ]
        } else {
            vec![
                (
                    "DescribeAnalyticsDashboard",
                    connect.describe_dashboard(&instance, &resource).await,
                ),
                (
                    "UpdateAnalyticsDashboardContent",
                    connect
                        .update_dashboard_content(&instance, &resource, json!({ "TemplateVersion": 1 }))
                        .await,
                ),
                (
                    "UpdateAnalyticsDashboardMetadata",
                    connect
                        .update_dashboard_metadata(&instance, &resource, json!({ "Status": "SAVED" }))
                        .await,
                ),
                (
                    "DeleteAnalyticsDashboard",
                    connect.delete_dashboard(&instance, &resource).await,
                ),
            ]
        };
        for (operation, answer) in answers {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?} / {operation}: expected the modelled 404, got {} {} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            let actual = message_of(&answer);
            assert_eq!(
                actual, RESOURCE_NOT_FOUND,
                "case {case:?} / {operation}: expected {RESOURCE_NOT_FOUND:?}, got {actual:?}"
            );
        }
    }

    // The listings and the searches resolve the instance too, rather than reporting an empty
    // page for one this account does not hold.
    for (operation, answer) in [
        ("ListAnalyticsWidgets", connect.list_widgets(&absent, "").await),
        (
            "ListAnalyticsDashboards",
            connect.list_dashboards(&absent, "").await,
        ),
        (
            "SearchAnalyticsWidgets",
            connect.search_widgets(json!({ "InstanceId": absent })).await,
        ),
        (
            "SearchAnalyticsDashboards",
            connect
                .search_dashboards(json!({ "InstanceId": absent }))
                .await,
        ),
    ] {
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "{operation} of an absent instance: expected the modelled 404, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }
}

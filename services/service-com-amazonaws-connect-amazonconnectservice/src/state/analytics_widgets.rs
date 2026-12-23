// SPDX-License-Identifier: CC0-1.0

//! The analytics widgets of an instance: the record `CreateAnalyticsWidget` writes, the two
//! halves a widget's update may change, and the projections a read, a listing and a search of
//! them report.
//!
//! One concern, so one file. The store hangs off the instance the widgets belong to, the same
//! way every other resource inside an instance is kept, so an instance's delete drops its
//! widgets with it.
//!
//! A widget "defines the metrics, groupings, data segments, filters, and presentation of a
//! visualization" and can be linked from one or more dashboards
//! (`smithy_query(query="operation",operation="CreateAnalyticsWidget")`), which is why the
//! record is split the way the API is: the CONTENT a widget renders (its presentation and its
//! metric configuration, and the template they came from) is what
//! `UpdateAnalyticsWidgetContent` changes, and the METADATA it is found by (its name, its
//! description and its status) is what `UpdateAnalyticsWidgetMetadata` changes. Both leave the
//! other half as stored.
//!
//! A widget a caller mints is [`ANALYTICS_TYPE_CUSTOMER_MANAGED`]: the model's
//! `AnalyticsWidgetType` (`smithy_query(query="shape",shape="AnalyticsWidgetType")` ->
//! CUSTOMER_MANAGED, AWS_MANAGED) tells the widgets Amazon Web Services publishes from the
//! ones a caller created, and a create answers for the latter.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    AnalyticsWidgetDefinition, AnalyticsWidgetMetricConfiguration, AnalyticsWidgetSearchCriteria,
    AnalyticsWidgetSummary, ControlPlaneTagFilter, DateTimeCondition, StringCondition,
};

use super::{
    criteria_admits_dated, tag_filter_admits, tags_out, to_date_time, InstanceRecord,
    SearchCriteria, SearchableDates, SearchableFields,
};

/// How many analytics widgets one instance holds before `CreateAnalyticsWidget` refuses with
/// the modelled `LimitExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by `DeleteAnalyticsWidget` (and by
/// deleting the instance).
pub const ANALYTICS_WIDGETS_PER_INSTANCE_QUOTA: usize = 500;

/// The segment an analytics widget's ARN adds to its instance's own, named for the resource
/// the API publishes it as: a widget lives INSIDE an instance, so its ARN hangs off that
/// instance's own, the form every other resource of an instance takes here
/// (`arn:…:instance/<InstanceId>/analytics-widget/<WidgetId>`).
pub const ANALYTICS_WIDGET_SEGMENT: &str = "analytics-widget";

/// The `AnalyticsWidgetType` / `AnalyticsDashboardType` of a widget or dashboard a caller
/// created, from `com.amazonaws.connect#AnalyticsWidgetType` (see this module's header): the
/// other value of each of those enums belongs to the ones Amazon Web Services publishes, which
/// no create of this plane mints.
pub const ANALYTICS_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The page size `ListAnalyticsWidgets` and `SearchAnalyticsWidgets` report when the caller
/// sends no `MaxResults`: neither page-size member documents a default
/// (`smithy_query(query="operation",operation="ListAnalyticsWidgets")`), so the modelled
/// maximum of the shape they target (`MaxResult100`, range 1..100) stands in, for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as
/// one page can legally hold.
pub const ANALYTICS_WIDGETS_DEFAULT_PAGE_SIZE: usize = 100;

/// The `FieldName` values an analytics-widget search condition is compared against, from the
/// model's own note on the criteria's leaf
/// (`smithy_query(query="doc",shape="AnalyticsWidgetSearchCriteria",member="StringCondition")`
/// -> "The currently supported values for FieldName are name, description, status, type,
/// createdUser, and lastModifiedUser."), paired here with the record member each one reads
/// ([`AnalyticsWidgetRecord::searchable_fields`]).
pub const ANALYTICS_WIDGET_SEARCH_FIELDS: [&str; 6] = [
    "name",
    "description",
    "status",
    "type",
    "createdUser",
    "lastModifiedUser",
];

/// The datetime properties an analytics-widget search condition is compared against: the two
/// timestamp members the widget's own definition declares
/// (`smithy_query(query="shape",shape="AnalyticsWidgetDefinition")` -> `CreatedTime`,
/// `LastModifiedTime`), spelled the way that criteria's note spells its string fields — the
/// member name with a lowercase initial. The model names no datetime property for this search
/// in prose, so these are the properties the resource HAS; a condition on any other names
/// nothing this widget publishes and admits no widget.
pub const ANALYTICS_WIDGET_SEARCH_DATE_FIELDS: [&str; 2] = ["createdTime", "lastModifiedTime"];

/// One stored analytics widget, inside its instance.
#[derive(Debug, Clone)]
pub struct AnalyticsWidgetRecord {
    /// `WidgetId`: this widget's identifier, and this record's key in the instance.
    pub id: String,
    /// `WidgetArn`: the instance's own ARN plus the widget segment and this identifier.
    pub arn: String,
    /// `Name`: unique within the instance, which is what makes a same-name create a conflict.
    pub name: String,
    pub description: Option<String>,
    /// `Status`: one of the modelled `AnalyticsWidgetStatus` values, as created or as the
    /// metadata update last set it.
    pub status: String,
    /// `Type`: [`ANALYTICS_TYPE_CUSTOMER_MANAGED`] for a widget a caller minted.
    pub widget_type: String,
    /// The presentation JSON string, as the create or the content update last set it.
    pub presentation: String,
    /// The metric configuration, as the create or the content update last set it.
    pub metric_configuration: AnalyticsWidgetMetricConfiguration,
    /// The managed widget template this widget was created from, where it names one.
    pub template_type: Option<String>,
    /// That template's version, where the widget names one.
    pub template_version: Option<i32>,
    pub tags: BTreeMap<String, String>,
    /// The `ClientToken` the create carried, which is what makes a repeat of that create
    /// report the widget it already minted instead of minting a second one.
    pub client_token: Option<String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl AnalyticsWidgetRecord {
    /// The modelled `AnalyticsWidgetDefinition` shape `DescribeAnalyticsWidget` and
    /// `SearchAnalyticsWidgets` report.
    ///
    /// `Category` is reported by nothing: no operation of this plane takes one, so a stored
    /// widget carries none. `CreatedUser` and `LastModifiedUser` name the identity behind a
    /// call ([`crate::ops::types::CreatedByInfo`]), which this service records for no
    /// resource, so a read reports neither rather than naming an identity nothing
    /// established.
    #[must_use]
    pub fn to_definition(&self) -> AnalyticsWidgetDefinition {
        AnalyticsWidgetDefinition {
            arn: self.arn.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            status: self.status.clone(),
            r#type: self.widget_type.clone(),
            category: None,
            presentation: self.presentation.clone(),
            metric_configuration: self.metric_configuration.clone(),
            created_time: Some(to_date_time(self.created_time)),
            created_user: None,
            last_modified_region: Some(self.last_modified_region.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_user: None,
            template_type: self.template_type.clone(),
            template_version: self.template_version,
            tags: tags_out(&self.tags),
        }
    }

    /// The modelled `AnalyticsWidgetSummary` shape `ListAnalyticsWidgets` reports: the
    /// identifying members of the record, its status and its type.
    #[must_use]
    pub fn to_summary(&self) -> AnalyticsWidgetSummary {
        AnalyticsWidgetSummary {
            arn: self.arn.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            r#type: self.widget_type.clone(),
            last_modified_region: Some(self.last_modified_region.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
        }
    }

    /// The fields a search condition names this widget by ([`ANALYTICS_WIDGET_SEARCH_FIELDS`]),
    /// each paired with the value this record holds for it. The two identity fields hold
    /// nothing, for the reason [`Self::to_definition`] gives, so a condition on one of them
    /// admits no widget.
    #[must_use]
    pub fn searchable_fields(&self) -> [(&str, Option<&str>); 6] {
        [
            (ANALYTICS_WIDGET_SEARCH_FIELDS[0], Some(self.name.as_str())),
            (ANALYTICS_WIDGET_SEARCH_FIELDS[1], self.description.as_deref()),
            (ANALYTICS_WIDGET_SEARCH_FIELDS[2], Some(self.status.as_str())),
            (
                ANALYTICS_WIDGET_SEARCH_FIELDS[3],
                Some(self.widget_type.as_str()),
            ),
            (ANALYTICS_WIDGET_SEARCH_FIELDS[4], None),
            (ANALYTICS_WIDGET_SEARCH_FIELDS[5], None),
        ]
    }

    /// The datetime properties a search condition names this widget by
    /// ([`ANALYTICS_WIDGET_SEARCH_DATE_FIELDS`]), each paired with the instant this record
    /// holds for it.
    #[must_use]
    pub fn searchable_dates(&self) -> [(&str, Option<SystemTime>); 2] {
        [
            (
                ANALYTICS_WIDGET_SEARCH_DATE_FIELDS[0],
                Some(self.created_time),
            ),
            (
                ANALYTICS_WIDGET_SEARCH_DATE_FIELDS[1],
                Some(self.last_modified_time),
            ),
        ]
    }
}

/// The criteria `SearchAnalyticsWidgets` narrows by, read as [`super::resource_search`] reads
/// every control-plane search criteria of this service — with the datetime leaf this one
/// models beside the string leaf every criteria of the service carries.
impl SearchCriteria for AnalyticsWidgetSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }

    fn date_time_condition(&self) -> Option<&DateTimeCondition> {
        self.date_time_condition.as_ref()
    }
}

impl InstanceRecord {
    /// The id of this instance's analytics widget called `name`, if it has one. A widget's
    /// name is unique within its instance, which is what makes a same-name create a conflict
    /// and a same-name rename a duplicate.
    #[must_use]
    pub fn analytics_widget_id_named(&self, name: &str) -> Option<&str> {
        self.analytics_widgets
            .values()
            .find(|widget| widget.name == name)
            .map(|widget| widget.id.as_str())
    }

    /// The ARN an analytics widget of this instance carries: the instance's own ARN plus the
    /// widget segment and the widget's identifier.
    #[must_use]
    pub fn analytics_widget_arn(&self, widget_id: &str) -> String {
        format!("{}/{ANALYTICS_WIDGET_SEGMENT}/{widget_id}", self.arn)
    }

    /// The widget `CreateAnalyticsWidget` wrote for `client_token`, or `None` when no create
    /// carried that token. A repeated call with the token it was first given reports the
    /// widget it made rather than making a second one.
    #[must_use]
    pub fn analytics_widget_created_with_token(
        &self,
        client_token: &str,
    ) -> Option<&AnalyticsWidgetRecord> {
        self.analytics_widgets
            .values()
            .find(|widget| widget.client_token.as_deref() == Some(client_token))
    }

    /// Every analytics widget of this instance of `widget_type` where the listing names one,
    /// as the summaries a listing reports them, each paired with the identifier a page of them
    /// is cut on.
    ///
    /// A pure read of the store, walked over the instance's own records, which is what puts
    /// the answer in ascending identifier order — the order the records are kept in and the
    /// key a page cursor names ([`super::paginate`]).
    #[must_use]
    pub fn listed_analytics_widgets(
        &self,
        widget_type: Option<&str>,
    ) -> Vec<(String, AnalyticsWidgetSummary)> {
        self.analytics_widgets
            .values()
            .filter(|widget| widget_type.is_none_or(|wanted| widget.widget_type == wanted))
            .map(|widget| (widget.id.clone(), widget.to_summary()))
            .collect()
    }

    /// Every analytics widget of this instance the search `criteria` and `tag_filter` admit,
    /// each paired with the identifier a page of them is cut on and projected as the modelled
    /// shape a search reports.
    ///
    /// A pure read of the store, for the reason [`Self::listed_analytics_widgets`] gives.
    /// Criteria the request leaves out narrow nothing, so a search carrying neither reports
    /// every widget the instance holds.
    #[must_use]
    pub fn searched_analytics_widgets(
        &self,
        criteria: Option<&AnalyticsWidgetSearchCriteria>,
        tag_filter: Option<&ControlPlaneTagFilter>,
    ) -> Vec<(String, AnalyticsWidgetDefinition)> {
        self.analytics_widgets
            .values()
            .filter(|record| {
                let fields = record.searchable_fields();
                let fields: SearchableFields<'_> = &fields;
                let dates = record.searchable_dates();
                let dates: SearchableDates<'_> = &dates;
                criteria.is_none_or(|criteria| criteria_admits_dated(criteria, fields, dates))
                    && tag_filter.is_none_or(|filter| tag_filter_admits(filter, &record.tags))
            })
            .map(|record| (record.id.clone(), record.to_definition()))
            .collect()
    }
}

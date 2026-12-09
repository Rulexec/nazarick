//! `apply_config`: the change of the config in effect and of the schema.
//!
//! The daemon calls it when the human runs `nazarick-ctl reload` (`ConfigReload` in
//! `nazarick-server`). The build of the schema, the check of the values in use and the
//! replacement of the config run in one transaction of the store: no use case runs between
//! them.

use std::sync::Arc;

use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::Status;
use nazarick_core::schema::Schema;
use nazarick_store::repo::usage::{self, KindCount, NamedCount, Usage};
use nazarick_store::rusqlite::Transaction;
use serde_json::{Value, json};

use super::{Current, UseCases};

impl UseCases {
    /// Replaces the config in effect and the schema built from it. The result is the
    /// [`Current`] that was in effect before.
    ///
    /// The function runs in one transaction of the store. Inside, in this order: the build of
    /// the schema from `config`, the check of the values in use, then the replacement. An
    /// error changes nothing.
    ///
    /// A file that removes a project, a status, a field or a relation type that an item uses
    /// gives `conflict`, with the list of these values in `details.in_use`. The items that are
    /// deleted count too. A config from which `Schema::build` gives an error gives that error.
    ///
    /// The function is not a write of the base: it adds no row in `transactions` and no entry
    /// in the history.
    pub fn apply_config(&self, config: Config) -> Result<Arc<Current>> {
        self.store.transaction(|tx| {
            let schema = Schema::build(&config)?;
            check_in_use(tx, &config, &schema)?;
            let current = Arc::new(Current { config, schema });
            Ok(self.replace_current(current))
        })
    }
}

/// Refuses the config when it removes a value that an item uses. The error is `conflict`, and
/// `details.in_use` has the four lists. Each list has only the values that are in use.
fn check_in_use(tx: &Transaction<'_>, config: &Config, schema: &Schema) -> Result<()> {
    let usage = usage::usage(tx)?;
    let projects: Vec<NamedCount> = usage
        .projects
        .into_iter()
        .filter(|count| !config.is_project(&count.name))
        .collect();
    let statuses: Vec<KindCount> = usage
        .statuses
        .into_iter()
        .filter(|count| !config.is_status(count.kind, &Status(count.name.clone())))
        .collect();
    let fields: Vec<KindCount> = usage
        .fields
        .into_iter()
        .filter(|count| !config.is_field(count.kind, &count.name))
        .collect();
    let relation_types: Vec<NamedCount> = usage
        .relation_types
        .into_iter()
        .filter(|count| schema.relation(&count.name).is_none())
        .collect();
    let in_use = Usage {
        projects,
        statuses,
        fields,
        relation_types,
    };
    if in_use == Usage::default() {
        return Ok(());
    }
    let named = |list: &[NamedCount]| -> Vec<Value> {
        list.iter()
            .map(|count| json!({ "name": count.name, "count": count.count }))
            .collect()
    };
    let of_kind = |list: &[KindCount]| -> Vec<Value> {
        list.iter()
            .map(|count| {
                json!({
                    "kind": count.kind.as_str(),
                    "name": count.name,
                    "count": count.count,
                })
            })
            .collect()
    };
    Err(Error::new(
        ErrorCode::Conflict,
        "The config removes values that the items use. Change or move these items, or keep \
         the values in the config.",
        json!({
            "in_use": {
                "projects": named(&in_use.projects),
                "statuses": of_kind(&in_use.statuses),
                "fields": of_kind(&in_use.fields),
                "relation_types": named(&in_use.relation_types),
            }
        }),
    ))
}

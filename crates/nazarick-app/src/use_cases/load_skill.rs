//! The use case `load_skill`: the page of an item of the kind `skill` for an agent that will
//! follow the instructions of the skill.
//!
//! The page has no marker line, and it has no block that is phantom for the caller. The
//! lookup is in the kind `skill` only, and a deleted skill is not there: a deleted skill is
//! not an instruction to follow.

use nazarick_core::blocks::render_blocks;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{Item, Kind};
use nazarick_store::repo::items;
use serde_json::{Value, json};

use super::UseCases;
use super::item_full::item_row;
use super::reads::candidate_text;
use super::slug::check_slug;
use crate::block_view::visible_blocks;
use crate::caller::Caller;
use crate::dto::{LoadSkillRequest, LoadSkillResponse};

impl UseCases {
    /// Reads the page of the item of the kind `skill` with the slug `request.skill`.
    ///
    /// The page is the Markdown of the blocks that are not phantom for `caller`, with no
    /// marker line. The answer has the row of the item too.
    ///
    /// The rules, in their order:
    ///
    /// - A slug that does not agree with the rule of [`check_slug`] gives `invalid_argument`
    ///   for `skill`.
    /// - A `project` that is not a configured project gives `invalid_argument` for `project`.
    /// - The slug is the slug of no item of the kind `skill`, the item is deleted, the caller
    ///   does not see its project (a read without an identity in a project with
    ///   `anonymous_reads: false`), or the item is not in `project`: the error is `not_found`
    ///   for `skill`. The four cases give the same error: the skill is not there for the
    ///   caller.
    /// - A slug that skills in two projects or more have (a slug is unique in one project
    ///   only) gives `invalid_argument` for `skill`, with the list of the candidates in
    ///   `details.candidates`. `project` selects one of them.
    pub fn load_skill(
        &self,
        caller: &Caller,
        request: LoadSkillRequest,
    ) -> Result<LoadSkillResponse> {
        if let Err(error) = check_slug(&request.skill) {
            // The error of `check_slug` names the field `slug`. The argument is `skill` here.
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                error.message,
                json!({ "field": "skill" }),
            ));
        }
        // The config in effect: `nazarick-ctl reload` can replace it while the daemon runs.
        let current = self.current();
        if let Some(project) = request.project.as_deref()
            && !current.config.is_project(project)
        {
            return Err(Error::invalid(
                "project",
                format!("`{project}` is not a configured project."),
            ));
        }
        self.store.read(|conn| {
            // The lookup is in the kind `skill` only, and a deleted skill is not there: a
            // deleted skill is not an instruction to follow. A skill of a project that the
            // caller does not see is not there either. So is a skill of another project than
            // `project`. The candidates are in the order of the ids.
            let mut candidates: Vec<Item> = items::find_by_slug(conn, &request.skill)?
                .into_iter()
                .filter(|item| item.kind == Kind::Skill)
                .filter(|item| item.deleted_at.is_none())
                .filter(|item| caller.sees(item.project.as_deref()))
                .filter(|item| {
                    request
                        .project
                        .as_deref()
                        .is_none_or(|project| item.project.as_deref() == Some(project))
                })
                .collect();
            let skill = match candidates.len() {
                0 => return Err(Error::not_found("skill", &request.skill)),
                1 => candidates.remove(0),
                _ => return Err(two_projects_or_more(&request.skill, &candidates)),
            };
            let markdown = render_blocks(&visible_blocks(conn, skill.id, caller)?);
            Ok(LoadSkillResponse {
                item: item_row(&skill),
                markdown,
            })
        })
    }
}

/// The error of a slug that two skills or more have, when `project` does not select one. The
/// form is the form of the error of `get_item` for a slug in two projects, with the field
/// `skill`: the list of the candidates is in `details.candidates`.
fn two_projects_or_more(slug: &str, skills: &[Item]) -> Error {
    let list: Vec<String> = skills.iter().map(candidate_text).collect();
    let candidates: Vec<Value> = skills
        .iter()
        .map(|skill| json!({ "id": skill.id, "project": skill.project }))
        .collect();
    let mut error = Error::invalid(
        "skill",
        format!(
            "The slug `{slug}` is the slug of {} skills: {}. Give the argument `project` to \
             choose one.",
            candidates.len(),
            list.join(", ")
        ),
    );
    error.details["candidates"] = Value::Array(candidates);
    error
}

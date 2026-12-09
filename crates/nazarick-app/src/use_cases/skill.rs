//! The skill page (FR-58): the text of `skills/nazarick/SKILL.md`, for the agents that use
//! Nazarick through MCP. The command `nazarick-ctl skill` prints it, and `nazarick-ctl skill
//! --write` writes the file; the command `nazarick skill` of the other binary prints the file
//! as the binary has it at its build. The commands need no daemon, so the lists come from the
//! built-in schema and from the constants of [`super::describe`].

use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::Kind;
use nazarick_core::schema::Schema;

use super::describe::{ERROR_CODES, TOOLS, describe_kind};
use crate::dto::{DescribeDefaults, DescribeOutput};

/// The names of the operations of `update_item`: the value of the key `op`.
pub const OPERATIONS: [&str; 12] = [
    "replace_block",
    "insert_blocks",
    "delete_block",
    "set_block_gate",
    "set_title",
    "set_slug",
    "set_project",
    "set_status",
    "set_fields",
    "set_tags",
    "add_relation",
    "remove_relation",
];

/// The titles of the 10 sections of the skill page.
pub const SECTIONS: [&str; 10] = [
    "When to use Nazarick",
    "The identity step",
    "`search`",
    "`ask`",
    "`get_item`",
    "`update_item`",
    "How a block is addressed",
    "The gate",
    "The error codes",
    "The tools without MCP",
];

/// The default path of the file that `nazarick-ctl skill --write` writes, relative to the current
/// directory.
pub const DEFAULT_SKILL_PATH: &str = "skills/nazarick/SKILL.md";

/// The answer of `describe` for the built-in schema: the skill page needs no daemon, so it
/// takes the kinds from there. The other lists are the constants.
pub fn standalone_describe() -> Result<DescribeOutput> {
    let schema = Schema::build(&Default::default())?;
    let kinds = Kind::ALL
        .iter()
        .map(|kind| describe_kind(&schema, *kind))
        .collect();
    Ok(DescribeOutput {
        version: env!("CARGO_PKG_VERSION").to_string(),
        kinds,
        relation_types: Vec::new(),
        projects: Vec::new(),
        defaults: DescribeDefaults { trunks: Vec::new() },
        tools: TOOLS.iter().map(|tool| tool.to_string()).collect(),
        cli: Vec::new(),
    })
}

/// The text of the skill page (FR-58). It ends with one line break, as a file does. The text
/// depends on no config and on no database, so it is the same on each machine.
pub fn skill_text(describe: &DescribeOutput) -> String {
    let mut lines: Vec<String> = Vec::new();

    lines.push("---".to_string());
    lines.push("name: nazarick".to_string());
    lines.push(
        "description: Use when an agent must keep or find the plans, the tasks, the memory, \
         the skills and the docs of a project in the knowledge base Nazarick, through its MCP \
         tools (identity, search, ask, get_item, update_item, gates)."
            .to_string(),
    );
    lines.push("---".to_string());
    lines.push(String::new());
    lines.push("# Nazarick".to_string());
    lines.push(String::new());
    lines.push(format!(
        "Nazarick {} is a knowledge base with pages of blocks.",
        describe.version
    ));

    // 1
    lines.push(String::new());
    lines.push(format!("## 1. {}", SECTIONS[0]));
    lines.push(String::new());
    lines.push(
        "The plans, the tasks, the memory, the skills and the docs of the user are in one \
         base. Use it before a web search or a guess."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("The kinds of the items:".to_string());
    for kind in &describe.kinds {
        lines.push(format!("- `{}`", kind.name.as_str()));
    }
    lines.push(String::new());
    lines.push("The tools of MCP:".to_string());
    lines.push(format!(
        "- {}",
        TOOLS
            .iter()
            .map(|t| format!("`{t}`"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    lines.push(String::new());
    lines.push(
        "`describe` gives the statuses, the fields and the relation types of this Nazarick: \
         call it before a write."
            .to_string(),
    );

    // 2
    lines.push(String::new());
    lines.push(format!("## 2. {}", SECTIONS[1]));
    lines.push(String::new());
    lines.push(
        "Call `identity` before a write: each tool of a write needs the token of the \
        identity. The tools of a read need no token: `describe`, `search`, `ask`, \
        `list_items`, `get_item`, `graph` and `load_skill`. A read with no token has the \
        view of the human: each block with an open gate is phantom for you, and the items \
        of a project with `anonymous_reads: false` are not in the answer. Give the token \
        when you have one: the flags are then the flags of your identity."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("The arguments:".to_string());
    lines.push("- `name`: the name of the agent.".to_string());
    lines.push("- `workspace`: the workspace: an id or a path.".to_string());
    lines.push("- `branch`: the branch.".to_string());
    lines.push(
        "- `project`: the name of a configured project. Nazarick finds it from the workspace \
         when the argument is omitted: a value of `projects.<name>.workspaces` that is the \
         workspace, or a path pattern that agrees with it. A pattern has one `*` at the end, \
         for example `/Users/u/some_project/*`, and agrees with that directory and with each \
         path below it."
            .to_string(),
    );
    lines.push(
        "- `gate`: the label of the gate. It is mandatory on a branch that is not a trunk."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "The answer has the token (`token`) and the identity. Nazarick shows the token one \
         time only. Give the token in the argument `token` on each other call. `whoami` gives \
         the identity of a token: the name, the workspace, the branch and the gate."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "The gate on a branch that is not the trunk: the blocks that you write there are \
         phantom for the other branches until the gate is released (see section 8)."
            .to_string(),
    );

    // 3
    lines.push(String::new());
    lines.push(format!("## 3. {}", SECTIONS[2]));
    lines.push(String::new());
    lines.push(
        "`kinds` is required: the call fails with `invalid_argument` when the list is empty. \
         The arguments are `query`, `kinds`, and the optional filters `projects`, `status`, \
         `tags`, `mentions`, `related_to`, `updated_after` and `updated_before`. `limit` is \
         the maximum number of blocks in the answer."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("The matching is lexical: there is no model and no vector index.".to_string());
    lines.push(String::new());
    lines.push("The examples of FR-32:".to_string());
    lines
        .push("- `workforce` finds a block that contains only `workforceFilterStore`.".to_string());
    lines.push("- `фильтр` finds blocks that contain `фильтра` and `фильтров`.".to_string());
    lines.push("- `logscanr` finds `logscanner`.".to_string());
    lines.push("- `\"load step\"` finds the phrase and does not find `step to load`.".to_string());
    lines.push("- A search with `kinds: [plan]` never returns a memory block.".to_string());
    lines.push("- A search with the default `status` never returns a completed task.".to_string());
    lines.push(String::new());
    lines.push(
        "The meaning of `matched`: each block of the answer has the list of the terms of the \
         query that matched it, with how each one matched: `exact`, `stem`, `identifier`, \
         `substring`, or `typo: <word>` when Nazarick replaced the term by the nearest \
         vocabulary word."
            .to_string(),
    );

    // 4
    lines.push(String::new());
    lines.push(format!("## 4. {}", SECTIONS[3]));
    lines.push(String::new());
    lines.push(
        "Use `ask` when the question is a sentence and you want the blocks that answer it \
         with the relations between their items. Use `search` when you know the words: it \
         has the filters of the items."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "The answer has blocks, not pages: the items with their matching blocks, the \
         relations between these items, and `fallback`. Version 1 has no model: the answer \
         is always the lexical answer, with `fallback: true` and `fallback_reason: \
         \"no_llm\"`. Read the blocks, and make the answer yourself."
            .to_string(),
    );

    // 5
    lines.push(String::new());
    lines.push(format!("## 5. {}", SECTIONS[4]));
    lines.push(String::new());
    lines.push(
        "`item` is the id of the item as digits, or its slug. `format` selects the form of \
         the page:"
            .to_string(),
    );
    lines.push(
        "- `blocks` (the default): the list of the blocks. Each block has its `id`, its text, \
         and its flags: the gate, the origin, and whether it is phantom for you."
            .to_string(),
    );
    lines.push(
        "- `markdown`: the page as one Markdown text. A marker line `<!-- nz:<id> -->` follows \
         each block (see section 7)."
            .to_string(),
    );
    lines.push(
        "- `clean`: the page as one Markdown text, with no marker line, and without the blocks \
         that are phantom for you."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "A slug is unique in one project. Two projects can have the same slug. When a slug \
         is in more than one project, Nazarick gives `invalid_argument` with the list of the \
         candidates in `details.candidates`. Give the argument `project` to get the item of \
         that project, for example `nazarick cli get_item todo-list --project sample_app`. The \
         same argument is on `graph`."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "The answer has the `version` of the item. Read an item before an `update_item`, to \
         get the version and the ids of the blocks. The answer has also `token_count` in \
         each item: the count of the tokens of the page in the format `markdown`."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "`load_skill` reads the page of an item of the kind `skill`: `{skill, project?}`. \
         `skill` is the slug of the item, and `project` is the name of its project. The page \
         is as in the format `clean`: it has no marker line, and it has no block that is \
         phantom for you. Read the page before you follow the instructions of a skill. A \
         deleted skill gives `not_found`."
            .to_string(),
    );

    // 6
    lines.push(String::new());
    lines.push(format!("## 6. {}", SECTIONS[5]));
    lines.push(String::new());
    lines.push(
        "`id` is the id of the item. `ops` is the list of the operations, in their order. \
         `expected_version` is the version of the item that you read: read, change, write \
         with the version of the read. A difference gives `conflict`: read the item again, \
         make your change on the new text, and write again."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("The operations. Each one is one object with the key `op`:".to_string());
    lines.push("- `replace_block`: `block_id`, `markdown`.".to_string());
    lines.push(
        "- `insert_blocks`: `after` (a block id, `start` or `end`) and `markdown`.".to_string(),
    );
    lines.push("- `delete_block`: `block_id`.".to_string());
    lines.push(
        "- `set_block_gate`: `block_id` and `gate`. An empty `gate` clears the gate of the \
         block."
            .to_string(),
    );
    lines.push("- `set_title`: `title`.".to_string());
    lines.push("- `set_slug`: `slug`.".to_string());
    lines.push(
        "- `set_project`: `project`. The name of a configured project. An empty text removes \
         the project."
            .to_string(),
    );
    lines.push("- `set_status`: `status`.".to_string());
    lines.push("- `set_fields`: `fields`. A value `null` removes the field.".to_string());
    lines.push("- `set_tags`: `tags`.".to_string());
    lines.push("- `add_relation`: `type` and `to` (an item id, a key or a slug).".to_string());
    lines.push("- `remove_relation`: `type` and `to`.".to_string());
    lines.push(String::new());
    lines.push(
        "A block id in `block_id` or `after` can have the prefix `nz:` of the format \
         `markdown`. Nazarick removes it: `nz:jhgvaq52` and `jhgvaq52` name the same block."
            .to_string(),
    );

    // 7
    lines.push(String::new());
    lines.push(format!("## 7. {}", SECTIONS[6]));
    lines.push(String::new());
    lines.push(
        "A page is a list of blocks, and each block has an id (`id` in the format `blocks`). \
         The operations of `update_item` name a block by this id: `block_id` in \
         `replace_block`, `delete_block` and `set_block_gate`, and `after` in \
         `insert_blocks`."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(
        "In the format `markdown`, the comment `<!-- nz:<id> -->` follows each block: it is \
         the same id. Thus you can copy `nz:<id>` from the comment and give it to `block_id` \
         or `after`. When you change a page in Markdown, keep the comment of each block that \
         you keep, so the history of the block continues."
            .to_string(),
    );

    // 8
    lines.push(String::new());
    lines.push(format!("## 8. {}", SECTIONS[7]));
    lines.push(String::new());
    lines.push(
        "A phantom block is a block with a gate that is still open. Nazarick hides no block: \
         each read gives each block with its two flags. When a block has `phantom_for_you: \
         true`, do not use its text and do not change it: for you, the block is not there. \
         The flag is `false` when your identity has the branch of the origin of the block, \
         or the gate of the block."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("When to release the gate: when the work is in the trunk.".to_string());
    lines.push(
        "- `release_gate` makes the content of the blocks part of the trunk. `gates` is the \
         list of the labels. Each gate must exist and be `open`."
            .to_string(),
    );
    lines.push(
        "- `discard_gate` removes the blocks. `dry_run` is `true` by default: the call lists \
         the blocks and changes nothing. `false` deletes them."
            .to_string(),
    );
    lines.push(
        "- `rename_gate` changes the label of a gate: `from` (a gate that is `open`) and `to` \
         (a label that is `open` or new)."
            .to_string(),
    );
    lines.push("- `gates` lists the gates, by `state` or by `branch`.".to_string());

    // 9
    lines.push(String::new());
    lines.push(format!("## 9. {}", SECTIONS[8]));
    lines.push(String::new());
    lines.push(
        "An error has the form `{code, message, details}`. The 6 codes and what to do:".to_string(),
    );
    for code in action_codes() {
        lines.push(code);
    }

    // 10
    lines.push(String::new());
    lines.push(format!("## 10. {}", SECTIONS[9]));
    lines.push(String::new());
    lines.push(
        "When you cannot use MCP and you can run a command, `nazarick cli` runs the same 17 \
         tools. Each command makes one session of MCP: the arguments, the answers and the \
         identity are those of the tools."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("```".to_string());
    lines.push("nazarick skill".to_string());
    lines.push("nazarick cli".to_string());
    lines.push("nazarick cli help <tool>".to_string());
    lines.push("nazarick load-skill <slug>".to_string());
    lines.push(
        "nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> \
         --branch <branch>"
            .to_string(),
    );
    lines.push(
        "nazarick cli --token-file <path> search --query \"load step\" --kinds task,plan"
            .to_string(),
    );
    lines.push("```".to_string());
    lines.push(String::new());
    lines.push(
        "- `nazarick skill` prints this page. It needs no daemon, no config and no token. \
        Read it when you do not know how to use Nazarick."
            .to_string(),
    );
    lines.push(
        "- The tools of a read need no token: `nazarick cli search --query \"load step\" \
        --kinds task,plan` is correct with no token. Each tool of a write needs the token \
        (see section 2)."
            .to_string(),
    );
    lines.push(
        "- `nazarick load-skill <slug>` prints the page of the skill with that slug on stdout, \
         as Markdown with no marker line. It needs the daemon and no token. Its options are \
         `--url`, `--token`, `--token-file` and `--project`, with the same meaning as for \
         `nazarick cli`. With no token, the page has no block that is phantom for the human \
         (see section 2)."
            .to_string(),
    );
    lines.push(
        "- The options of `cli` can come at any position. `--url` replaces the \
         endpoint (`http://127.0.0.1:7411/mcp` by default). `--token <token>` or \
         `--token-file <path>` gives the token: `identity` writes the file, and each other \
         tool reads it. The command reads no environment variable."
            .to_string(),
    );
    lines.push(
        "- Each argument is `--name value`. The subject of a tool (`item` or `id`) is also \
         correct without its option: `nazarick cli get_item 7`. The schema of the tool decides \
         the form: a list is `--kinds task,plan`, a number is `--limit 5`, and an object or a \
         list of objects is JSON (`--ops '[{\"op\": \"set_title\", \"title\": \"New\"}]'`). \
         `nazarick cli help <tool>` shows the arguments. A value of `--markdown` that starts \
         with `@` is a file: `@-` is the standard input."
            .to_string(),
    );
    lines.push(
        "- The answer is the JSON of the tool. An error is `error: <code>: <message>` on \
         stderr, with the exit code 1. When the daemon is not reachable, the message is \
         `nazarick daemon is not reachable`: tell the user to run `nazarick-ctl serve`."
            .to_string(),
    );

    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// One line of the list of the error codes: the name and the action. The order is the order
/// of [`ERROR_CODES`].
fn action_codes() -> Vec<String> {
    ERROR_CODES
        .iter()
        .map(|code| {
            let action = match code {
                ErrorCode::Unauthorized => {
                    "the token is not known, the call of a write has no token, or the \
                     identity has no right for the operation. Call `identity` again"
                }
                ErrorCode::InvalidArgument => {
                    "an argument has a bad value. `details` names the field: correct the \
                     call"
                }
                ErrorCode::NotFound => {
                    "the item, the block or the gate is not in the base. Read the item \
                     again, or call `search`"
                }
                ErrorCode::Conflict => {
                    "the item changed since you read it. Read it again, make your change on \
                     the new text, and write again"
                }
                ErrorCode::Internal => {
                    "an error inside Nazarick. Retry one time, then report the `message` \
                     to the user"
                }
                ErrorCode::Unavailable => {
                    "the daemon does not run, or it does not answer. This code comes from \
                     the CLI only: tell the user to run `nazarick-ctl serve`"
                }
            };
            format!("- `{}`: {action}.", code.as_str())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{BlockId, InsertPoint, Operation};
    use nazarick_core::model::{Kind, RelationType, Status};

    /// The text of the skill page for the built-in schema.
    fn text() -> String {
        skill_text(&standalone_describe().expect("the built-in schema is valid"))
    }

    #[test]
    fn the_text_starts_with_the_frontmatter() {
        let text = text();
        assert!(text.starts_with("---\nname: nazarick\ndescription: "));
        assert!(text.contains("\n---\n\n# Nazarick\n"));
    }

    #[test]
    fn the_text_has_the_10_sections_in_order() {
        let text = text();
        let titles: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("## "))
            .collect();
        let expected: Vec<String> = SECTIONS
            .iter()
            .enumerate()
            .map(|(index, title)| format!("## {}. {title}", index + 1))
            .collect();
        assert_eq!(titles, expected);
    }

    #[test]
    fn the_text_has_the_names_of_the_6_error_codes() {
        let text = text();
        for code in ERROR_CODES {
            assert!(
                text.contains(&format!("- `{}`: ", code.as_str())),
                "{code:?}"
            );
        }
        assert_eq!(text.matches("- `unauthorized`: ").count(), 1);
    }

    #[test]
    fn the_names_of_the_operations_are_the_names_of_the_enum() {
        let block = BlockId("abcd1234".to_string());
        let mut fields = serde_json::Map::new();
        fields.insert("priority".to_string(), serde_json::Value::from("low"));
        let operations = [
            Operation::ReplaceBlock {
                block_id: block.clone(),
                markdown: "Text.".to_string(),
            },
            Operation::InsertBlocks {
                after: InsertPoint::End,
                markdown: "Text.".to_string(),
            },
            Operation::DeleteBlock {
                block_id: block.clone(),
            },
            Operation::SetBlockGate {
                block_id: block.clone(),
                gate: String::new(),
            },
            Operation::SetTitle {
                title: "Title".to_string(),
            },
            Operation::SetSlug {
                slug: "slug".to_string(),
            },
            Operation::SetProject {
                project: String::new(),
            },
            Operation::SetStatus {
                status: Status("Open".to_string()),
            },
            Operation::SetFields { fields },
            Operation::SetTags {
                tags: vec!["tag".to_string()],
            },
            Operation::AddRelation {
                type_: RelationType("see-also".to_string()),
                to: "1".to_string(),
            },
            Operation::RemoveRelation {
                type_: RelationType("see-also".to_string()),
                to: "1".to_string(),
            },
        ];
        let names: Vec<&str> = operations.iter().map(Operation::name).collect();
        assert_eq!(names, OPERATIONS);
        let text = text();
        for name in OPERATIONS {
            assert!(text.contains(&format!("- `{name}`: ")), "{name}");
        }
    }

    #[test]
    fn the_text_has_the_kinds_and_the_tools() {
        let text = text();
        for kind in Kind::ALL {
            assert!(text.contains(&format!("- `{}`\n", kind.as_str())));
        }
        for tool in TOOLS {
            assert!(text.contains(&format!("`{tool}`")), "{tool}");
        }
        assert!(text.ends_with('\n'));
        assert!(!text.ends_with("\n\n"));
    }

    #[test]
    fn the_text_says_that_nazarick_hides_no_block_and_who_applies_the_rule() {
        let text = text();
        // The server gives the flags. The agent applies the rule of the phantom blocks.
        assert!(
            text.contains(
                "Nazarick hides no block: each read gives each block with its two \
                           flags."
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "When a block has `phantom_for_you: true`, do not use its text and \
                           do not change it: for you, the block is not there."
            ),
            "{text}"
        );
        assert!(
            !text.contains("the other branches do not read it"),
            "{text}"
        );
    }

    #[test]
    fn the_text_gives_the_forms_of_the_command_line_of_cli() {
        let text = text();
        for form in [
            "The options of `cli` can come at any position.",
            "The subject of a tool (`item` or `id`) is also correct without its option: \
             `nazarick cli get_item 7`.",
            "A value of `--markdown` that starts with `@` is a file: `@-` is the standard \
             input.",
        ] {
            assert!(text.contains(form), "no `{form}` in the text:\n{text}");
        }
        assert!(
            !text.contains("The options of `cli` come before the name of the tool."),
            "{text}"
        );
    }

    #[test]
    fn the_text_gives_the_rules_of_the_reads_without_an_identity() {
        let text = text();
        // The rule is in section 2, with the 7 tools of a read.
        assert!(
            text.contains(
                "Call `identity` before a write: each tool of a write needs the token of \
                 the identity. The tools of a read need no token: `describe`, `search`, \
                 `ask`, `list_items`, `get_item`, `graph` and `load_skill`."
            ),
            "{text}"
        );
        assert!(
            !text.contains("Call `identity` first. Each other tool needs the token"),
            "{text}"
        );
        assert!(
            text.contains(
                "A read with no token has the view of the human: each block with an open \
                 gate is phantom for you, and the items of a project with \
                 `anonymous_reads: false` are not in the answer."
            ),
            "{text}"
        );
        // The error `unauthorized` says that a write without a token gives it.
        assert!(
            text.contains("the token is not known, the call of a write has no token, or"),
            "{text}"
        );
        // `nazarick skill` is in the section of the command line.
        assert!(
            text.contains(
                "- `nazarick skill` prints this page. It needs no daemon, no config and no \
                 token."
            ),
            "{text}"
        );
        assert!(text.contains("\nnazarick skill\nnazarick cli\n"), "{text}");
    }

    #[test]
    fn the_text_gives_the_rule_of_a_slug_in_two_projects() {
        let text = text();
        // Section 5 says that a slug is unique in one project, and gives the argument.
        assert!(
            text.contains(
                "A slug is unique in one project. Two projects can have the same slug. When \
                 a slug is in more than one project, Nazarick gives `invalid_argument` with \
                 the list of the candidates in `details.candidates`. Give the argument \
                 `project` to get the item of that project, for example `nazarick cli \
                 get_item todo-list --project sample_app`. The same argument is on `graph`."
            ),
            "{text}"
        );
    }

    #[test]
    fn the_text_gives_the_format_clean_and_the_tool_load_skill() {
        let text = text();
        // Section 5: the three formats and the tool `load_skill`.
        for form in [
            "- `clean`: the page as one Markdown text, with no marker line, and without the \
             blocks that are phantom for you.",
            "`load_skill` reads the page of an item of the kind `skill`: `{skill, project?}`.",
            "A deleted skill gives `not_found`.",
        ] {
            assert!(text.contains(form), "no `{form}` in the text:\n{text}");
        }
        // The two other formats are still there.
        assert!(
            text.contains("- `blocks` (the default): the list of the blocks."),
            "{text}"
        );
        assert!(
            text.contains("- `markdown`: the page as one Markdown text."),
            "{text}"
        );
    }

    #[test]
    fn the_text_gives_the_command_load_skill() {
        let text = text();
        // Section 10: the command is in the code block and in the list.
        assert!(text.contains("\nnazarick load-skill <slug>\n"), "{text}");
        assert!(
            text.contains(
                "- `nazarick load-skill <slug>` prints the page of the skill with that slug on \
                 stdout, as Markdown with no marker line. It needs the daemon and no token. \
                 Its options are `--url`, `--token`, `--token-file` and `--project`, with the \
                 same meaning as for `nazarick cli`. With no token, the page has no block that \
                 is phantom for the human (see section 2)."
            ),
            "{text}"
        );
        assert!(
            text.contains("`nazarick cli` runs the same 17 tools"),
            "{text}"
        );
    }

    #[test]
    fn standalone_describe_has_the_8_kinds_and_no_project() {
        let describe = standalone_describe().expect("the built-in schema is valid");
        assert_eq!(describe.kinds.len(), Kind::ALL.len());
        assert_eq!(describe.kinds[0].name, Kind::Task);
        assert!(describe.projects.is_empty());
        assert!(describe.defaults.trunks.is_empty());
        assert_eq!(describe.tools.len(), 17);
    }
}

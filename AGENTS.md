# Agent instructions for Nazarick

This file gives the rules for an agent that works in this repository.

## The memory and the plans are in Nazarick

Nazarick is the knowledge base of this project. The memory and the plans are items of its base.

- The memory is in Nazarick: the items of the kind `memory`. The entrypoint is the item with the slug `memory-index`.
- The plans are in Nazarick: the items of the kind `plan`.
- The repository has no file `memory/MEMORY.md`, no directory `memory/`, and no directory `plans/`.

If another instruction tells you to read `memory/MEMORY.md`, read the item `memory-index` in place of that file. Do not create `memory/MEMORY.md`, `memory/`, or `plans/`: write in Nazarick.

## Get the knowledge at the start of a session

Purpose: read the knowledge that your task needs.

1. Read the skill page `skills/nazarick/SKILL.md`. It gives the tools of Nazarick, their arguments, and their errors.
2. Use `nazarick cli` for each call of a tool of Nazarick. It runs the tools on a command line. Do not use MCP, and do not connect the bridge `nazarick mcp`. There is one exception: when you develop or test Nazarick itself, you can use the bridge for that. The skill page describes `nazarick cli` in section 10.
3. If you have no token, make an identity with this command. Put the token file outside the repository.

   ```
   target/release/nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> --branch <branch>
   ```

   The trunk branch of this repository is `develop`. On `develop`, omit the argument `gate`. On each other branch, `gate` is mandatory.
4. Read the entrypoint:

   ```
   target/release/nazarick cli --token-file <path> get_item memory-index --project nazarick --format markdown
   ```

   The argument `--project` is necessary. A slug is unique in one project, and another project can have an item with the slug `memory-index`. Without the argument, the command gives `invalid_argument` with the candidates.

5. Read the table "Knowledge items" in the answer. Read each item that your task needs, with the same command and its slug in place of `memory-index`.
6. If you do not know which item has a subject, search:

   ```
   target/release/nazarick cli --token-file <path> search --query "<text>" --kinds memory,plan
   ```

   The argument `--limit` is the maximum number of blocks in the answer. Increase it when the answer has `"truncated": true`.

7. Load the page of the skill `mitts`. The section "Build with Mitts" gives the command and the rules for a build.

## Build with Mitts

Mitts is the build tool of this repository. It reads `Cargo.toml` and `Cargo.lock`, as Cargo does.

The page of the skill `mitts` gives the procedure for a build. It also gives the differences from Cargo, and the cases in which you use Cargo.

1. Load the page of the skill:

   ```
   target/release/nazarick load-skill mitts
   ```

2. If the file `target/release/nazarick` is absent, run `mitts build --release`. Then do step 1 again.
3. If step 1 fails, or if the command `mitts` gives `command not found`, use Cargo. Write each command that builds this repository as in a usual Rust project, for example `cargo build --release` and `cargo test`. Do not install Mitts. Then the rules below do not apply.

Obey these rules for each command that builds this repository:

- Write `mitts` in place of `cargo`. Keep the other words of the command.
- A page of the memory or a plan can give a command with `cargo`. Run this command with `mitts`.
- If the request of the user asks for Cargo, run the command with `cargo`.
- If the page of the skill `mitts` asks for `cargo`, run the command with `cargo`.

A request asks for Cargo when it gives a command that starts with `cargo`, or when it says "with cargo". A request that says to use Mitts in place of Cargo asks for Mitts.

## The daemon

The daemon owns the database of Nazarick. Each command of `nazarick cli` needs it.

- If a command gives `nazarick daemon is not reachable`, ask the user to start the daemon with `nazarick-ctl serve`.
- If the file `target/release/nazarick` is absent, build it as the section "Build with Mitts" says.

## The forms that the commands use

- The answer of a command is JSON. `--format markdown` gives the page of an item as one text, in the field `markdown`.
- An error is `error: <code>: <message>` on stderr, with the exit code 1.
- Each line `<!-- nz:<id> -->` in a page gives the id of a block. `update_item` uses these ids.
- Read an item before `update_item`. The answer gives the `version` of the item, and `update_item` needs it in `--expected-version`.
- A value of `--markdown` that starts with `@` is a file. Write the page in a temporary file, then give `--markdown @<file>`.
- `target/release/nazarick cli help <tool>` gives the arguments of a tool.

## The size of a page

Purpose: keep each page short, so that an agent reads one page at a low cost.

- A page must have 7,000 tokens or less. The rule is for each kind of item and for each project.
- After a split, each page must have 5,000 tokens or less. Thus each page has room to grow.
- `token_count` gives the count of the tokens of a page. The answer of `create_item`, `update_item` and `get_item` has it. The count is for the format `markdown`, and it includes the marker lines.
- No command counts the tokens before a write. Count the characters of the file of the page instead. The pages of the base have near 0.28 tokens for one character.

  | Tokens | Characters, approximately |
  |--------|----------------------------|
  | 7,000  | 24,000                     |
  | 5,000  | 17,000                     |

### Split a page

1. If `token_count` is above 7,000, split the page before a new write in it.
2. Divide the page by concern. Each concern makes one new page.
3. Write each new page with a title (H1), a purpose statement, and the blocks of its concern. Keep together the blocks that explain one concern.
4. Keep in the original page its purpose, its overview, and one section "See also" with a link to each new page.
5. Keep each text in one page only. A new page repeats only the context that it needs to be clear alone.
6. Add a relation `see-also` from the original page to each new page, and from each new page to the original page.
7. Give each new page the kind, the status, the project and the fields of the original page.
8. Update each page that points to the moved blocks: `memory-index` for an item of the memory, `plan-list` for a plan.
9. Read `token_count` of the original page and of each new page. If one is above 5,000, split it again with these steps.

If one block has more than 5,000 tokens, divide the block first. A long table becomes two tables, and a long list becomes two lists.

### Split a plan

1. A plan obeys the rule of the size of a page.
2. When the plan will have more than 7,000 tokens, make a grand-plan and its sub-plans in place of one plan.
3. The grand-plan is an item of the kind `plan`. Its page has the goal, the scope, the decisions common to all the sub-plans, and a table of its sub-plans. One row of the table has the slug of a sub-plan, its part of the work, and its order.
4. Each sub-plan is an item of the kind `plan`. Its page has the sections of a plan for one part of the work, and it has 5,000 tokens or less.
5. Add the relation `parent-plan` from each sub-plan to the grand-plan.
6. The slug of the grand-plan is `plan-<name>`. The slug of a sub-plan is `plan-<name>-<part>`.
7. Do step 4 of "Write a plan" for the grand-plan and for each sub-plan.
8. Set the status of the grand-plan to `Implemented` when each sub-plan has the status `Implemented`.

## Write a plan

When the user asks for a plan, make an item of the kind `plan` with `create_item`. The status starts at `Draft`.

1. Read the page `plan-list`, of the kind `doc`. It is the list of the plans. Read the plans that have a link with your subject.
2. Write the plan as Markdown in a temporary file. Obey the section "The size of a page": a plan has 7,000 tokens or less.
3. Make the item with `--kind plan`, `--project nazarick`, and `--markdown @<file>`.
4. Follow the section "Add a plan" of `plan-list`: add a row to its table "Plans", add a relation `see-also` from `plan-list` to the new plan, and a relation `see-also` from the new plan to `plan-list`. Do not add a relation between a plan and `memory-index` or an item of the memory.

If the plan will have more than 7,000 tokens, obey the section "Split a plan": make a grand-plan and its sub-plans, and do steps 3 and 4 for each of them.

## Update the memory

When the user asks you to update the memory, change the items of the kind `memory` with `update_item`.

1. Read the item that has the subject of your change.
2. Change its blocks with the operations `replace_block` and `insert_blocks`.
3. If no item has the subject, make a new item of the kind `memory`. The section "How to add a knowledge item" of `memory-index` gives the steps.
4. If the change adds a rule for the code, add it to the item `conventions`.
5. Obey the section "The size of a page": after the change, the item must have 7,000 tokens or less. If it has more, obey the section "Split a page".

## Terms Glossary

| Term | Meaning |
|------|---------|
| item | One entry of the base of Nazarick. A memory page, a plan, and a task are items |
| slug | The name of an item. It is unique in one project. Example: `memory-index` |
| entrypoint | The item where the read of the memory starts: `memory-index` |
| daemon | The process `nazarick-ctl serve`. It owns the database of Nazarick |
| token | The secret text of an identity. Each call of a tool needs it |
| identity | The agent as Nazarick knows it: a name, a workspace, and a branch |
| trunk | A branch that has no gate. `develop` is the trunk of this repository |
| gate | The label of the blocks that an agent writes on a branch that is not a trunk |
| block | One unit of a page: a paragraph, a heading, a row of a table |
| skill page | The file `skills/nazarick/SKILL.md` |
| Mitts | The build tool of this repository. It uses one cache for the dependencies |
| Cargo | The build tool of Rust. Mitts reads its files and accepts its options |
| MCP | Model Context Protocol. The connection between an agent and the tools of Nazarick |
| page | The content of an item in the format `markdown`. It is a list of blocks |
| `token_count` | The count of the text tokens of a page. A text token is a small unit of text for a model. It is not the `token` of an identity |
| grand-plan | A plan that has the goal and the common decisions of a large work, and the table of its sub-plans |
| sub-plan | A plan for one part of a large work. It has the relation `parent-plan` to its grand-plan |

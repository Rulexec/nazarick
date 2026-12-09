---
name: nazarick
description: Use when an agent must keep or find the plans, the tasks, the memory, the skills and the docs of a project in the knowledge base Nazarick, through its MCP tools (identity, search, ask, get_item, update_item, gates).
---

# Nazarick

Nazarick 0.1.0 is a knowledge base with pages of blocks.

## 1. When to use Nazarick

The plans, the tasks, the memory, the skills and the docs of the user are in one base. Use it before a web search or a guess.

The kinds of the items:
- `task`
- `plan`
- `ticket`
- `branch`
- `pr`
- `memory`
- `skill`
- `doc`

The tools of MCP:
- `identity`, `whoami`, `describe`, `search`, `ask`, `list_items`, `get_item`, `graph`, `load_skill`, `create_item`, `update_item`, `delete_item`, `undelete_item`, `gates`, `release_gate`, `discard_gate`, `rename_gate`

`describe` gives the statuses, the fields and the relation types of this Nazarick: call it before a write.

## 2. The identity step

Call `identity` before a write: each tool of a write needs the token of the identity. The tools of a read need no token: `describe`, `search`, `ask`, `list_items`, `get_item`, `graph` and `load_skill`. A read with no token has the view of the human: each block with an open gate is phantom for you, and the items of a project with `anonymous_reads: false` are not in the answer. Give the token when you have one: the flags are then the flags of your identity.

The arguments:
- `name`: the name of the agent.
- `workspace`: the workspace: an id or a path.
- `branch`: the branch.
- `project`: the name of a configured project. Nazarick finds it from the workspace when the argument is omitted: a value of `projects.<name>.workspaces` that is the workspace, or a path pattern that agrees with it. A pattern has one `*` at the end, for example `/Users/u/some_project/*`, and agrees with that directory and with each path below it.
- `gate`: the label of the gate. It is mandatory on a branch that is not a trunk.

The answer has the token (`token`) and the identity. Nazarick shows the token one time only. Give the token in the argument `token` on each other call. `whoami` gives the identity of a token: the name, the workspace, the branch and the gate.

The gate on a branch that is not the trunk: the blocks that you write there are phantom for the other branches until the gate is released (see section 8).

## 3. `search`

`kinds` is required: the call fails with `invalid_argument` when the list is empty. The arguments are `query`, `kinds`, and the optional filters `projects`, `status`, `tags`, `mentions`, `related_to`, `updated_after` and `updated_before`. `limit` is the maximum number of blocks in the answer.

The matching is lexical: there is no model and no vector index.

The examples of FR-32:
- `workforce` finds a block that contains only `workforceFilterStore`.
- `фильтр` finds blocks that contain `фильтра` and `фильтров`.
- `logscanr` finds `logscanner`.
- `"load step"` finds the phrase and does not find `step to load`.
- A search with `kinds: [plan]` never returns a memory block.
- A search with the default `status` never returns a completed task.

The meaning of `matched`: each block of the answer has the list of the terms of the query that matched it, with how each one matched: `exact`, `stem`, `identifier`, `substring`, or `typo: <word>` when Nazarick replaced the term by the nearest vocabulary word.

## 4. `ask`

Use `ask` when the question is a sentence and you want the blocks that answer it with the relations between their items. Use `search` when you know the words: it has the filters of the items.

The answer has blocks, not pages: the items with their matching blocks, the relations between these items, and `fallback`. Version 1 has no model: the answer is always the lexical answer, with `fallback: true` and `fallback_reason: "no_llm"`. Read the blocks, and make the answer yourself.

## 5. `get_item`

`item` is the id of the item as digits, or its slug. `format` selects the form of the page:
- `blocks` (the default): the list of the blocks. Each block has its `id`, its text, and its flags: the gate, the origin, and whether it is phantom for you.
- `markdown`: the page as one Markdown text. A marker line `<!-- nz:<id> -->` follows each block (see section 7).
- `clean`: the page as one Markdown text, with no marker line, and without the blocks that are phantom for you.

A slug is unique in one project. Two projects can have the same slug. When a slug is in more than one project, Nazarick gives `invalid_argument` with the list of the candidates in `details.candidates`. Give the argument `project` to get the item of that project, for example `nazarick cli get_item todo-list --project sample_app`. The same argument is on `graph`.

The answer has the `version` of the item. Read an item before an `update_item`, to get the version and the ids of the blocks. The answer has also `token_count` in each item: the count of the tokens of the page in the format `markdown`.

`load_skill` reads the page of an item of the kind `skill`: `{skill, project?}`. `skill` is the slug of the item, and `project` is the name of its project. The page is as in the format `clean`: it has no marker line, and it has no block that is phantom for you. Read the page before you follow the instructions of a skill. A deleted skill gives `not_found`.

## 6. `update_item`

`id` is the id of the item. `ops` is the list of the operations, in their order. `expected_version` is the version of the item that you read: read, change, write with the version of the read. A difference gives `conflict`: read the item again, make your change on the new text, and write again.

The operations. Each one is one object with the key `op`:
- `replace_block`: `block_id`, `markdown`.
- `insert_blocks`: `after` (a block id, `start` or `end`) and `markdown`.
- `delete_block`: `block_id`.
- `set_block_gate`: `block_id` and `gate`. An empty `gate` clears the gate of the block.
- `set_title`: `title`.
- `set_slug`: `slug`.
- `set_project`: `project`. The name of a configured project. An empty text removes the project.
- `set_status`: `status`.
- `set_fields`: `fields`. A value `null` removes the field.
- `set_tags`: `tags`.
- `add_relation`: `type` and `to` (an item id, a key or a slug).
- `remove_relation`: `type` and `to`.

A block id in `block_id` or `after` can have the prefix `nz:` of the format `markdown`. Nazarick removes it: `nz:jhgvaq52` and `jhgvaq52` name the same block.

## 7. How a block is addressed

A page is a list of blocks, and each block has an id (`id` in the format `blocks`). The operations of `update_item` name a block by this id: `block_id` in `replace_block`, `delete_block` and `set_block_gate`, and `after` in `insert_blocks`.

In the format `markdown`, the comment `<!-- nz:<id> -->` follows each block: it is the same id. Thus you can copy `nz:<id>` from the comment and give it to `block_id` or `after`. When you change a page in Markdown, keep the comment of each block that you keep, so the history of the block continues.

## 8. The gate

A phantom block is a block with a gate that is still open. Nazarick hides no block: each read gives each block with its two flags. When a block has `phantom_for_you: true`, do not use its text and do not change it: for you, the block is not there. The flag is `false` when your identity has the branch of the origin of the block, or the gate of the block.

When to release the gate: when the work is in the trunk.
- `release_gate` makes the content of the blocks part of the trunk. `gates` is the list of the labels. Each gate must exist and be `open`.
- `discard_gate` removes the blocks. `dry_run` is `true` by default: the call lists the blocks and changes nothing. `false` deletes them.
- `rename_gate` changes the label of a gate: `from` (a gate that is `open`) and `to` (a label that is `open` or new).
- `gates` lists the gates, by `state` or by `branch`.

## 9. The error codes

An error has the form `{code, message, details}`. The 6 codes and what to do:
- `unauthorized`: the token is not known, the call of a write has no token, or the identity has no right for the operation. Call `identity` again.
- `invalid_argument`: an argument has a bad value. `details` names the field: correct the call.
- `not_found`: the item, the block or the gate is not in the base. Read the item again, or call `search`.
- `conflict`: the item changed since you read it. Read it again, make your change on the new text, and write again.
- `internal`: an error inside Nazarick. Retry one time, then report the `message` to the user.
- `unavailable`: the daemon does not run, or it does not answer. This code comes from the CLI only: tell the user to run `nazarick-ctl serve`.

## 10. The tools without MCP

When you cannot use MCP and you can run a command, `nazarick cli` runs the same 17 tools. Each command makes one session of MCP: the arguments, the answers and the identity are those of the tools.

```
nazarick skill
nazarick cli
nazarick cli help <tool>
nazarick load-skill <slug>
nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> --branch <branch>
nazarick cli --token-file <path> search --query "load step" --kinds task,plan
```

- `nazarick skill` prints this page. It needs no daemon, no config and no token. Read it when you do not know how to use Nazarick.
- The tools of a read need no token: `nazarick cli search --query "load step" --kinds task,plan` is correct with no token. Each tool of a write needs the token (see section 2).
- `nazarick load-skill <slug>` prints the page of the skill with that slug on stdout, as Markdown with no marker line. It needs the daemon and no token. Its options are `--url`, `--token`, `--token-file` and `--project`, with the same meaning as for `nazarick cli`. With no token, the page has no block that is phantom for the human (see section 2).
- The options of `cli` can come at any position. `--url` replaces the endpoint (`http://127.0.0.1:7411/mcp` by default). `--token <token>` or `--token-file <path>` gives the token: `identity` writes the file, and each other tool reads it. The command reads no environment variable.
- Each argument is `--name value`. The subject of a tool (`item` or `id`) is also correct without its option: `nazarick cli get_item 7`. The schema of the tool decides the form: a list is `--kinds task,plan`, a number is `--limit 5`, and an object or a list of objects is JSON (`--ops '[{"op": "set_title", "title": "New"}]'`). `nazarick cli help <tool>` shows the arguments. A value of `--markdown` that starts with `@` is a file: `@-` is the standard input.
- The answer is the JSON of the tool. An error is `error: <code>: <message>` on stderr, with the exit code 1. When the daemon is not reachable, the message is `nazarick daemon is not reachable`: tell the user to run `nazarick-ctl serve`.

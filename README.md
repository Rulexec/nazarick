# Nazarick

Nazarick is a shared knowledge base for AI agents. It keeps the memory, the plans, the tasks,
the skills and the docs of your projects in one place, as pages that people and agents read and
write.

- **A page is a list of blocks.** A paragraph, a heading or a table row is one block. An agent
  can change one block and leave the rest of the page as it is.
- **It knows the branches.** An agent that works on a feature branch writes its blocks under a
  *gate*. The other branches do not see these blocks until you release the gate.
- **It is local.** One daemon owns one SQLite file. The daemon listens on `127.0.0.1` only.
- **It has three doors.** A web page, a command line for you (`nazarick-ctl`), and a command line
  or MCP for the agents (`nazarick`).

## Requirements

- Rust 1.93.0. The file `rust-toolchain.toml` selects it when you use rustup.
- For the web page: Node.js 22.12 or later, and pnpm. The daemon and the two command lines work
  without them.

## Build

```sh
cargo build --release
```

The result is two binaries in `target/release/`:

| Binary | For | Role |
|--------|-----|------|
| `nazarick-ctl` | you | `serve` starts the daemon; the other commands are your command line |
| `nazarick` | the agents | `nazarick cli` runs the tools of the daemon; `nazarick mcp` is the bridge for an MCP client |

The web page is a separate build:

```sh
pnpm --dir web install
pnpm --dir web build
```

The build writes the directory `web/dist/`. Without it, the daemon still runs, and the port of the
web page shows a page that says how to build it.

## Create the config

The daemon does not start without a config file. Each key of the file is optional, so the file can
be short.

The daemon finds the file in this order:

1. the argument `--config <path>`;
2. the environment variable `NAZARICK_CONFIG`;
3. the file `~/.config/nazarick/config.yaml`.

We recommend one directory for the config and the data:

```sh
mkdir -p ~/nazarick
```

Here is a config for one project. Write it to `~/nazarick/config.yaml`:

```yaml
# The directory of the database, the log, the snapshots and the admin token.
# A relative path is relative to the directory of the config file.
data_dir: ./data

server:
  port: 7411          # the REST API and MCP
  web_port: 7412      # the web page
  # The files of the web page: the directory that `pnpm --dir web build` makes.
  web_dir: ~/projects/nazarick/web/dist

projects:
  my_app:
    # The branch where an agent writes with no gate.
    trunk: main
    # The directories that give this project to an agent.
    workspaces:
      - /home/you/projects/my_app
      - /home/you/projects/my_app-worktrees/*
    # The roots of the tree in the sidebar of the web page.
    root_items: [memory-index]
```

| Key | Role | Default |
|-----|------|---------|
| `data_dir` | The directory of `nazarick.db`, `admin.token`, `nazarick.log` and `snapshots/` | `~/.local/share/nazarick` |
| `server.port` | The port of the REST API and of MCP | `7411` |
| `server.web_port` | The port of the web page | `7412` |
| `server.web_dir` | The directory of the files of the web page | `<data_dir>/web` |
| `projects.<name>.trunk` | The branch of the project where an agent writes with no gate | none |
| `projects.<name>.workspaces` | The directories that give the project to an agent | none |
| `projects.<name>.root_items` | The roots of the tree in the sidebar: the ids or the slugs of items | empty |
| `snapshots.keep` | The number of snapshots to keep | `30` |
| `log.level` | `trace`, `debug`, `info`, `warn` or `error` | `info` |

Notes on `projects`:

- An agent gives its workspace to Nazarick when it makes its identity. Nazarick compares the
  workspace with `workspaces` and finds the project, so the agent does not need to name it.
- An entry of `workspaces` is a path or a path pattern. A pattern has one `*` at the end. It agrees
  with that directory and with each path below it, so one pattern covers each worktree of a
  repository.
- Without `projects`, the items have no project. An item can have a project only when the config
  declares it.

The file `config/nazarick.example.yaml` is the complete reference. It shows each key with its
default value and a comment. It also shows what this page does not cover: the custom fields and
statuses of the kinds, the custom relation types, the import of a folder of Markdown files, and
the export of the items to Markdown files.

To change the config of a daemon that runs, edit the file, then run:

```sh
nazarick-ctl reload
```

The command prints the keys that changed. Some keys need a new process of the daemon: `data_dir`,
`server.port`, `server.web_port`, `server.web_dir`, `snapshots.*` and `log.file`. Run
`nazarick-ctl restart` for them. A change of `data_dir`, `server.port` or `server.web_port` needs
Ctrl-C, then `nazarick-ctl serve`.

## Start

Put `target/release/` of the repository in your `PATH`, or use the wrapper scripts below. Then:

```sh
export NAZARICK_CONFIG=~/nazarick/config.yaml
nazarick-ctl serve
```

The daemon runs in this terminal, and Ctrl-C stops it. Its log goes to the terminal: the first
lines give the address of the API and the address of the web page. Open the web page at
<http://127.0.0.1:7412>. Open a second terminal for the other commands.

| Command | Role |
|---------|------|
| `nazarick-ctl status` | The pid of the daemon and the state of its last restart |
| `nazarick-ctl describe` | The kinds, the relation types and the projects of this Nazarick |
| `nazarick-ctl --help` | The list of the commands |

When a command says `nazarick daemon is not reachable`, the daemon does not run.

## First steps

A new base is empty. Start with the entrypoint of the memory:

```sh
nazarick-ctl new memory
```

The command opens your editor (`$EDITOR`, or `--editor <command>`) on a template.

1. In the frontmatter, set `title: Memory index`. The slug of the item becomes `memory-index`.
2. Set `project: my_app` in the frontmatter when your config declares the project.
3. Write the page below the frontmatter, then save the file.

The command prints the id and the slug of the new item. The page `memory-index` is the first page
that an agent reads: it tells which page to read for each kind of task.

## Use it

### From the command line

| Command | Role |
|---------|------|
| `nazarick-ctl new <kind>` | Make an item in your editor |
| `nazarick-ctl edit <id or slug>` | Change an item in your editor |
| `nazarick-ctl show <id or slug>` | Show an item with its page |
| `nazarick-ctl list --kind <kind>` | List the items of a kind |
| `nazarick-ctl search --kinds <list> "<text>"` | Search the pages |
| `nazarick-ctl ask "<question>"` | Answer a question from the pages |
| `nazarick-ctl graph <id or slug>` | Show the items that are linked to an item |
| `nazarick-ctl history` | Show the changes of the base, the newest first; `--item <id>` gives the changes of one item |
| `nazarick-ctl gates` | List the gates that wait for a decision |
| `nazarick-ctl release <gate>` | Release a gate: its blocks become part of the trunk |
| `nazarick-ctl snapshot` | Make a snapshot of the database |

The kinds are `task`, `plan`, `ticket`, `branch`, `pr`, `memory`, `skill` and `doc`.

### From the web page

- `/search` finds the pages.
- `/items/<id>` shows a page, with its versions and its comments.
- `/graph` shows the relations between the items.
- `/history` shows the changes of the items, the newest first.

### From an agent

The binary `nazarick` has two doors for an agent:

- `nazarick cli <tool>` runs one tool of the daemon. The agent reads the list of the tools with
  `nazarick skill`. This command needs no daemon and no token.
- `nazarick mcp` is the bridge for an MCP client. In the configuration of the client, give the
  command `nazarick` with the argument `mcp`. The bridge reads the messages of MCP on its standard
  input and sends them to the daemon.

A read needs no token. A write needs the token of an identity, and `identity` makes the token:

```sh
nazarick cli --token-file <path outside the repository> identity --name <agent> --workspace <path of the repository> --branch <branch>
```

On the trunk of the project, the agent omits `gate`. On each other branch, the agent gives
`--gate <label>`: its blocks wait for `nazarick-ctl release <label>`.

Add this section to the file `AGENTS.md` of your project, so that each agent finds the base:

```markdown
## The memory and the plans are in Nazarick

Nazarick is the knowledge base of this project. Its name in Nazarick is `my_app`. Write each
memory page and each plan in Nazarick, and not in the repository.

1. Run `nazarick skill`. Read the page that it prints: it gives the tools, their arguments and
   their errors.
2. Use `nazarick cli` for each call of a tool.
3. Read the entrypoint of the memory:

   ```
   nazarick cli get_item memory-index --project my_app --format markdown
   ```

4. A read needs no token. Before the first write, make an identity. Put the token file outside the
   repository.

   ```
   nazarick cli --token-file <path> identity --name <agent> --workspace <path of the repository> --branch <branch>
   ```

   On the trunk branch, omit `gate`. On each other branch, `gate` is mandatory.
5. If a command says `nazarick daemon is not reachable`, ask the user to start the daemon with
   `nazarick-ctl serve`.
```

## Wrapper scripts

The two binaries are in `target/release/`, and `nazarick cli` needs the port of the daemon when it
is not `7411`. Two short scripts solve the two problems. Put them in a directory of your `PATH`:

```sh
#!/usr/bin/env bash
# nazarick-ctl: the binary on the config of this machine.
exec "$HOME/projects/nazarick/target/release/nazarick-ctl" --config "$HOME/nazarick/config.yaml" "$@"
```

```sh
#!/usr/bin/env bash
# nazarick: the binary for the agents, on the daemon of this machine.
repo="$HOME/projects/nazarick/target/release"
case "${1:-}" in
  cli | mcp) set -- "$1" --url http://127.0.0.1:7411/mcp "${@:2}" ;;
esac
exec "$repo/nazarick" "$@"
```

With them, `NAZARICK_CONFIG` is not necessary. The same idea gives a script `serve` that runs
`nazarick-ctl serve`, and a script `restart` that runs `nazarick-ctl restart`.

## Update

```sh
git pull
cargo build --release
nazarick-ctl restart
```

The new daemon takes the two ports from the old one, so no connection is refused during the
restart. The command answers when the new daemon serves. When `restart` says that the daemon is not
reachable, the new process could not open the database: read `nazarick.log` in `data_dir`, correct
the cause, then run `nazarick-ctl serve`.

For the web page, run `pnpm --dir web build`. The daemon reads the new files at the next request.
Make one exception: when `web/dist/index.html` was absent at the start of the daemon, run
`nazarick-ctl restart` after the first build.

## Backups

- `nazarick-ctl snapshot` makes a snapshot of the database. The daemon keeps the `snapshots.keep`
  newest snapshots in `<data_dir>/snapshots/`.
- `nazarick-ctl restore` puts the items back to their state at a time, or replaces the database
  with a snapshot.
- `nazarick-ctl undo` reverses the changes of one agent from a time.
- An export profile of the config writes the items as Markdown files in a directory of your
  choice. An import source reads a directory of Markdown files into the base.

## License

MIT. See [LICENSE](LICENSE).

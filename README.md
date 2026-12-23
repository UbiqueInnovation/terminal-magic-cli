# terminal-magic-cli
Organize scripts and shell extensions.

## Installation

We use `cargo` to manage the binary. So install [rustup](https://rustup.rs/#) and then continue.

Use `cargo install terminal-magic` to install the binary, or build it by yourselves with `cargo build` or `cargo install --path .` from inside the repository.

## Usage

### First time

You need to initialize the `terminal-magic` with a git repository containing modules. For that proceed as following:

- `terminal-magic --clone <git_modules_repo_url_with_user_name> [--ssh_key <key>]` (if something goes wrong during clone, you might need to delete `~/.terminal-magic/git_modules` and try again.)

- `terminal-magic list`

After that it is important to add a `source ~/.terminal-magic/env` statement to your `~/.zshrc` in order to load the terminal-magic commands.

Note that you need to have added the GitHub remote host key at some point beforehand, i.e. you need to have successfully cloned a repository via the command line.

### Configuration

All configuration (e.g. the git_repo path and the ssh_key) are saved in the `~/.terminal-magic/global_config.toml` file. You can adjust the properties at your will, as the config is read each time the CLI is run.

The default path for the git repo clone is `~/.terminal-magic/git_modules`.

### Listing modules

In order to see all available modules use the `list` command without an argument `terminal-magic list`. This will also try to update the git repo. Currently only fast-forward updates can be performed automatically.

To show the help page for a module use `terminal-magic list zsh/test`. This will show some metadata, as well as a help string, the used dependencies and the placeholders defined.

### Installing modules

To install a module you can use the `install` command. The CLI just uses the path relative to the root of the repo to find "modules". 

`terminal-magic install zsh/test`

If there are any placeholders defined in the script, the CLI asks for entries. If there is an array placeholder, the CLI adds the first element and then asks if you want to proceed adding entries.

The original config file, the script and the data are placed in the `~/.terminal-magic/zsh/test` folder (following the same path structure as in the repository).

### `tm` alias and auto-completion

Install the `zsh/terminal-magic` to enable the alias `tm` for `terminal-magic` with auto-completion on the commands and module names.

### Updating modules

Currently, updating only works via the CLI if the placeholders don't change. Use the `update` command to update a module `cargo update zsh/test`. The script will show a diff of the config, and of the expanded script which you have to acknowledge.

The update command can also be used to add new elements to an array placeholder. Though, any more advanced updates should be performed in the `data.toml` in the respective folder under `~/.terminal-magic`. This is also the place, where to perform the update manually.

p### Dependencies (required and optional)

All four dependency lists (`internal_dependencies`, `external_dependencies`, `optional_internal_dependencies`, and `optional_external_dependencies`) accept either plain strings, `{ name, description, ... }` tables, or a mix of both in `config.toml`:

```toml
[plugin_info]
author = "Author"
version = "1.0.0"
min_cli_version = "0.6.0" # optional minimum terminal-magic CLI version
plugin_type = "zsh"
internal_dependencies = [
  "zsh/1password",
  { name = "zsh/logging", description = "Colored terminal logging" },
]
external_dependencies = [
  "jq",
  { name = "ripgrep", command = "rg", description = "Fast search" },
]
optional_internal_dependencies = [
  # `key` is an optional custom Mustache template key (defaults to sanitized name)
  { name = "zsh/fzf-helper", description = "Enables interactive fuzzy completion" },
]
optional_external_dependencies = [
  # `command` is an optional executable checked on $PATH (defaults to `name`)
  { name = "bat", description = "Syntax-highlighted file previews" },
]
```

- During `install`, `terminal-magic` prompts to install missing optional internal dependencies and detects whether optional external commands are available on `$PATH`.
- During `update`, already-installed optional internal dependencies are updated automatically, while previously skipped ones are not re-prompted (only newly added optional dependencies trigger a prompt).
- During `list <module>`, optional dependencies are shown with their description and detected status.
- If `min_cli_version` is set and the running CLI is older, `install` and `update` prompt to run `cargo install terminal-magic` directly (or skip/abort if declined).

#### Detecting optional dependencies in module scripts

- **Runtime helpers** (exported in `~/.terminal-magic/env`, always up to date):
  - `tm_has_module "zsh/fzf-helper"` returns exit status 0 if the module is installed.
  - `tm_has_command "rg"` returns exit status 0 if the command is available on `$PATH`.
- **Mustache template flags** (evaluated at `install` / `update` render time):
  - `optional_dependencies.<key>` (combined internal & external)
  - `optional_internal_dependencies.<key>`
  - `optional_external_dependencies.<key>`
  - `<key>` defaults to `name` with non-alphanumeric characters replaced by `_` (e.g. `zsh/fzf-helper` → `zsh_fzf_helper`), or can be overridden via `key = "..."`.


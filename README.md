# Baker Rust

Baker Rust renders configuration files from INI recipes and templates. It implements
the seven commands of [BakerCM 0.4.5](https://pypi.org/project/bakercm/0.4.5/)
in a single binary. Existing BakerCM keys and AES-EAX secrets use the same
`nonce\tag\cipher` hexadecimal format.

## Why use it in a pipeline?

Baker Rust runs without Python. Install the prebuilt binary in minimal images
where Python cannot be installed, or in jobs where rendering configuration
would be the only reason to install it. This removes interpreter setup, virtual
environment creation and pip downloads from that step. The same recipe can
run in a build stage and produce a configuration file for the runtime image.

## Build from source

Install Rust through rustup. The repository pins the compiler and dependencies.

```sh
cargo build --locked
target/debug/baker-rust --help
```

## Packages
The project hosts separate signed APK repositories for Alpine and Wolfi on
GitHub Pages. The published packages target x86_64 and aarch64 (ARM64). Releases can
lag behind this source tree. Use the matching repository for your distribution.
The public signing key is also checked in as [root-69263073.rsa.pub](root-69263073.rsa.pub).

### Alpine

Run from the project directory with the checked-in key.

```console
echo "https://arthurhoch.github.io/baker-rust/alpine/baker-rust" | sudo tee -a /etc/apk/repositories
sudo cp root-69263073.rsa.pub /etc/apk/keys/packager.rsa.pub
sudo apk add --no-cache baker-rust
baker-rust --version
```

### Wolfi and Chainguard

For a Chainguard image with APK, run as root. This example uses the project's
Wolfi repository with `wolfi-base`. A distroless image without APK needs a
separate build stage.

```dockerfile
FROM cgr.dev/chainguard/wolfi-base
COPY root-69263073.rsa.pub /etc/apk/keys/melange.rsa.pub
RUN echo "https://arthurhoch.github.io/baker-rust/wolfi/baker-rust" >> /etc/apk/repositories \
    && apk add --no-cache baker-rust \
    && baker-rust --version
```

## Try the example

The sample contains a dummy plaintext password. Encrypt the copy before
rendering. Run these commands from the repository root after building. The
temporary home keeps the demo key separate from any real Baker key.

```sh
bin="$PWD/target/debug/baker-rust"
demo="$(mktemp -d)"
cp -R examples "$demo/"
(
  set -e
  cd "$demo"
  export HOME="$demo"
  "$bin" genkey demo-only
  "$bin" encrypt --file examples/dev.cfg
  "$bin" run --path examples/dev.cfg
  cat examples/app.conf
)
```

## Commands
- `configs [-a|--all]` — list settings (custom only or all defaults).
- `genkey <keypass>` — generate and store secret key.
- `encrypt [--file recipe] [values...]` — encrypt values or the `:secrets` section of a recipe.
- `pull <path:version> [-f|--force]` — download a recipe by version.
- `recipes [-a|--all]` — list cached recipes.
- `rm <recipe_id>` — remove an index entry using its nine-character or full ID. The cached file remains on disk.
- `run <path:version> | --path <file> [-f|--force]` — apply templates from a recipe; pulls remote templates if needed.
- Global: `--verbose` for debug logging, `-v/--version`, `-h/--help`.

## Secrets and templates

- `genkey` replaces the key at `STORAGE_KEY_PATH`. Back up an existing key before changing it. The command prints the path only.
- `encrypt --file` rewrites the recipe in place. Use it once on plaintext secret values. Inline encryption prints both the input and ciphertext for BakerCM compatibility. Avoid real secrets on the command line or in logs.
- `run` processes instructions in recipe order. A later instruction can copy the previous output. Without variables or secrets, Baker copies text verbatim.
- Use `{{ HOST }}` to substitute a variable and `{{\ HOST }}` to keep it literal. The default match ignores case.
- `path` selects the output file. Baker removes the final `.tpl` suffix by default. Set `TEMPLATE_EXT=None` to disable this behavior.
- Unix supports account names in `user` and `group` and octal permissions in `mode`. Changes require the appropriate privileges. Windows ignores these options.

## Remote Recipes
Set repository settings in `~/.bakerc`:

```ini
REPOSITORY='https://raw.githubusercontent.com/lucasb/BakerCM/'
REPOSITORY_TYPE='github'   # or 'bitbucket' or 'custom'
REPOSITORY_AUTH='Basic YmFrZXI6YmFrZXJjbQ=='   # optional
REPOSITORY_CUSTOM_PATTERN='%(repository)s/%(path)s.%(ext)s/%(version)s'  # for custom
```

Use `pull` to fetch or `run <path:version>` to fetch and apply. Only run
trusted recipes. They can write files with your account's permissions.
Baker sends `REPOSITORY_AUTH` only to the configured repository origin
(scheme, host and port). The `configs` command hides the header value.

## Options / Settings
Defaults follow the Python Baker:

```
DEBUG=False
ENCODING=utf-8
RECIPE_CASE_SENSITIVE=False
REPOSITORY=None
REPOSITORY_TYPE=None
REPOSITORY_AUTH=None
REPOSITORY_CUSTOM_PATTERN=None
STORAGE_RECIPE=~/.baker/recipes/
STORAGE_RECIPE_INDEX=~/.baker/index
STORAGE_RECIPE_META=~/.baker/meta
STORAGE_KEY_PATH=~/.baker/baker.key
STORAGE_TEMPLATES=~/.baker/templates/
TEMPLATE_EXT=tpl
```

View them with `cargo run -- configs --all`.

## Compatibility and development

Recipes support INI values separated by `=` or `:`, indented continuation
lines, `[DEFAULT]` values and `%(name)s` interpolation within a section.
Write `%%` for a literal percent sign. HTTP and HTTPS work directly.
Anonymous FTP and FTPS downloads require curl on PATH. Prefer HTTPS for
remote recipes and templates.
`ENCODING` applies to recipes, key derivation, secrets and index IDs. The Rust
implementation uses ASCII-compatible encodings supported by `encoding_rs`.
Template files and rendered output are UTF-8.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo audit --deny warnings
```

## Support the project

If you find this project useful, you can support its development on [Buy Me a Coffee](https://buymeacoffee.com/arthurhoch).

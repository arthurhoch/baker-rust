use clap::{ArgAction, Parser, Subcommand};

#[derive(Parser)]
#[command(version, about, disable_version_flag = true)]
pub struct Options {
    /// Enable debug messages.
    #[arg(long, global = true)]
    pub verbose: bool,
    /// Print version.
    #[arg(short = 'v', long, action = ArgAction::Version)]
    version: Option<bool>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// List settings, optionally including defaults.
    Configs {
        #[arg(short, long)]
        all: bool,
    },
    /// Encrypt values or update the secrets in a recipe in place.
    Encrypt {
        #[arg(required_unless_present = "file")]
        plaintexts: Vec<String>,
        #[arg(long, conflicts_with = "plaintexts")]
        file: Option<String>,
    },
    /// Generate and store a secret key from a passphrase.
    #[command(name = "genkey")]
    GenKey { keypass: String },
    /// Download a recipe by path:version.
    Pull {
        name: String,
        /// Bypass the cache.
        #[arg(short, long)]
        force: bool,
    },
    /// List cached recipes, optionally with full IDs.
    Recipes {
        #[arg(short, long)]
        all: bool,
    },
    /// Remove a recipe from the local index.
    Rm { recipe_id: String },
    /// Apply a remote recipe (path:version) or a local recipe.
    Run {
        #[arg(required_unless_present = "path")]
        name: Option<String>,
        #[arg(long, conflicts_with = "name")]
        path: Option<String>,
        /// Download the recipe and remote templates again.
        #[arg(short, long)]
        force: bool,
    },
}

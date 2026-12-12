use encoding_rs::{Encoding, UTF_8};
use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Settings {
    pub debug: bool,
    pub encoding: &'static Encoding,
    pub recipe_case_sensitive: bool,
    pub repository: Option<String>,
    pub repository_type: Option<String>,
    pub repository_auth: Option<String>,
    pub repository_custom_pattern: Option<String>,
    pub storage_recipe: PathBuf,
    pub storage_recipe_index: PathBuf,
    pub storage_recipe_meta: PathBuf,
    pub storage_key_path: PathBuf,
    pub storage_templates: PathBuf,
    pub template_ext: Option<String>,
    pub custom_overrides: HashMap<String, String>,
}

impl Settings {
    pub fn load(verbose: bool) -> Result<Self, Box<dyn Error>> {
        let home = home_dir()?;
        let baker_dir = home.join(".baker");
        let bakerc_path = home.join(".bakerc");
        let mut values = Settings {
            debug: verbose,
            encoding: UTF_8,
            recipe_case_sensitive: false,
            repository: None,
            repository_type: None,
            repository_auth: None,
            repository_custom_pattern: None,
            storage_recipe: baker_dir.join("recipes"),
            storage_recipe_index: baker_dir.join("index"),
            storage_recipe_meta: baker_dir.join("meta"),
            storage_key_path: baker_dir.join("baker.key"),
            storage_templates: baker_dir.join("templates"),
            template_ext: Some("tpl".to_string()),
            custom_overrides: HashMap::new(),
        };

        if bakerc_path.is_file() {
            let content = std::fs::read_to_string(&bakerc_path)?;
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with(['#', ';']) {
                    continue;
                }
                let (key, value) = trimmed
                    .split_once('=')
                    .ok_or("Expected KEY=VALUE in .bakerc")?;
                let key = key.trim().to_uppercase();
                let val = setting_value(value.trim())?;
                values.custom_overrides.insert(key.clone(), val.to_string());
                let path = || {
                    val.strip_prefix("~/")
                        .map_or_else(|| PathBuf::from(val), |suffix| home.join(suffix))
                };
                let optional = || {
                    (!val.is_empty() && !val.eq_ignore_ascii_case("none")).then(|| val.to_owned())
                };
                match key.as_str() {
                    "DEBUG" => values.debug = verbose || parse_bool(val).ok_or("Invalid DEBUG")?,
                    "ENCODING" => {
                        let label = if val.eq_ignore_ascii_case("latin-1") {
                            "iso-8859-1"
                        } else {
                            val
                        };
                        values.encoding = Encoding::for_label_no_replacement(label.as_bytes())
                            .filter(|e| e.is_ascii_compatible())
                            .ok_or("Unsupported ENCODING")?
                    }
                    "RECIPE_CASE_SENSITIVE" => {
                        values.recipe_case_sensitive =
                            parse_bool(val).ok_or("Invalid RECIPE_CASE_SENSITIVE")?
                    }
                    "REPOSITORY" => values.repository = optional(),
                    "REPOSITORY_TYPE" => values.repository_type = optional(),
                    "REPOSITORY_AUTH" => values.repository_auth = optional(),
                    "REPOSITORY_CUSTOM_PATTERN" => values.repository_custom_pattern = optional(),
                    "STORAGE_RECIPE" => values.storage_recipe = path(),
                    "STORAGE_RECIPE_INDEX" => values.storage_recipe_index = path(),
                    "STORAGE_RECIPE_META" => values.storage_recipe_meta = path(),
                    "STORAGE_KEY_PATH" => values.storage_key_path = path(),
                    "STORAGE_TEMPLATES" => values.storage_templates = path(),
                    "TEMPLATE_EXT" => values.template_ext = optional(),
                    _ => return Err(format!("Unsupported setting '{key}' in .bakerc").into()),
                }
            }
        }

        Ok(values)
    }

    pub fn values(&self, custom_only: bool) -> Vec<(String, String)> {
        if custom_only && !self.custom_overrides.is_empty() {
            return self
                .custom_overrides
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }

        vec![
            (
                "DEBUG".to_string(),
                if self.debug { "True" } else { "False" }.into(),
            ),
            (
                "ENCODING".to_string(),
                self.custom_overrides
                    .get("ENCODING")
                    .cloned()
                    .unwrap_or_else(|| "utf-8".into()),
            ),
            (
                "RECIPE_CASE_SENSITIVE".to_string(),
                if self.recipe_case_sensitive {
                    "True"
                } else {
                    "False"
                }
                .into(),
            ),
            (
                "REPOSITORY".to_string(),
                self.repository
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ),
            (
                "REPOSITORY_TYPE".to_string(),
                self.repository_type
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ),
            (
                "REPOSITORY_AUTH".to_string(),
                self.repository_auth
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ),
            (
                "REPOSITORY_CUSTOM_PATTERN".to_string(),
                self.repository_custom_pattern
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ),
            (
                "STORAGE_RECIPE".to_string(),
                self.storage_recipe.display().to_string(),
            ),
            (
                "STORAGE_RECIPE_INDEX".to_string(),
                self.storage_recipe_index.display().to_string(),
            ),
            (
                "STORAGE_RECIPE_META".to_string(),
                self.storage_recipe_meta.display().to_string(),
            ),
            (
                "STORAGE_KEY_PATH".to_string(),
                self.storage_key_path.display().to_string(),
            ),
            (
                "STORAGE_TEMPLATES".to_string(),
                self.storage_templates.display().to_string(),
            ),
            (
                "TEMPLATE_EXT".to_string(),
                self.template_ext
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ),
        ]
    }
}

fn setting_value(value: &str) -> Result<&str, Box<dyn Error>> {
    if let Some(quote) = value.chars().next().filter(|c| matches!(c, '\'' | '"')) {
        let (value, rest) = value[1..]
            .rsplit_once(quote)
            .ok_or("Unclosed quote in .bakerc")?;
        let rest = rest.trim_start();
        if !rest.is_empty() && !rest.starts_with(['#', ';']) {
            return Err("Unexpected text after quoted setting".into());
        }
        return Ok(value);
    }
    Ok(value.split_once(" #").map_or(value, |(v, _)| v.trim_end()))
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn home_dir() -> io::Result<PathBuf> {
    if let Ok(home) = env::var("HOME") {
        return Ok(PathBuf::from(home));
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        return Ok(PathBuf::from(profile));
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "Cannot find HOME directory",
    ))
}

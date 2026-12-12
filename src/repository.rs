use crate::logger::Logger;
use crate::settings::Settings;
use crate::storage::{encode, read_json, write_bytes, write_json};
use jiff::ZonedDateTime;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use ureq::Agent;
use url::Url;

pub struct Repository<'a> {
    path: String,
    version: String,
    settings: &'a Settings,
    pub local_path: Option<String>,
}

impl<'a> Repository<'a> {
    pub fn new(name: &str, settings: &'a Settings) -> Result<Self, Box<dyn Error>> {
        let (path, version) = name
            .split_once(':')
            .filter(|(path, version)| {
                !path.is_empty() && !version.is_empty() && !version.contains(':')
            })
            .ok_or("Use <path>:<version>")?;
        Ok(Self {
            path: path.into(),
            version: version.into(),
            settings,
            local_path: None,
        })
    }

    pub fn pull(&mut self, force: bool, logger: &Logger) -> Result<(), Box<dyn Error>> {
        let url = self.format_url()?;
        let filename = download_filename(&url)?;
        let mut index = IndexRecipe::new(&self.path, &self.version, filename, self.settings)?;
        let target = self.settings.storage_recipe.join(&index.id);
        let file_path = download(&url, Some(target), force, self.settings, logger)?;
        self.local_path = Some(file_path.to_string_lossy().to_string());
        index.indexing(force)?;
        Ok(())
    }

    pub fn remove(
        recipe_id: &str,
        settings: &Settings,
        logger: &Logger,
    ) -> Result<(), Box<dyn Error>> {
        let location = &settings.storage_recipe_index;
        let mut index = read_json(location)?;
        let mut rid = recipe_id.to_string();
        if rid.len() == 9 {
            let mut matches = index.keys().filter(|k| k.starts_with(recipe_id));
            if let Some(found) = matches.next() {
                if matches.next().is_some() {
                    return Err("Ambiguous recipe ID, use the full ID".into());
                }
                rid = found.clone();
            }
        }
        if index.remove(&rid).is_some() {
            write_json(location, &index)?;
            logger.log(&format!("Removed recipe '{}'", rid));
        } else {
            return Err(format!("Recipe '{}' not found", recipe_id).into());
        }
        Ok(())
    }

    fn format_url(&self) -> Result<Url, Box<dyn Error>> {
        let repository = self
            .settings
            .repository
            .as_deref()
            .ok_or("REPOSITORY must be set")?;
        let rtype = self
            .settings
            .repository_type
            .as_deref()
            .ok_or("REPOSITORY_TYPE must be set")?;
        let pattern = match rtype {
            "custom" => self
                .settings
                .repository_custom_pattern
                .as_ref()
                .ok_or("REPOSITORY_CUSTOM_PATTERN must be set")?,
            "github" => "%(repository)s/%(version)s/%(path)s.%(ext)s",
            "bitbucket" => "%(repository)s/%(path)s.%(ext)s?at=%(version)s",
            other => return Err(format!("REPOSITORY_TYPE '{}' is not supported", other).into()),
        };
        Ok(Url::parse(
            &pattern
                .replace("%(repository)s", repository.trim_end_matches('/'))
                .replace("%(ext)s", "cfg")
                .replace("%(path)s", &self.path)
                .replace("%(version)s", &self.version),
        )?)
    }
}

pub struct ListRecipes;

impl ListRecipes {
    pub fn list(
        all_info: bool,
        settings: &Settings,
        logger: &Logger,
    ) -> Result<(), Box<dyn Error>> {
        let recipes = read_json(&settings.storage_recipe_index)?;
        let mut meta = calc_length(&recipes);
        meta.id = if all_info { 64 } else { 9 };
        let id_len = meta.id;
        let extra_space = 8;
        let mut list_items = String::new();

        for key in recipes.keys() {
            if let Some(recipe) = recipes.get(key).and_then(|v| v.as_object()) {
                let recipe_id = &key[..key.floor_char_boundary(id_len)];
                let created = recipe
                    .get("datetime")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let created = if all_info {
                    created.to_string()
                } else {
                    created.chars().take(19).collect()
                };

                list_items.push_str(recipe_id);
                list_items.push_str(&" ".repeat(meta.id + extra_space - recipe_id.len()));

                for attr in ["remote", "version", "filename"] {
                    let val = recipe.get(attr).and_then(|v| v.as_str()).unwrap_or("");
                    list_items.push_str(val);
                    list_items.push_str(&" ".repeat(meta.get(attr) + extra_space - val.len()));
                }
                list_items.push_str(&created);
                list_items.push('\n');
            }
        }

        let header = list_header(&meta, extra_space);
        logger.log(&(header + &list_items));
        Ok(())
    }
}

fn download_filename(url: &Url) -> Result<&str, Box<dyn Error>> {
    if !matches!(url.scheme(), "http" | "https" | "ftp" | "ftps") {
        return Err("Expected an HTTP(S) or FTP(S) URL".into());
    }
    url.path_segments()
        .and_then(|mut parts| parts.next_back())
        .filter(|name| !name.is_empty() && !name.contains([':', '\\']))
        .ok_or_else(|| "Missing or invalid download filename".into())
}

pub fn download(
    url: &Url,
    target: Option<PathBuf>,
    force: bool,
    settings: &Settings,
    logger: &Logger,
) -> Result<PathBuf, Box<dyn Error>> {
    let storage_folder = target.unwrap_or_else(|| settings.storage_templates.clone());
    let file_name = download_filename(url)?;
    let file_path = storage_folder.join(file_name);

    if force || !file_path.is_file() {
        fs::create_dir_all(&storage_folder)?;
        let bytes = if matches!(url.scheme(), "ftp" | "ftps") {
            if !url.username().is_empty() || url.password().is_some() {
                return Err("Only anonymous FTP downloads are supported".into());
            }
            let output = std::process::Command::new("curl")
                .args([
                    "-q",
                    "--silent",
                    "--fail",
                    "--globoff",
                    "--ftp-skip-pasv-ip",
                    "--proto",
                    "=ftp,ftps",
                    "--max-time",
                    "120",
                    "--url",
                    url.as_str(),
                ])
                .output()
                .map_err(|e| format!("FTP requires curl: {e}"))?;
            if !output.status.success() {
                return Err(format!("FTP download failed ({})", output.status).into());
            }
            output.stdout
        } else {
            let agent = Agent::new();
            let mut request = agent.get(url.as_str());
            if let (Some(auth), Some(repo)) = (&settings.repository_auth, &settings.repository) {
                if Url::parse(repo)?.origin() == url.origin() {
                    request = request.set("Authorization", auth);
                }
            }
            let response = request.call()?;
            let mut bytes = Vec::new();
            response.into_reader().read_to_end(&mut bytes)?;
            bytes
        };
        write_bytes(&file_path, &bytes)?;
        logger.log(&format!("{} download DONE!", file_name));
    } else {
        logger.log(&format!("{} from CACHE!", file_name));
    }

    Ok(file_path)
}

struct IndexRecipe<'a> {
    remote: &'a str,
    version: &'a str,
    filename: &'a str,
    id: String,
    settings: &'a Settings,
    index: HashMap<String, Value>,
}

impl<'a> IndexRecipe<'a> {
    fn new(
        remote: &'a str,
        version: &'a str,
        filename: &'a str,
        settings: &'a Settings,
    ) -> Result<Self, Box<dyn Error>> {
        use sha2::{Digest, Sha256};
        let input = encode(&format!("{remote}{version}"), settings.encoding)?;
        let id = crate::utils::hex_encode(&Sha256::digest(input));
        let index = read_json(&settings.storage_recipe_index)?;
        Ok(Self {
            remote,
            version,
            filename,
            id,
            settings,
            index,
        })
    }

    fn indexing(&mut self, update: bool) -> Result<(), Box<dyn Error>> {
        if !self.index.contains_key(&self.id) || update {
            let now = ZonedDateTime::now()
                .strftime("%Y-%m-%d %H:%M:%S%.6f")
                .to_string();
            self.index.insert(
                self.id.clone(),
                json!({
                    "remote": self.remote,
                    "version": self.version,
                    "filename": self.filename,
                    "datetime": now,
                }),
            );
            write_json(&self.settings.storage_recipe_index, &self.index)?;
        }
        Ok(())
    }
}

struct LengthMeta {
    id: usize,
    remote: usize,
    version: usize,
    filename: usize,
}

impl LengthMeta {
    fn get(&self, name: &str) -> usize {
        match name {
            "remote" => self.remote,
            "version" => self.version,
            "filename" => self.filename,
            _ => 0,
        }
    }
}

fn calc_length(recipes: &HashMap<String, Value>) -> LengthMeta {
    let mut lengths = LengthMeta {
        id: 9,
        remote: 6,
        version: 7,
        filename: 8,
    };

    for recipe in recipes.values() {
        if let Some(obj) = recipe.as_object() {
            for (attr_name, value) in obj {
                if let Some(str_val) = value.as_str() {
                    let len = str_val.len();
                    match attr_name.as_str() {
                        "remote" => lengths.remote = lengths.remote.max(len),
                        "version" => lengths.version = lengths.version.max(len),
                        "filename" => lengths.filename = lengths.filename.max(len),
                        _ => {}
                    }
                }
            }
        }
    }

    lengths
}

fn list_header(meta: &LengthMeta, extra_space: usize) -> String {
    let mut header = String::new();
    header.push_str("RECIPE ID");
    header.push_str(&" ".repeat(meta.id + extra_space - 9));
    header.push_str("REMOTE");
    header.push_str(&" ".repeat(meta.remote + extra_space - 6));
    header.push_str("VERSION");
    header.push_str(&" ".repeat(meta.version + extra_space - 7));
    header.push_str("FILENAME");
    header.push_str(&" ".repeat(meta.filename + extra_space - 8));
    header.push_str("CREATED \n");
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitbucket_query_is_not_part_of_cache_filename() {
        let url = Url::parse("https://example.com/repo/app.cfg?at=feature/one#ref").unwrap();
        assert_eq!(download_filename(&url).unwrap(), "app.cfg");
        for invalid in [
            "https://example.com/..",
            "https://example.com/dir/",
            "file:///local.cfg",
        ] {
            assert!(download_filename(&Url::parse(invalid).unwrap()).is_err());
        }
    }
}

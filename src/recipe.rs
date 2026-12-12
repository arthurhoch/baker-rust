use crate::secret::Crypto;
use crate::settings::Settings;
use crate::storage::{decode, encode};
use crate::utils::is_url;
use std::collections::{HashMap, HashSet};
use std::error::Error;

#[derive(Debug, Clone)]
pub struct TemplateInfo {
    pub template: String,
    pub path: Option<String>,
    pub user: Option<String>,
    pub group: Option<String>,
    pub mode: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Instruction {
    pub name: String,
    pub template: TemplateInfo,
    pub variables: HashMap<String, String>,
    pub secrets: HashMap<String, String>,
    pub is_remote: bool,
}

#[derive(Debug, Clone)]
pub struct Recipe {
    pub instructions: Vec<Instruction>,
    secret_lines: Vec<usize>,
    lines: Vec<String>,
}

pub fn parse(
    file: &str,
    settings: &Settings,
    case_override: Option<bool>,
) -> Result<Recipe, Box<dyn Error>> {
    let content = decode(&std::fs::read(file)?, settings.encoding)?;
    let case_sensitive = case_override.unwrap_or(settings.recipe_case_sensitive);
    let mut instructions = Vec::new();
    let mut partial = HashMap::<&str, PartialInstruction>::new();
    let mut order = Vec::new();
    let mut sections = HashSet::new();
    let mut keys = HashSet::new();
    let mut current = None;
    let mut secret_lines = Vec::new();
    let lines: Vec<_> = content.split_inclusive('\n').map(str::to_string).collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(['#', ';']) {
            continue;
        }
        if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let (name, part) = split_section(section)?;
            if !sections.insert(section)
                || name.is_empty()
                || !matches!(part, "template" | "variables" | "secrets")
            {
                return Err(format!("Invalid or duplicate section [{section}]").into());
            }
            keys.clear();
            if !partial.contains_key(name) {
                order.push(name);
            }
            partial.entry(name).or_default();
            current = Some((name, part));
            continue;
        }
        let (name, part) = current.ok_or("Expected a recipe section")?;
        let (key, value) = trimmed
            .split_once(['=', ':'])
            .ok_or_else(|| format!("Invalid recipe line {}", i + 1))?;
        let key = key.trim();
        if key.is_empty() || !keys.insert(normalize_key(key, case_sensitive)) {
            return Err(format!("Invalid or duplicate key on line {}", i + 1).into());
        }
        partial
            .entry(name)
            .or_default()
            .add_value(part, key, value.trim(), case_sensitive)?;
        if part == "secrets" {
            secret_lines.push(i);
        }
    }

    if order.is_empty() {
        return Err("Recipe has no instructions".into());
    }
    // A template can read the output of an earlier instruction.
    for name in order {
        instructions.push(partial.remove(name).unwrap().build(name.to_string())?);
    }
    Ok(Recipe {
        instructions,
        secret_lines,
        lines,
    })
}

#[derive(Debug, Default)]
struct PartialInstruction {
    template: Option<TemplateInfo>,
    variables: HashMap<String, String>,
    secrets: HashMap<String, String>,
}

impl PartialInstruction {
    fn add_value(
        &mut self,
        part: &str,
        key: &str,
        value: &str,
        case_sensitive: bool,
    ) -> Result<(), Box<dyn Error>> {
        match part {
            "template" => {
                let lower = key.to_lowercase();
                let template = self.template.get_or_insert_with(|| TemplateInfo {
                    template: String::new(),
                    path: None,
                    user: None,
                    group: None,
                    mode: None,
                });
                match lower.as_str() {
                    "template" => template.template = value.to_string(),
                    "path" => template.path = Some(value.to_string()),
                    "user" => template.user = Some(value.to_string()),
                    "group" => template.group = Some(value.to_string()),
                    "mode" => template.mode = Some(value.to_string()),
                    other => {
                        return Err(format!("Unsupported attribute '{}' in recipe", other).into())
                    }
                }
            }
            "variables" => {
                let key = normalize_key(key, case_sensitive);
                self.variables.insert(key, value.to_string());
            }
            "secrets" => {
                let key = normalize_key(key, case_sensitive);
                self.secrets.insert(key, value.to_string());
            }
            other => return Err(format!("Unsupported section '{}'", other).into()),
        }
        Ok(())
    }

    fn build(self, name: String) -> Result<Instruction, Box<dyn Error>> {
        let template = self
            .template
            .ok_or_else(|| format!("Section [{}:template] is required", name))?;
        if template.template.is_empty() {
            return Err(format!("Attribute template is required for [{}]", name).into());
        }
        if is_url(&template.template) && template.path.as_deref().is_none_or(str::is_empty) {
            return Err(
                format!("Remote template must have attribute 'path' for [{}]", name).into(),
            );
        }

        Ok(Instruction {
            name,
            is_remote: is_url(&template.template),
            template,
            variables: self.variables,
            secrets: self.secrets,
        })
    }
}

fn split_section(section: &str) -> Result<(&str, &str), Box<dyn Error>> {
    section
        .rsplit_once(':')
        .ok_or_else(|| "Malformed recipe section".into())
}

fn normalize_key(key: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        key.to_string()
    } else {
        key.to_lowercase()
    }
}

pub fn decrypt_secrets(
    instructions: &mut [Instruction],
    crypto: &Crypto,
) -> Result<(), Box<dyn Error>> {
    for instruction in instructions {
        for (key, secret) in &instruction.secrets {
            instruction
                .variables
                .insert(key.clone(), crypto.decrypt(secret)?);
        }
    }
    Ok(())
}

pub fn encrypt_recipe_file(
    path: &str,
    settings: &Settings,
    crypto: &Crypto,
) -> Result<(), Box<dyn Error>> {
    let mut recipe = parse(path, settings, Some(true))?;
    for i in recipe.secret_lines {
        let line = &mut recipe.lines[i];
        let (key, value) = line.split_once(['=', ':']).unwrap();
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        *line = format!(
            "{} = {}{}",
            key.trim_end(),
            crypto.encrypt(value.trim())?,
            ending
        );
    }
    std::fs::write(path, encode(&recipe.lines.concat(), settings.encoding)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parse_splits_sections_and_variables() {
        let dir = std::env::temp_dir().join("baker_rust_recipe_test");
        let path = dir.join("dev.cfg");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            "[app:template]\ntemplate=tmpl\npath=out\n[app:variables]\nHOST=dev\n[app:secrets]\nPASS=val\n",
        )
        .unwrap();

        let settings = Settings::load(false).unwrap();
        let recipe = parse(path.to_str().unwrap(), &settings, Some(false)).unwrap();
        assert_eq!(recipe.instructions.len(), 1);
        let instr = &recipe.instructions[0];
        assert_eq!(instr.template.template, "tmpl");
        assert_eq!(instr.variables.get("host").unwrap(), "dev");
        assert_eq!(instr.secrets.get("pass").unwrap(), "val");
    }
}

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
    secret_lines: Vec<(usize, String)>,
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
    let mut partial = HashMap::<String, PartialInstruction>::new();
    let mut order = Vec::new();
    let mut sections = HashSet::new();
    let mut secret_lines = Vec::new();
    let mut lines: Vec<_> = content.split_inclusive('\n').map(str::to_string).collect();
    let mut defaults = HashMap::new();
    let mut entries = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let section = lines[i].trim();
        i += 1;
        if is_comment(section) {
            continue;
        }
        let section = section
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or_else(|| format!("Expected a section on line {i}"))?
            .to_owned();
        if !sections.insert(section.clone()) {
            return Err(format!("Duplicate section [{section}]").into());
        }
        let mut values = HashMap::new();
        let mut positions = Vec::new();
        while i < lines.len() {
            let line = &lines[i];
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                break;
            }
            if is_comment(trimmed) {
                i += 1;
                continue;
            }
            let (key, value) = trimmed
                .split_once(['=', ':'])
                .ok_or_else(|| format!("Invalid recipe line {}", i + 1))?;
            let key = normalize_key(key.trim(), case_sensitive);
            let mut value = value.trim().to_owned();
            let indent = line.len() - line.trim_start().len();
            let start = i;
            i += 1;
            let mut blanks = 0;
            while i < lines.len() {
                let continuation = &lines[i];
                if continuation.trim().is_empty() {
                    blanks += 1;
                } else if continuation.trim_start().starts_with([';', '#']) {
                    // A comment does not end an indented value.
                } else if continuation.len() - continuation.trim_start().len() > indent {
                    value.push_str(&"\n".repeat(blanks + 1));
                    value.push_str(continuation.trim());
                    blanks = 0;
                    if section.ends_with(":secrets") {
                        lines[i].clear();
                    }
                } else {
                    break;
                }
                i += 1;
            }
            if key.is_empty() || values.insert(key.clone(), value).is_some() {
                return Err(format!("Invalid or duplicate key on line {}", start + 1).into());
            }
            positions.push((start, key));
        }
        if section == "DEFAULT" {
            defaults = values;
        } else {
            entries.push((section, values, positions));
        }
    }

    for (section, mut values, positions) in entries {
        let (name, part) = split_section(&section)?;
        if name.is_empty() || !matches!(part, "template" | "variables" | "secrets") {
            return Err(format!("Invalid section [{section}]").into());
        }
        if !partial.contains_key(name) {
            order.push(name.to_owned());
        }
        let entry = partial.entry(name.to_owned()).or_default();
        for (k, v) in &defaults {
            values.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for (i, key) in positions {
            let value = interpolate(&values[&key], &values, case_sensitive, 0, &mut 4096)?;
            entry.add_value(part, &key, &value)?;
            if part == "secrets" {
                secret_lines.push((i, value));
            }
        }
        if part == "variables" {
            for key in defaults.keys() {
                if !entry.variables.contains_key(key) {
                    entry.variables.insert(
                        key.clone(),
                        interpolate(&values[key], &values, case_sensitive, 0, &mut 4096)?,
                    );
                }
            }
        }
    }
    if order.is_empty() {
        return Err("Recipe has no instructions".into());
    }
    // A template can read the output of an earlier instruction.
    for name in order {
        instructions.push(partial.remove(&name).unwrap().build(name)?);
    }
    Ok(Recipe {
        instructions,
        secret_lines,
        lines,
    })
}

fn is_comment(line: &str) -> bool {
    line.is_empty() || line.starts_with(['#', ';'])
}

fn interpolate(
    value: &str,
    values: &HashMap<String, String>,
    case_sensitive: bool,
    depth: usize,
    remaining: &mut usize,
) -> Result<String, Box<dyn Error>> {
    if depth > 10 || *remaining == 0 {
        return Err("Recipe interpolation cycle or nesting limit exceeded".into());
    }
    *remaining -= 1;
    let mut result = String::new();
    let mut rest = value;
    while let Some((text, tail)) = rest.split_once('%') {
        result.push_str(text);
        if let Some(pattern) = tail.strip_prefix('(') {
            let (key, after) = pattern
                .split_once(")s")
                .ok_or("Invalid recipe interpolation")?;
            let key = normalize_key(key, case_sensitive);
            let source = values
                .get(&key)
                .ok_or_else(|| format!("Missing interpolation key '{key}'"))?;
            result.push_str(&interpolate(
                source,
                values,
                case_sensitive,
                depth + 1,
                remaining,
            )?);
            if result.len() > 1024 * 1024 {
                return Err("Interpolated value exceeds 1 MiB".into());
            }
            rest = after;
        } else {
            result.push('%');
            rest = tail.strip_prefix('%').unwrap_or(tail);
        }
    }
    result.push_str(rest);
    Ok(result)
}

#[derive(Debug, Default)]
struct PartialInstruction {
    template: Option<TemplateInfo>,
    variables: HashMap<String, String>,
    secrets: HashMap<String, String>,
}

impl PartialInstruction {
    fn add_value(&mut self, part: &str, key: &str, value: &str) -> Result<(), Box<dyn Error>> {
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
                self.variables.insert(key.to_owned(), value.to_string());
            }
            "secrets" => {
                self.secrets.insert(key.to_owned(), value.to_string());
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
    for (i, value) in recipe.secret_lines {
        let line = &mut recipe.lines[i];
        let (key, _) = line.split_once(['=', ':']).unwrap();
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        *line = format!("{} = {}{}", key.trim_end(), crypto.encrypt(&value)?, ending);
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

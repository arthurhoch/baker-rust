use crate::logger::Logger;
use crate::recipe::Instruction;
use crate::settings::Settings;
use crate::storage::read_file;
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;

pub fn replace(
    instructions: &[Instruction],
    settings: &Settings,
    logger: &Logger,
) -> Result<(), Box<dyn Error>> {
    for instruction in instructions {
        let mut target = instruction
            .template
            .path
            .clone()
            .unwrap_or_else(|| instruction.template.template.clone());
        if let Some(ext) = &settings.template_ext {
            let suffix = format!(".{}", ext);
            if target.ends_with(&suffix) {
                target = target[..target.len() - suffix.len()].to_string();
            }
        }

        let template_path = &instruction.template.template;
        let source = read_file(template_path)?;
        let replaced = if instruction.variables.is_empty() {
            source
        } else {
            BakerTemplate::new(&source, settings.recipe_case_sensitive)
                .replace(&instruction.variables)?
        };
        logger.debug(&format!("Writing {target}"));
        write_target(instruction, &target, &replaced)?;
        logger.log(&format!(
            "{} {} {}",
            instruction.name, template_path, target
        ));
    }
    Ok(())
}

fn write_target(
    instruction: &Instruction,
    path: &str,
    contents: &str,
) -> Result<(), Box<dyn Error>> {
    #[cfg(unix)]
    use nix::unistd::{fchown, Group, User};
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let info = &instruction.template;
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true);
    #[cfg(unix)]
    let (uid, gid, mode) = {
        let uid = match &info.user {
            Some(name) => Some(
                User::from_name(name)?
                    .ok_or_else(|| format!("Unknown user '{name}'"))?
                    .uid,
            ),
            None => None,
        };
        let gid = match &info.group {
            Some(name) => Some(
                Group::from_name(name)?
                    .ok_or_else(|| format!("Unknown group '{name}'"))?
                    .gid,
            ),
            None => None,
        };
        let mode = info
            .mode
            .as_deref()
            .map(|s| u32::from_str_radix(s, 8))
            .transpose()?;
        if mode.is_some_and(|m| m > 0o7777) {
            return Err("Invalid Unix mode".into());
        }
        if mode.is_some() || !instruction.secrets.is_empty() {
            options.mode(0o600);
        }
        (uid, gid, mode)
    };
    #[cfg(not(unix))]
    if info.user.is_some() || info.group.is_some() || info.mode.is_some() {
        eprintln!("Ignoring Unix permissions for {path} on this platform");
    }

    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        if uid.is_some() || gid.is_some() {
            fchown(&file, uid, gid)?;
        }
        if let Some(mode) = mode {
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
    }
    file.set_len(0)?;
    file.write_all(contents.as_bytes())?;
    Ok(())
}

pub struct BakerTemplate {
    template: String,
    case_sensitive: bool,
}

impl BakerTemplate {
    pub fn new(template: &str, case_sensitive: bool) -> Self {
        Self {
            template: template.to_string(),
            case_sensitive,
        }
    }

    pub fn replace(&self, mapping: &HashMap<String, String>) -> Result<String, Box<dyn Error>> {
        let mut output = String::new();
        let chars: Vec<char> = self.template.chars().collect();
        let mut idx = 0;
        while idx < chars.len() {
            if chars[idx] == '{' && idx + 1 < chars.len() && chars[idx + 1] == '{' {
                idx += 2;
                while chars.get(idx) == Some(&' ') {
                    idx += 1;
                }
                if chars.get(idx) == Some(&'\\') {
                    output.push_str("{{");
                    idx += 1;
                    continue;
                }
                let mut name = String::new();
                while idx + 1 < chars.len() && !(chars[idx] == '}' && chars[idx + 1] == '}') {
                    name.push(chars[idx]);
                    idx += 1;
                }
                if idx + 1 >= chars.len() {
                    return Err("Unclosed template variable".into());
                }
                idx += 2; // skip closing
                let trimmed = name.trim();
                let key = if self.case_sensitive {
                    trimmed.to_string()
                } else {
                    trimmed.to_lowercase()
                };
                let value = mapping
                    .get(&key)
                    .ok_or_else(|| format!("Missing variable {}", trimmed))?;
                output.push_str(value);
            } else {
                output.push(chars[idx]);
                idx += 1;
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_case_insensitive_by_default() {
        let tpl = BakerTemplate::new("host: {{ HOST }}", false);
        let mut map = HashMap::new();
        map.insert("host".to_string(), "dev".to_string());
        let out = tpl.replace(&map).unwrap();
        assert_eq!(out, "host: dev");
    }

    #[test]
    fn escapes_delimiter() {
        let tpl = BakerTemplate::new("{{\\ escape }} data", false);
        let map = HashMap::new();
        let out = tpl.replace(&map).unwrap();
        assert_eq!(out, "{{ escape }} data");
    }
}

use std::path::PathBuf;

use colored::Colorize;
use dirs::home_dir;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

// Copyright (c) 2022 Patrick Amrein <amrein@ubique.ch>
//
// This software is released under the MIT License.
// https://opensource.org/licenses/MIT

pub enum ModuleState {
    NotInstalled,
    UpToDate,
    NeedsUpdate(UpdateReason),
}
#[derive(Debug, Clone, Copy)]
pub enum UpdateReason {
    TomlChanged,
    TemplateChanged,
    NewVersion,
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Clone)]
pub struct PluginInfo {
    pub plugin_info: Package,
    pub placeholders: Option<IndexMap<String, EntryType>>,
    // interpreter: Option<Interpreter>,
    pub supporting_files: Option<IndexMap<String, FileSystemEntry>>,
}

impl PluginInfo {
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        let mut normalized = self.clone();
        normalize_internal_deps(&mut normalized.plugin_info.internal_dependencies);
        normalize_internal_deps(&mut normalized.plugin_info.optional_internal_dependencies);
        normalize_external_deps(&mut normalized.plugin_info.external_dependencies);
        normalize_external_deps(&mut normalized.plugin_info.optional_external_dependencies);
        let value = toml::Value::try_from(&normalized)?;
        toml::to_string(&value)
    }
}

fn normalize_internal_deps(deps: &mut Option<Vec<InternalDependency>>) {
    if let Some(list) = deps {
        let has_detailed = list
            .iter()
            .any(|d| matches!(d, InternalDependency::Detailed { .. }));
        if has_detailed {
            for dep in list.iter_mut() {
                if let InternalDependency::Simple(name) = dep {
                    *dep = InternalDependency::Detailed {
                        name: name.clone(),
                        description: String::new(),
                        key: None,
                    };
                }
            }
        }
    }
}

fn normalize_external_deps(deps: &mut Option<Vec<ExternalDependency>>) {
    if let Some(list) = deps {
        let has_detailed = list
            .iter()
            .any(|d| matches!(d, ExternalDependency::Detailed { .. }));
        if has_detailed {
            for dep in list.iter_mut() {
                if let ExternalDependency::Simple(name) = dep {
                    *dep = ExternalDependency::Detailed {
                        name: name.clone(),
                        description: String::new(),
                        command: None,
                        key: None,
                    };
                }
            }
        }
    }
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Clone)]
#[serde(untagged)]
pub enum FileSystemEntry {
    Directory {
        version: String,
        path: String,
        destination: Option<String>,
        files: IndexMap<String, FileSystemEntry>,
    },
    File {
        version: String,
        path: String,
        destination: Option<String>,
    },
}

// #[derive(Deserialize,Serialize,Debug,PartialEq)]
// struct Interpreter {
//     name : String,
//     install_path: String
// }

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(untagged)]
pub enum InternalDependency {
    Simple(String),
    Detailed {
        name: String,
        #[serde(default)]
        description: String,
        key: Option<String>,
    },
}

impl PartialEq for InternalDependency {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
            && self.description() == other.description()
            && self.key() == other.key()
    }
}

impl InternalDependency {
    pub fn name(&self) -> &str {
        match self {
            InternalDependency::Simple(name) => name,
            InternalDependency::Detailed { name, .. } => name,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            InternalDependency::Simple(_) => "",
            InternalDependency::Detailed { description, .. } => description,
        }
    }

    pub fn key(&self) -> Option<&str> {
        match self {
            InternalDependency::Simple(_) => None,
            InternalDependency::Detailed { key, .. } => key.as_deref(),
        }
    }

    pub fn template_key(&self) -> String {
        match self {
            InternalDependency::Simple(name) => sanitize_template_key(name),
            InternalDependency::Detailed { name, key, .. } => key
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(sanitize_template_key)
                .unwrap_or_else(|| sanitize_template_key(name)),
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(untagged)]
pub enum ExternalDependency {
    Simple(String),
    Detailed {
        name: String,
        #[serde(default)]
        description: String,
        command: Option<String>,
        key: Option<String>,
    },
}

impl PartialEq for ExternalDependency {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
            && self.description() == other.description()
            && self.command() == other.command()
            && self.key() == other.key()
    }
}

impl ExternalDependency {
    pub fn name(&self) -> &str {
        match self {
            ExternalDependency::Simple(name) => name,
            ExternalDependency::Detailed { name, .. } => name,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            ExternalDependency::Simple(_) => "",
            ExternalDependency::Detailed { description, .. } => description,
        }
    }

    pub fn command(&self) -> Option<&str> {
        match self {
            ExternalDependency::Simple(_) => None,
            ExternalDependency::Detailed { command, .. } => command.as_deref(),
        }
    }

    pub fn key(&self) -> Option<&str> {
        match self {
            ExternalDependency::Simple(_) => None,
            ExternalDependency::Detailed { key, .. } => key.as_deref(),
        }
    }

    pub fn check_command(&self) -> &str {
        match self {
            ExternalDependency::Simple(name) => name,
            ExternalDependency::Detailed { name, command, .. } => command
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(name),
        }
    }

    pub fn template_key(&self) -> String {
        match self {
            ExternalDependency::Simple(name) => sanitize_template_key(name),
            ExternalDependency::Detailed { name, key, .. } => key
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(sanitize_template_key)
                .unwrap_or_else(|| sanitize_template_key(name)),
        }
    }

    pub fn is_detailed(&self) -> bool {
        matches!(self, ExternalDependency::Detailed { .. })
    }
}

pub fn sanitize_template_key(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Clone)]
pub struct Package {
    pub author: String,
    pub version: String,
    pub help: Option<String>,
    pub min_cli_version: Option<String>,
    pub internal_dependencies: Option<Vec<InternalDependency>>,
    pub external_dependencies: Option<Vec<ExternalDependency>>,
    pub plugin_type: PluginType,
    pub optional_internal_dependencies: Option<Vec<InternalDependency>>,
    pub optional_external_dependencies: Option<Vec<ExternalDependency>>,
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Clone)]
#[serde(untagged)]
pub enum PluginType {
    Shell(String),
    Script(String),
    RustPackage {
        path: Option<String>,
        git: Option<String>,
        tag: Option<String>,
    },
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum EntryType {
    Value(String),
    Object(IndexMap<String, EntryType>),
    Array(Vec<EntryType>),
}

impl std::fmt::Display for EntryType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let EntryType::Value(val) = self {
            return f.write_str(val);
        }
        f.write_str("")
    }
}
#[derive(Deserialize, Serialize, Debug, PartialEq)]
pub struct GlobalConfig {
    pub config_path: PathBuf,
    pub git_repo: String,
    #[serde(default = "default_branch")]
    pub git_main_branch: String,
    pub ssh_key: Option<String>,
    #[serde(default)]
    pub key_needs_pw: bool,
    #[serde(default = "default_home")]
    pub home: PathBuf,
}

fn default_branch() -> String {
    "main".to_string()
}

fn default_home() -> PathBuf {
    home_dir().expect("Could not find HOME").join(CONFIG_DIR)
}

pub static CONFIG_DIR: &str = ".terminal-magic";

impl GlobalConfig {
    pub fn new() -> Self {
        let config_dir = home_dir().expect("Could not find HOME").join(CONFIG_DIR);
        let config_file = config_dir.join("global_config.toml");
        let res: GlobalConfig;
        if config_file.exists() {
            res = toml::from_str(
                &std::fs::read_to_string(&config_file).expect("Could not find global config"),
            )
            .expect("cannot parse config");
        } else {
            if !config_file.exists() {
                std::fs::create_dir_all(&config_dir).expect("Could not create config dir");
            }
            res = Self {
                config_path: config_file,
                git_repo: String::from(""),
                ssh_key: None,
                key_needs_pw: false,
                home: config_dir,
                git_main_branch: String::from("main")
            };
            if res.save().is_err() {
                eprintln!("{}", "Could not write config".red());
            }
        }
        res
    }
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::write(self.config_path.as_path(), toml::to_string(self).unwrap())?;
        Ok(())
    }
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self::new()
    }
}

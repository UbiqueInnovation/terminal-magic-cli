use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

use colored::Colorize;
use mustache::MapBuilder;
use semver::Version;

use crate::{
    models::{ExternalDependency, InternalDependency, Package},
    prompts::boolean_prompt,
};

pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, PartialEq, Eq)]
pub enum CliVersionCheck {
    Satisfied,
    TooOld {
        current: Version,
        required: Version,
    },
    InvalidRequirement(String),
}

fn parse_lenient_version(raw: &str) -> Result<Version, semver::Error> {
    let trimmed = raw.trim();
    if let Ok(v) = Version::parse(trimmed) {
        return Ok(v);
    }
    if trimmed.matches('.').count() == 1 {
        return Version::parse(&format!("{}.0", trimmed));
    }
    Version::parse(trimmed)
}

pub fn check_min_cli_version(
    min_cli_version: Option<&str>,
    current_version: &str,
) -> CliVersionCheck {
    let required_raw = match min_cli_version.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => v,
        None => return CliVersionCheck::Satisfied,
    };

    let required = match parse_lenient_version(required_raw) {
        Ok(v) => v,
        Err(_) => return CliVersionCheck::InvalidRequirement(required_raw.to_string()),
    };

    let current = match parse_lenient_version(current_version) {
        Ok(v) => v,
        Err(_) => return CliVersionCheck::InvalidRequirement(current_version.to_string()),
    };

    if current >= required {
        CliVersionCheck::Satisfied
    } else {
        CliVersionCheck::TooOld { current, required }
    }
}

/// Verifies `package.min_cli_version` against the running CLI version.
/// Returns `true` if execution may continue, `false` if the module should be skipped.
/// Exits the process when upgrading or when `fail_on_error` is true and the user declines.
pub fn ensure_min_cli_version(
    plugin_name: &str,
    package: &Package,
    fail_on_error: bool,
) -> bool {
    match check_min_cli_version(package.min_cli_version.as_deref(), CLI_VERSION) {
        CliVersionCheck::Satisfied => true,
        CliVersionCheck::InvalidRequirement(raw) => {
            eprintln!(
                "{} '{}' has invalid min_cli_version '{}'",
                "Warning: module".yellow(),
                plugin_name,
                raw
            );
            true
        }
        CliVersionCheck::TooOld { current, required } => {
            eprintln!(
                "{} '{}' {} {} (current: {}).",
                "Module".red(),
                plugin_name.yellow(),
                "requires terminal-magic >=".red(),
                required.to_string().green(),
                current.to_string().yellow()
            );
            if boolean_prompt("Upgrade terminal-magic now (`cargo install terminal-magic`)?") {
                let status = Command::new("cargo")
                    .args(["install", "terminal-magic"])
                    .status();
                match status {
                    Ok(s) if s.success() => {
                        println!(
                            "{}",
                            "Successfully upgraded terminal-magic! Please re-run your command."
                                .green()
                        );
                        std::process::exit(0);
                    }
                    Ok(s) => {
                        eprintln!(
                            "{} (exit code: {:?}). Please upgrade manually with `cargo install terminal-magic`.",
                            "Failed to upgrade terminal-magic".red(),
                            s.code()
                        );
                    }
                    Err(err) => {
                        eprintln!(
                            "{}: {}. Please upgrade manually with `cargo install terminal-magic`.",
                            "Could not run `cargo install terminal-magic`".red(),
                            err
                        );
                    }
                }
            } else {
                eprintln!(
                    "Skipping '{}' (requires terminal-magic >= {}).",
                    plugin_name, required
                );
            }
            if fail_on_error {
                std::process::exit(1);
            }
            false
        }
    }
}

pub fn is_internal_module_installed(home: &Path, module_name: &str) -> bool {
    home.join(module_name).join("script.sh").is_file()
}

pub fn is_command_available(command: &str) -> bool {
    let path_var = std::env::var_os("PATH");
    is_command_in_paths(command, path_var.as_deref())
}

pub fn is_command_in_paths(command: &str, path_var: Option<&OsStr>) -> bool {
    let command = command.trim();
    if command.is_empty() {
        return false;
    }

    if command.contains('/') || command.contains(std::path::MAIN_SEPARATOR) {
        let expanded = shellexpand::tilde(command);
        return is_executable(Path::new(expanded.as_ref()));
    }

    let path_var = match path_var {
        Some(p) => p,
        None => return false,
    };

    std::env::split_paths(path_var).any(|dir: PathBuf| is_executable(&dir.join(command)))
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn add_optional_deps_as_vars(
    package: &Package,
    home: &Path,
    mustache_map_builder: MapBuilder,
) -> MapBuilder {
    let path_var = std::env::var_os("PATH");
    add_optional_deps_as_vars_with_path(package, home, path_var.as_deref(), mustache_map_builder)
}

pub fn add_optional_deps_as_vars_with_path(
    package: &Package,
    home: &Path,
    path_var: Option<&OsStr>,
    mut mustache_map_builder: MapBuilder,
) -> MapBuilder {
    let internal_statuses: Vec<(String, bool)> = package
        .optional_internal_dependencies
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|dep| {
            (
                dep.template_key(),
                is_internal_module_installed(home, dep.name()),
            )
        })
        .collect();

    let external_statuses: Vec<(String, bool)> = package
        .optional_external_dependencies
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|dep| {
            (
                dep.template_key(),
                is_command_in_paths(dep.check_command(), path_var),
            )
        })
        .collect();

    mustache_map_builder =
        mustache_map_builder.insert_map("optional_internal_dependencies", |mut map| {
            for (key, available) in &internal_statuses {
                map = map.insert_bool(key, *available);
            }
            map
        });

    mustache_map_builder =
        mustache_map_builder.insert_map("optional_external_dependencies", |mut map| {
            for (key, available) in &external_statuses {
                map = map.insert_bool(key, *available);
            }
            map
        });

    mustache_map_builder = mustache_map_builder.insert_map("optional_dependencies", |mut map| {
        for (key, available) in &internal_statuses {
            map = map.insert_bool(key, *available);
        }
        for (key, available) in &external_statuses {
            map = map.insert_bool(key, *available);
        }
        map
    });

    mustache_map_builder
}

pub fn report_external_dependencies(
    plugin_name: &str,
    deps: &[ExternalDependency],
    optional: bool,
) {
    for dep in deps {
        let name = dep.name();
        let description = dep.description();
        let desc_suffix = if description.is_empty() {
            String::new()
        } else {
            format!(" - {}", description)
        };

        if !optional && !dep.is_detailed() {
            println!(
                "[{}] needs external dependency {}",
                plugin_name.yellow(),
                name.yellow()
            );
            continue;
        }

        let check_cmd = dep.check_command();
        let found = is_command_available(check_cmd);
        let cmd_suffix = if check_cmd != name {
            format!(" [command: {}]", check_cmd)
        } else {
            String::new()
        };
        let label = if optional {
            "optional external dependency"
        } else {
            "needs external dependency"
        };
        if found {
            println!(
                "[{}] {} {}{} ({}){}",
                plugin_name.yellow(),
                label,
                name.green(),
                cmd_suffix,
                "found".green(),
                desc_suffix
            );
        } else {
            println!(
                "[{}] {} {}{} ({}){}",
                plugin_name.yellow(),
                label,
                name.yellow(),
                cmd_suffix,
                "not found".yellow(),
                desc_suffix
            );
        }
    }
}

pub fn format_optional_internal_prompt(dep: &InternalDependency) -> String {
    let description = dep.description();
    if description.is_empty() {
        format!("Install optional dependency '{}'?", dep.name())
    } else {
        format!(
            "Install optional dependency '{}' ({})?",
            dep.name(),
            description
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::{GlobalConfig, PluginInfo},
        modules::update_source_file,
        template::render,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "terminal_magic_test_{}_{}_{}",
            label,
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_legacy_config_without_optional_dependencies() {
        let raw = r#"
[plugin_info]
author = "Tester"
version = "1.0.0"
plugin_type = "zsh"
internal_dependencies = ["zsh/core"]
external_dependencies = ["jq"]
"#;
        let parsed: PluginInfo = toml::from_str(raw).unwrap();
        assert!(parsed.plugin_info.optional_internal_dependencies.is_none());
        assert!(parsed.plugin_info.optional_external_dependencies.is_none());
    }

    #[test]
    fn roundtrips_optional_dependencies_for_shell_and_rust_plugins() {
        for plugin_type_toml in [
            r#"plugin_type = "zsh""#,
            r#"[plugin_info.plugin_type]
path = "tool""#,
        ] {
            let raw = format!(
                r#"
[plugin_info]
author = "Tester"
version = "1.2.0"
internal_dependencies = [
  {{ name = "zsh/core", description = "Shared core helpers" }},
]
external_dependencies = [
  {{ name = "ripgrep", command = "rg", description = "Fast grep" }},
]
optional_internal_dependencies = [
  {{ name = "zsh/fzf-helper", description = "Enables fuzzy search" }},
  {{ name = "zsh/git-extra", key = "git_extra" }},
]
optional_external_dependencies = [
  {{ name = "ripgrep", command = "rg", description = "Faster file search" }},
  {{ name = "fzf", description = "Interactive fuzzy finder" }},
]
{}
"#,
                plugin_type_toml
            );
            let parsed: PluginInfo = toml::from_str(&raw).expect("parse should succeed");
            let serialized = parsed.to_toml_string().expect("serialize should succeed");
            let reparsed: PluginInfo = toml::from_str(&serialized).expect("reparse should succeed");
            assert_eq!(parsed, reparsed);

            let req_int = reparsed.plugin_info.internal_dependencies.unwrap();
            assert_eq!(req_int[0].name(), "zsh/core");
            assert_eq!(req_int[0].description(), "Shared core helpers");

            let req_ext = reparsed.plugin_info.external_dependencies.unwrap();
            assert_eq!(req_ext[0].name(), "ripgrep");
            assert_eq!(req_ext[0].check_command(), "rg");
            assert!(req_ext[0].is_detailed());

            let opt_int = reparsed
                .plugin_info
                .optional_internal_dependencies
                .unwrap();
            assert_eq!(opt_int.len(), 2);
            assert_eq!(opt_int[0].template_key(), "zsh_fzf_helper");
            assert_eq!(opt_int[1].template_key(), "git_extra");
            assert_eq!(opt_int[1].description(), "");

            let opt_ext = reparsed
                .plugin_info
                .optional_external_dependencies
                .unwrap();
            assert_eq!(opt_ext.len(), 2);
            assert_eq!(opt_ext[0].check_command(), "rg");
            assert_eq!(opt_ext[1].check_command(), "fzf");
        }
    }

    #[test]
    fn supports_plain_string_lists_for_optional_and_required_dependencies() {
        let raw = r#"
[plugin_info]
author = "Tester"
version = "1.0.0"
plugin_type = "zsh"
internal_dependencies = ["zsh/core"]
external_dependencies = ["jq"]
optional_internal_dependencies = ["zsh/vpn"]
optional_external_dependencies = ["fzf"]
"#;
        let parsed: PluginInfo = toml::from_str(raw).expect("parse should succeed");
        let serialized = parsed.to_toml_string().expect("serialize should succeed");
        let reparsed: PluginInfo = toml::from_str(&serialized).expect("reparse should succeed");
        assert_eq!(parsed, reparsed);

        let opt_int = reparsed.plugin_info.optional_internal_dependencies.unwrap();
        assert_eq!(opt_int[0].name(), "zsh/vpn");
        assert_eq!(opt_int[0].description(), "");
        assert_eq!(opt_int[0].template_key(), "zsh_vpn");

        let opt_ext = reparsed.plugin_info.optional_external_dependencies.unwrap();
        assert_eq!(opt_ext[0].name(), "fzf");
        assert_eq!(opt_ext[0].check_command(), "fzf");
        assert!(!opt_ext[0].is_detailed());
    }

    #[test]
    fn supports_mixed_string_and_table_dependency_arrays() {
        let raw = r#"
[plugin_info]
author = "Tester"
version = "1.0.0"
plugin_type = "zsh"
internal_dependencies = [
  "zsh/core",
  { name = "zsh/logging", description = "Colored logging" },
]
external_dependencies = [
  "jq",
  { name = "ripgrep", command = "rg", description = "Fast grep" },
]
optional_internal_dependencies = [
  "zsh/vpn",
  { name = "zsh/ssh", description = "SSH helpers" },
]
optional_external_dependencies = [
  "fzf",
  { name = "bat", description = "Syntax-highlighted cat" },
]
"#;
        let parsed: PluginInfo = toml::from_str(raw).expect("mixed array parse failed");
        let serialized = parsed
            .to_toml_string()
            .expect("mixed array serialize failed");
        let reparsed: PluginInfo =
            toml::from_str(&serialized).expect("mixed array reparse failed");
        assert_eq!(parsed, reparsed);
    }

    #[test]
    fn checks_min_cli_version_requirements() {
        assert_eq!(check_min_cli_version(None, "0.6.0"), CliVersionCheck::Satisfied);
        assert_eq!(
            check_min_cli_version(Some(""), "0.6.0"),
            CliVersionCheck::Satisfied
        );
        assert_eq!(
            check_min_cli_version(Some("0.6.0"), "0.6.0"),
            CliVersionCheck::Satisfied
        );
        assert_eq!(
            check_min_cli_version(Some("0.6"), "0.6.0"),
            CliVersionCheck::Satisfied
        );
        assert_eq!(
            check_min_cli_version(Some("0.5.6"), "0.6.0"),
            CliVersionCheck::Satisfied
        );
        assert_eq!(
            check_min_cli_version(Some("0.7.0"), "0.6.0"),
            CliVersionCheck::TooOld {
                current: Version::new(0, 6, 0),
                required: Version::new(0, 7, 0),
            }
        );
        assert_eq!(
            check_min_cli_version(Some("not-a-version"), "0.6.0"),
            CliVersionCheck::InvalidRequirement("not-a-version".to_string())
        );

        let raw = r#"
[plugin_info]
author = "Tester"
version = "1.0.0"
min_cli_version = "0.6.0"
plugin_type = "zsh"
"#;
        let parsed: PluginInfo = toml::from_str(raw).unwrap();
        assert_eq!(
            parsed.plugin_info.min_cli_version.as_deref(),
            Some("0.6.0")
        );
        let serialized = parsed.to_toml_string().unwrap();
        let reparsed: PluginInfo = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed, reparsed);
    }

    #[test]
    fn detects_internal_modules_and_external_commands() {
        let root = make_temp_dir("detect");
        let home = root.join("home");
        let bin_dir = root.join("bin");
        std::fs::create_dir_all(home.join("zsh/installed")).unwrap();
        std::fs::write(home.join("zsh/installed/script.sh"), "# installed\n").unwrap();
        std::fs::create_dir_all(home.join("zsh/incomplete")).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();

        assert!(is_internal_module_installed(&home, "zsh/installed"));
        assert!(!is_internal_module_installed(&home, "zsh/incomplete"));
        assert!(!is_internal_module_installed(&home, "zsh/missing"));

        let exec_file = bin_dir.join("my_tool");
        std::fs::write(&exec_file, "#!/bin/sh\nexit 0\n").unwrap();
        let non_exec_file = bin_dir.join("not_exec");
        std::fs::write(&non_exec_file, "plain text").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exec_file, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&non_exec_file, std::fs::Permissions::from_mode(0o644))
                .unwrap();
        }

        let path_env = std::env::join_paths([&bin_dir]).unwrap();
        assert!(is_command_in_paths("my_tool", Some(path_env.as_os_str())));
        assert!(!is_command_in_paths("missing_tool", Some(path_env.as_os_str())));
        assert!(!is_command_in_paths("", Some(path_env.as_os_str())));
        assert!(is_command_in_paths(
            exec_file.to_str().unwrap(),
            Some(OsStr::new(""))
        ));
        #[cfg(unix)]
        assert!(!is_command_in_paths(
            "not_exec",
            Some(path_env.as_os_str())
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_mustache_optional_dependency_flags() {
        let root = make_temp_dir("mustache");
        let home = root.join("home");
        let bin_dir = root.join("bin");
        std::fs::create_dir_all(home.join("zsh/fzf-helper")).unwrap();
        std::fs::write(home.join("zsh/fzf-helper/script.sh"), "# helper\n").unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();

        let rg_path = bin_dir.join("rg");
        std::fs::write(&rg_path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&rg_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let raw = r#"
[plugin_info]
author = "Tester"
version = "1.0.0"
plugin_type = "zsh"

[[plugin_info.optional_internal_dependencies]]
name = "zsh/fzf-helper"
description = "Helper"

[[plugin_info.optional_internal_dependencies]]
name = "zsh/uninstalled"
key = "extra"
description = "Extra"

[[plugin_info.optional_external_dependencies]]
name = "ripgrep"
command = "rg"
description = "Fast grep"

[[plugin_info.optional_external_dependencies]]
name = "bat"
description = "Better cat"
"#;
        let info: PluginInfo = toml::from_str(raw).unwrap();
        let path_env = std::env::join_paths([&bin_dir]).unwrap();

        let builder = add_optional_deps_as_vars_with_path(
            &info.plugin_info,
            &home,
            Some(path_env.as_os_str()),
            MapBuilder::new(),
        );

        let template = mustache::compile_str(
            "\
{{#optional_dependencies.zsh_fzf_helper}}INT_YES{{/optional_dependencies.zsh_fzf_helper}}\
{{^optional_dependencies.extra}}EXTRA_NO{{/optional_dependencies.extra}}\
{{#optional_external_dependencies.ripgrep}}RG_YES{{/optional_external_dependencies.ripgrep}}\
{{^optional_external_dependencies.bat}}BAT_NO{{/optional_external_dependencies.bat}}\
{{#optional_internal_dependencies.zsh_fzf_helper}}NS_INT_YES{{/optional_internal_dependencies.zsh_fzf_helper}}",
        )
        .unwrap();

        let rendered = render(template, builder.build());
        assert_eq!(rendered, "INT_YESEXTRA_NORG_YESBAT_NONS_INT_YES");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn env_file_defines_runtime_detection_helpers_before_sources() {
        let root = make_temp_dir("env");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("zsh/present")).unwrap();
        std::fs::write(home.join("zsh/present/script.sh"), "PRESENT_LOADED=1\n").unwrap();

        let global_config = GlobalConfig {
            config_path: home.join("global_config.toml"),
            git_repo: String::new(),
            git_main_branch: "main".to_string(),
            ssh_key: None,
            key_needs_pw: false,
            home: home.clone(),
        };

        update_source_file(&global_config).unwrap();
        let env_path = home.join("env");
        let env_content = std::fs::read_to_string(&env_path).unwrap();

        let helper_pos = env_content.find("tm_has_module()").unwrap();
        let source_pos = env_content.find("source ").unwrap();
        assert!(helper_pos < source_pos);
        assert!(env_content.contains("tm_has_command()"));

        #[cfg(unix)]
        {
            let status = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!(
                    ". \"{}\" && tm_has_module \"zsh/present\" && ! tm_has_module \"zsh/absent\" && tm_has_command \"sh\" && ! tm_has_command \"__tm_nonexistent_cmd__\"",
                    env_path.to_string_lossy()
                ))
                .status()
                .unwrap();
            assert!(status.success());
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}

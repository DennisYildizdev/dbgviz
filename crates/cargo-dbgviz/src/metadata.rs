//! The subset of `cargo metadata` output that cargo-dbgviz needs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use serde_json::Value;

pub struct Metadata {
    pub packages: Vec<Package>,
    pub workspace_members: Vec<String>,
    pub root_package: Option<String>,
    pub target_directory: PathBuf,
}

pub struct Package {
    pub id: String,
    pub name: String,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
}

pub struct Target {
    pub name: String,
    pub kinds: Vec<String>,
    pub src_path: PathBuf,
}

impl Metadata {
    /// Runs `cargo metadata`. With `with_deps`, the package list covers the
    /// whole dependency graph instead of only the workspace.
    pub fn load(manifest_path: Option<&Path>, with_deps: bool) -> Result<Self> {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(cargo);
        command.args(["metadata", "--format-version", "1"]);
        if !with_deps {
            command.arg("--no-deps");
        }
        if let Some(path) = manifest_path {
            command.arg("--manifest-path").arg(path);
        }
        let output = command.output().context("running `cargo metadata`")?;
        if !output.status.success() {
            bail!(
                "`cargo metadata` failed:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let json: Value =
            serde_json::from_slice(&output.stdout).context("parsing `cargo metadata` output")?;
        Self::from_json(&json)
    }

    fn from_json(json: &Value) -> Result<Self> {
        let str_of = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let packages = json["packages"]
            .as_array()
            .context("`cargo metadata` output has no packages")?
            .iter()
            .map(|p| Package {
                id: str_of(&p["id"]),
                name: str_of(&p["name"]),
                manifest_path: PathBuf::from(str_of(&p["manifest_path"])),
                targets: p["targets"]
                    .as_array()
                    .map(|ts| {
                        ts.iter()
                            .map(|t| Target {
                                name: str_of(&t["name"]),
                                kinds: t["kind"]
                                    .as_array()
                                    .map(|k| k.iter().map(str_of).collect())
                                    .unwrap_or_default(),
                                src_path: PathBuf::from(str_of(&t["src_path"])),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();
        Ok(Metadata {
            packages,
            workspace_members: json["workspace_members"]
                .as_array()
                .map(|m| m.iter().map(str_of).collect())
                .unwrap_or_default(),
            root_package: json["resolve"]["root"].as_str().map(String::from),
            target_directory: PathBuf::from(str_of(&json["target_directory"])),
        })
    }

    /// Packages named with `-p`, or the default set described on the flag.
    pub fn select_packages(&self, names: &[String]) -> Result<Vec<&Package>> {
        let members: Vec<&Package> = self
            .packages
            .iter()
            .filter(|p| self.workspace_members.contains(&p.id))
            .collect();
        if names.is_empty() {
            if let Some(root) = &self.root_package {
                return Ok(members.into_iter().filter(|p| &p.id == root).collect());
            }
            return Ok(members);
        }
        names
            .iter()
            .map(|name| {
                members
                    .iter()
                    .copied()
                    .find(|p| &p.name == name)
                    .with_context(|| format!("no workspace package named `{name}`"))
            })
            .collect()
    }
}

impl Package {
    pub fn root(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(Path::new("."))
    }

    /// Library and binary roots, grouped by crate name. A package whose lib
    /// and bin share a name produces one group with both roots.
    pub fn crate_roots(&self) -> BTreeMap<String, Vec<PathBuf>> {
        const KINDS: &[&str] = &["lib", "rlib", "dylib", "cdylib", "staticlib", "bin"];
        let mut roots: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for target in &self.targets {
            if target.kinds.iter().any(|k| KINDS.contains(&k.as_str())) {
                roots
                    .entry(target.name.replace('-', "_"))
                    .or_default()
                    .push(target.src_path.clone());
            }
        }
        roots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_metadata_and_selects_packages() {
        let json: Value = serde_json::from_str(
            r#"{
              "packages": [
                {"id": "a 0.1", "name": "my-app", "manifest_path": "/w/app/Cargo.toml",
                 "targets": [
                   {"name": "my-app", "kind": ["bin"], "src_path": "/w/app/src/main.rs"},
                   {"name": "my_app", "kind": ["lib"], "src_path": "/w/app/src/lib.rs"},
                   {"name": "it", "kind": ["test"], "src_path": "/w/app/tests/it.rs"}
                 ]},
                {"id": "b 0.1", "name": "dep", "manifest_path": "/r/dep/Cargo.toml", "targets": []}
              ],
              "workspace_members": ["a 0.1"],
              "resolve": {"root": "a 0.1"},
              "target_directory": "/w/target"
            }"#,
        )
        .unwrap();
        let meta = Metadata::from_json(&json).unwrap();
        let selected = meta.select_packages(&[]).unwrap();
        assert_eq!(selected.len(), 1);
        let roots = selected[0].crate_roots();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots["my_app"].len(), 2);
        assert!(meta.select_packages(&["dep".into()]).is_err());
    }
}

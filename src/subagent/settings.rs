//! Host-local policy. Only the operator API writes this file. Tool discovery
//! and spawn both read it: stale tool schemas cannot bypass a later disable.
use crate::{Capability, Catalog, home};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

pub const MAX_LIMIT: usize = 16;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub limit: usize,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            limit: 4,
            model: None,
            effort: None,
        }
    }
}

/// The same usable Cell routes are offered by Desktop and checked by Host.
pub fn routes<'a>(
    catalog: &'a Catalog,
    models: &'a [String],
) -> impl Iterator<Item = (&'a str, &'a Capability)> {
    models.iter().filter_map(|name| {
        let c = catalog.metadata.get(name)?;
        (!name.starts_with("agent:")
            && !c.route.is_empty()
            && c.visible()
            && !catalog.routing_blocked.contains(name))
        .then_some((name.as_str(), c))
    })
}

impl Settings {
    fn check(&self) -> Result<()> {
        ensure!(
            (1..=MAX_LIMIT).contains(&self.limit),
            "Invalid Sub Agent limit"
        );
        if let Some(name) = &self.model {
            ensure!(
                !name.trim().is_empty() && !name.starts_with("agent:"),
                "Model not available"
            );
        }
        if let Some(level) = &self.effort {
            ensure!(!level.trim().is_empty(), "Unsupported reasoning effort");
        }
        Ok(())
    }

    pub fn validate(&self, catalog: &Catalog, models: &[String]) -> Result<()> {
        self.check()?;
        let mut candidates = routes(catalog, models)
            .filter(|(name, _)| self.model.as_deref().is_none_or(|m| m == *name))
            .peekable();
        ensure!(
            self.model.is_none() || candidates.peek().is_some(),
            "Model not available"
        );
        if let Some(level) = &self.effort {
            ensure!(
                candidates.any(|(_, c)| crate::delegation::levels(c).any(|v| v == level)),
                "Unsupported reasoning effort"
            );
        }
        Ok(())
    }
}

fn read(path: &Path) -> Result<Settings> {
    let data = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.into()),
    };
    let settings: Settings = serde_json::from_slice(&data)?;
    settings.check()?;
    Ok(settings)
}

pub fn load() -> Settings {
    // Missing means first use. Corrupt or unreadable must not grant access.
    read(&home().join("subagents.json")).unwrap_or_else(|_| Settings {
        enabled: false,
        ..Settings::default()
    })
}

pub(crate) fn save(
    expected: &Settings,
    settings: &Settings,
    catalog: &Catalog,
    models: &[String],
) -> Result<()> {
    update(
        &home().join("subagents.json"),
        expected,
        settings,
        catalog,
        models,
    )
}

/// Serialized by the Host state lock. Do not overwrite edits made from a
/// different desktop or SSH client since this control was rendered.
fn update(
    path: &Path,
    expected: &Settings,
    settings: &Settings,
    catalog: &Catalog,
    models: &[String],
) -> Result<()> {
    ensure!(
        read(path).context("Check subagents.json on the Host")? == *expected,
        "Settings changed; reload"
    );
    // Always allow disabling even if a previously configured route disappeared.
    if !settings.enabled && settings.model == expected.model && settings.effort == expected.effort {
        settings.check()?;
    } else {
        settings.validate(catalog, models)?;
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing settings directory")?)?;
    serde_json::to_writer_pretty(&mut file, settings)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_policy_is_persistent_isolated_and_rejects_stale_controls() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("subagents.json");
        let other = dir.path().join("other.json");
        let initial = read(&path)?;
        assert!(
            initial.enabled
                && initial.limit == 4
                && initial.model.is_none()
                && initial.effort.is_none()
        );
        let disabled = Settings {
            enabled: false,
            limit: 1,
            ..initial.clone()
        };
        let catalog = Catalog::default();
        update(&path, &initial, &disabled, &catalog, &[])?;
        assert_eq!(read(&path)?, disabled);
        assert_eq!(read(&other)?, initial);
        assert!(update(&path, &initial, &initial, &catalog, &[]).is_err());
        for limit in [0, MAX_LIMIT + 1] {
            assert!(
                update(
                    &path,
                    &disabled,
                    &Settings {
                        limit,
                        ..initial.clone()
                    },
                    &catalog,
                    &[]
                )
                .is_err()
            );
        }
        assert_eq!(read(&path)?, disabled);
        fs::write(&path, "{\"enabled\":false,\"typo\":1}")?;
        assert!(read(&path).is_err());
        assert!(update(&path, &disabled, &initial, &catalog, &[]).is_err());
        Ok(())
    }

    #[test]
    fn protocol_tolerates_old_hosts_and_preserves_explicit_overrides() -> Result<()> {
        use crate::{Request, Snapshot};
        let old = serde_json::to_value(Snapshot::default())?;
        assert!(old.get("subagent_settings").is_none());
        assert!(
            serde_json::from_value::<Snapshot>(old)?
                .subagent_settings
                .is_none()
        );
        let req = Request::SetSubagentSettings {
            expected: Settings::default(),
            settings: Settings {
                model: Some("Local".into()),
                effort: Some("low".into()),
                ..Settings::default()
            },
        };
        let wire = serde_json::to_value(req)?;
        assert_eq!(wire["op"], "set_subagent_settings");
        assert_eq!(wire["settings"]["model"], "Local");
        assert_eq!(
            wire,
            serde_json::to_value(serde_json::from_value::<Request>(wire.clone())?)?
        );
        Ok(())
    }

    #[test]
    fn only_known_available_cell_models_and_efforts_can_be_selected() {
        let mut cat = Catalog::default();
        let models = ["A".to_string(), "agent:pi".to_string(), "B".to_string()];
        for name in &models {
            cat.metadata.insert(
                name.clone(),
                Capability {
                    route: name.clone(),
                    levels: vec!["low".into()],
                    ..Default::default()
                },
            );
        }
        cat.routing_blocked.insert("B".into());
        let mut settings = Settings {
            effort: Some("low".into()),
            ..Settings::default()
        };
        assert!(settings.validate(&cat, &models).is_ok());
        for name in ["A", "B", "agent:pi", "unknown"] {
            settings.model = Some(name.into());
            assert_eq!(settings.validate(&cat, &models).is_ok(), name == "A");
        }
        settings.model = Some("A".into());
        settings.effort = Some("invalid".into());
        assert!(settings.validate(&cat, &models).is_err());
    }
}

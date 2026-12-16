//! Personal starts only. The origin owns policy; only the destination can
//! validate the pinned route against its current executor catalog.
use crate::*;
use serde_json::json;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Default,
    Fixed,
    Auto,
}

pub const TIERS: [&str; 3] = ["light", "regular", "complex"];
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Choice {
    pub agent: String,
    pub model: String,
    // Cell route IDs include the provider/account, URL and underlying model.
    pub route: String,
    pub effort: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Policy {
    pub mode: Mode,
    pub fixed: Choice,
    pub tiers: [Choice; 3],
}

pub fn levels(c: &Capability) -> impl Iterator<Item = &String> {
    c.levels.iter().filter(|v| !v.is_empty() && *v != "auto")
}
impl Choice {
    pub fn validate<'a>(
        &self,
        agents: &[AgentInfo],
        catalog: &'a Catalog,
    ) -> Result<&'a Capability> {
        ensure!(
            agents
                .iter()
                .any(|a| a.id == self.agent && a.routes.contains(&self.model)),
            "Delegation route unavailable"
        );
        ensure!(
            !catalog.routing_blocked.contains(&self.model),
            "Delegation route unavailable; review credentials or model settings"
        );
        let c = catalog
            .metadata
            .get(&self.model)
            .context("Missing delegation capability")?;
        ensure!(
            c.visible() && !c.route.is_empty() && self.route == c.route,
            "Delegation route changed; review policy"
        );
        ensure!(
            self.effort
                .as_ref()
                .is_none_or(|e| levels(c).any(|l| l == e)),
            "Unsupported delegation effort"
        );
        Ok(c)
    }
}
fn file(dir: &Path, h: &Host) -> PathBuf {
    dir.join(format!(
        "delegation-{}.json",
        context::fingerprint(&h.name).replace('/', "_")
    ))
}
pub(crate) fn endpoint(h: &Host) -> String {
    context::fingerprint(&serde_json::to_string(h).unwrap())
}
impl Policy {
    pub fn load(dir: &Path, h: &Host) -> Result<Self> {
        let bytes = match fs::read(file(dir, h)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            r => r?,
        };
        let (key, policy): (String, Self) =
            serde_json::from_slice(&bytes).context("Invalid delegation policy")?;
        ensure!(key == endpoint(h), "Delegation Host changed; review policy");
        Ok(policy)
    }
    pub fn save(&self, dir: &Path, h: &Host) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, &(endpoint(h), self))?;
        tmp.as_file().sync_all()?;
        tmp.persist(file(dir, h))?;
        Ok(())
    }
    /// Agent/model in old calls are defaults, not proof of a user override.
    /// Keep legacy starts wire-compatible. A distinct operation ensures old
    /// Hosts reject pinned routes or effort rather than silently ignoring them.
    pub(crate) fn apply(&self, args: &mut Value) -> Result<bool> {
        let map = args.as_object_mut().context("Invalid delegation")?;
        map.remove("binding");
        let tier = match map.get("tier") {
            None => 1,
            Some(t) => TIERS
                .iter()
                .position(|s| t == s)
                .context("Invalid task tier")?,
        };
        let explicit = match map.remove("user_override") {
            None => false,
            Some(v) => v.as_bool().context("Invalid user_override")?,
        };
        if let Some(v) = map.get("effort") {
            ensure!(v.as_str().is_some_and(|v| !v.is_empty()), "Invalid effort");
        }
        if explicit {
            ensure!(
                args["model"].as_str().is_some_and(|v| !v.is_empty()),
                "User override requires a model route"
            );
        } else if self.mode != Mode::Default {
            let c = if self.mode == Mode::Fixed {
                &self.fixed
            } else {
                args["tier"] = json!(TIERS[tier]);
                &self.tiers[tier]
            };
            ensure!(
                !c.route.is_empty() && !c.model.is_empty(),
                "Incomplete delegation policy"
            );
            args["agent"] = json!(c.agent);
            args["model"] = json!(c.model);
            args["binding"] = json!(c.route);
            if args.get("effort").is_none()
                && let Some(v) = &c.effort
            {
                args["effort"] = json!(v);
            }
        }
        Ok(args.get("binding").is_some() || args.get("effort").is_some())
    }
}

pub(crate) fn select(args: &Value, agents: &[AgentInfo], cat: &Catalog) -> Result<Choice> {
    let agent = agents
        .iter()
        .find(|a| a.id == args["agent"])
        .context("Unknown agent")?;
    let model = match args.get("model") {
        Some(v) => v.as_str().context("Invalid model")?,
        None => agent.routes.first().context("No available route")?,
    };
    let cap = cat.metadata.get(model).context("Route unavailable")?;
    let choice = Choice {
        agent: agent.id.clone(),
        model: model.into(),
        route: match args.get("binding") {
            Some(v) => v.as_str().context("Invalid binding")?.into(),
            None => cap.route.clone(),
        },
        effort: args
            .get("effort")
            .map(|v| v.as_str().map(String::from).context("Invalid effort"))
            .transpose()?,
    };
    // Legacy starts continue to use the executor's own readiness checks.
    if args.get("binding").is_some() || choice.effort.is_some() {
        choice.validate(agents, cat)?;
    } else {
        ensure!(agent.routes.contains(&choice.model), "Route unavailable");
    }
    Ok(choice)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn choice(name: &str) -> Choice {
        Choice {
            agent: "pi".into(),
            model: name.into(),
            route: name.into(),
            effort: Some("high".into()),
        }
    }
    #[test]
    fn policy_modes_and_explicit_choices() -> Result<()> {
        let mut p = Policy::default();
        let legacy = json!({"agent":"cell","model":"legacy"});
        let mut a = legacy.clone();
        assert!(!p.apply(&mut a)?);
        assert_eq!(a, legacy);
        p.mode = Mode::Fixed;
        assert!(p.apply(&mut a).is_err());
        p.fixed = choice("fixed");
        assert!(p.apply(&mut a)?);
        assert_eq!(a["model"], "fixed");
        p.mode = Mode::Auto;
        p.tiers = TIERS.map(choice);
        for t in TIERS {
            let mut a = legacy.clone();
            a["tier"] = json!(t);
            assert!(p.apply(&mut a)?);
            assert_eq!(a["agent"], "pi");
            assert_eq!(a["model"], t);
            assert_eq!(a["effort"], "high");
        }
        let mut a = legacy.clone();
        a["effort"] = json!("low");
        p.apply(&mut a)?;
        assert_eq!(a["model"], "regular");
        assert_eq!(a["effort"], "low");
        let mut a = legacy.clone();
        a["user_override"] = json!(true);
        p.apply(&mut a)?;
        assert_eq!(a, legacy);
        assert!(p.apply(&mut json!({"tier":"unknown"})).is_err());
        Ok(())
    }
    #[test]
    fn host_and_route_identity_are_pinned() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let h = Host {
            name: "local".into(),
            ..Default::default()
        };
        let mut remote = Host {
            name: "remote".into(),
            ssh: "example".into(),
            ..Default::default()
        };
        let p = Policy {
            mode: Mode::Fixed,
            fixed: choice("m"),
            ..Default::default()
        };
        p.save(dir.path(), &remote)?;
        assert_eq!(Policy::load(dir.path(), &remote)?, p);
        assert_eq!(Policy::load(dir.path(), &h)?, Policy::default());
        remote.ssh.push('2');
        assert!(Policy::load(dir.path(), &remote).is_err());
        fs::write(file(dir.path(), &h), "{")?;
        assert!(Policy::load(dir.path(), &h).is_err());
        let mut catalog = Catalog::default();
        let agents = [AgentInfo {
            id: "pi".into(),
            routes: vec!["m".into()],
            ..Default::default()
        }];
        let mut a = json!({});
        p.apply(&mut a)?;
        assert!(select(&a, &agents, &catalog).is_err());
        catalog.metadata.insert(
            "m".into(),
            Capability {
                route: "m".into(),
                ..Default::default()
            },
        );
        assert!(select(&a, &agents, &catalog).is_err());
        catalog
            .metadata
            .get_mut("m")
            .unwrap()
            .levels
            .push("high".into());
        assert_eq!(select(&a, &agents, &catalog)?, p.fixed);
        catalog.metadata.get_mut("m").unwrap().route = "changed".into();
        assert!(select(&a, &agents, &catalog).is_err());
        Ok(())
    }
}

//! MiMo uses Chat Completions, with separate billing endpoints and keys.
use super::*;

pub const MIMO_PRESETS: [(&str, &str); 2] = [
    ("Xiaomi MiMo API", "https://api.xiaomimimo.com/v1"),
    (
        "Xiaomi MiMo Token Plan",
        "https://token-plan-cn.xiaomimimo.com/v1",
    ),
];
const MODELS: &[(&str, &str)] = &[
    ("mimo-v2.6-pro", "MiMo V2.6 Pro"),
    ("mimo-v2.6-flash", "MiMo V2.6 Flash"),
    ("mimo-v2.6-pro-ultraspeed", "MiMo V2.6 Pro UltraSpeed"),
];

pub(super) fn endpoint(base: &str) -> bool {
    MIMO_PRESETS.iter().any(|&(_, url)| url == base)
}
impl Model {
    pub(crate) fn mimo(&self) -> bool {
        matches!(self.api.as_str(), "" | "openai")
            && self
                .url
                .strip_suffix("/chat/completions")
                .is_some_and(endpoint)
    }
}

pub(super) fn supplement(c: &mut Capability) {
    if let Some(&(_, display)) = MODELS.iter().find(|&&(id, _)| id == c.id) {
        if c.display == c.id || c.display.is_empty() {
            c.display = display.into();
        }
        c.context.get_or_insert(1_048_576);
        c.output.get_or_insert(131_072);
        c.vision = true;
        c.levels = vec!["none".into(), "high".into()];
        c.default_level = "high".into();
    }
}

// Saving a provider must work without discovery (especially on plan gateways).
pub(super) fn directory() -> Vec<Capability> {
    MODELS
        .iter()
        .map(|&(id, _)| {
            let mut c = Capability {
                id: id.into(),
                ..Default::default()
            };
            supplement(&mut c);
            c
        })
        .collect()
}

//! Read old SSH grants only to recheck previously admitted queued messages.
//! No new requests may be sent or received through these grants.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    host: String,
    session: String,
    peer: String,
    key: String,
    #[serde(default, rename = "create_in")]
    _create_in: Option<String>,
    #[serde(default, rename = "dial")]
    _dial: bool,
}
fn grants() -> Result<Vec<Grant>> {
    let path = home().join("peer-hosts.json");
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let rows: Vec<Grant> = serde_json::from_slice(&fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("Invalid peer-hosts.json"))?;
    let mut keys = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for g in &rows {
        ensure!(
            g.key.len() >= 32
                && keys.insert(&g.key)
                && pairs.insert((&g.session, &g.host))
                && g.session != g.peer
                && [&g.session, &g.peer]
                    .iter()
                    .all(|v| matches!(v.len(), 12 | 32) && v.bytes().all(|b| b.is_ascii_hexdigit()))
                && !g.host.is_empty(),
            "Invalid or duplicate peer grant"
        );
    }
    Ok(rows)
}
pub(super) fn linked(id: &str, host: &str, from: &str) -> Result<bool> {
    Ok(grants()?
        .iter()
        .any(|g| g.session == id && g.host == host && g.peer == from))
}

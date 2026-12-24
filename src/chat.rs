//! Cell-only personal chat. Arguments are ordinary provider history; only a
//! committed Host result can publish a group. No timer, second log or broadcast.
use crate::*;
use serde_json::json;

pub(crate) const NAME: &str = "emit_chat";
const MAX_TEXT: usize = 4096;
const MAX_KEY: usize = 96;
const MAX_COUNT: usize = 4;

pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["key","messages"],"properties":{
        "key":{"type":"string","minLength":1,"maxLength":MAX_KEY},
        "messages":{"type":"array","minItems":1,"maxItems":MAX_COUNT,"items":{
            "type":"object","additionalProperties":false,"required":["text"],"properties":{
                "text":{"type":"string","minLength":1,"maxLength":MAX_TEXT}
            }
        }}
    }})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    key: String,
    messages: Vec<Message>,
}
impl Batch {
    fn parse(arguments: &str) -> Result<Self> {
        ensure!(arguments.len() <= 128 * 1024, "Oversize chat arguments");
        let batch: Self = serde_json::from_str(arguments)?;
        ensure!(
            !batch.key.trim().is_empty() && batch.key.len() <= MAX_KEY,
            "Expected a stable key (1–{MAX_KEY} UTF-8 bytes)"
        );
        ensure!(
            (1..=MAX_COUNT).contains(&batch.messages.len())
                && batch
                    .messages
                    .iter()
                    .all(|m| !m.text.trim().is_empty() && m.text.len() <= MAX_TEXT),
            "Expected 1–{MAX_COUNT} nonempty messages (up to {MAX_TEXT} UTF-8 bytes each)"
        );
        Ok(batch)
    }
    fn digest(&self) -> String {
        let texts: Vec<_> = self.messages.iter().map(|m| &m.text).collect();
        context::fingerprint(&json!(texts).to_string())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    version: u8,
    branch: i64,
    owner: i64,
    call: i64,
    pub key: String,
    digest: String,
    result: i64,
}

pub(crate) fn deliver(
    session: &Session,
    node: i64,
    next: i64,
    arguments: &str,
    receipts: &std::collections::BTreeMap<String, Receipt>,
) -> Result<String> {
    let owner = session.worker.context("No active input")?;
    ensure!(
        session.personal && owner < node && node < next,
        "Invalid personal call"
    );
    let batch = Batch::parse(arguments)?;
    let digest = batch.digest();
    if let Some(previous) = receipts.get(&batch.key) {
        ensure!(
            previous.branch == session.branch && previous.owner == owner,
            "Stale chat receipt"
        );
        ensure!(
            previous.digest == digest,
            "Chat key already used for different messages"
        );
        return Ok(serde_json::to_string(previous)?);
    }
    Ok(serde_json::to_string(&Receipt {
        version: 1,
        branch: session.branch,
        owner,
        call: node,
        key: batch.key,
        digest,
        result: next,
    })?)
}

pub(crate) fn group(e: &Entry) -> Option<(Receipt, Vec<String>)> {
    if e.kind != "tool"
        || e.data["name"] != NAME
        || e.data["failed"] != false
        || e.data["cancelled"] != false
        || e.data["external"] == true
    {
        return None;
    }
    let call = e.data["chat_call"].as_i64()?;
    let receipt: Receipt = serde_json::from_str(&e.text).ok()?;
    if receipt.version != 1
        || receipt.result != e.id
        || receipt.call != call
        || receipt.owner <= 0
        || receipt.owner >= call
        || call > e.parent
        || e.parent >= e.id
    {
        return None;
    }
    let batch = Batch::parse(e.data["args"].as_str()?).ok()?;
    if batch.key != receipt.key || batch.digest() != receipt.digest {
        return None;
    }
    Some((
        receipt,
        batch.messages.into_iter().map(|m| m.text).collect(),
    ))
}

/// Project a committed personal `emit_chat` result, never a call/draft, failed
/// tool or retry. Stable identity: (session, entry.id, zero-based ordinal).
/// All messages in the group share the same atomic branch point.
pub fn chat_messages(entry: &Entry) -> Option<Vec<String>> {
    group(entry).map(|(_, messages)| messages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_bounded_local_messages() {
        for malformed in [
            json!({"key":"k","messages":[]}),
            json!({"key":"k","messages":[{"text":" \t"}]}),
            json!({"key":"k","messages":[{"text":"x","role":"user"}]}),
            json!({"key":"k","messages":[{"text":"x"}],"session":"elsewhere"}),
            json!({"key":"k","messages":[{"text":"字".repeat(MAX_TEXT/3 + 1)}]}),
            json!({"key":"k","messages":vec![json!({"text":"x"});MAX_COUNT+1]}),
            json!({"key":" ","messages":[{"text":"x"}]}),
        ] {
            assert!(Batch::parse(&malformed.to_string()).is_err());
        }
        let batch =
            Batch::parse(r#"{"key":"k","messages":[{"text":"same"},{"text":"same"}]}"#).unwrap();
        assert_eq!(batch.messages.len(), 2);
    }

    #[test]
    fn scoped_to_cell_and_shadows_but_preserves_existing_extension() -> Result<()> {
        let cfg = Config::parse(&format!(
            "{TEMPLATE}\n[[extensions]]\nslot='tool'\nname='emit_chat'\ncommand='echo legacy'\ndescription='legacy'"
        ))?;
        let personal = tools::scoped(&cfg, peer::Identity::Personal);
        assert_eq!(personal, tools::scoped(&cfg, peer::Identity::Personal));
        let named = |v: &Value| v["function"]["name"] == NAME;
        let found: Vec<_> = personal.iter().filter(|t| named(t)).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["function"]["parameters"], schema());
        assert_eq!(
            tools::definitions(&cfg).into_iter().find(named).unwrap()["function"]["description"],
            "legacy"
        );
        assert!(
            !tools::definitions(&Config::parse(TEMPLATE)?)
                .iter()
                .any(named)
        );
        assert!(!peer::is_tool(NAME));
        assert!(
            !peer::scoped(peer::Identity::Personal)
                .iter()
                .any(|t| t["name"] == NAME)
        );
        Ok(())
    }
}

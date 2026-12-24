//! Run-scoped Cell tasks; never addressable through the session API.
use crate::*;
use serde_json::json;
pub mod native;
pub mod settings;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Summary {
    pub id: String,
    pub parent_run: i64,
    pub node: i64,
    pub role: String,
    /// Display title. The full assignment is stored separately in `Detail::task`.
    pub description: String,
    pub model: String,
    pub state: String,
    pub started: i64,
    pub ended: Option<i64>,
    /// Cumulative usage for the parent session's metrics.
    pub tokens: u64,
    /// Full input (including cached tokens) for the latest model request.
    pub input_tokens: Option<u64>,
    /// Output for that same request, not the sum of past requests.
    pub output_tokens: Option<u64>,
    pub activity: String,
    pub waiting: bool,
    pub result: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Detail {
    pub task: String,
    pub entries: Vec<Entry>,
    pub live: Live,
    pub cursor: u64,
    pub more: bool,
}

const TITLE_LIMIT: usize = 96;

fn title_line(text: &str) -> Option<String> {
    let separator = |c: char| c.is_whitespace() || c.is_control();
    let line = text
        .trim_matches(separator)
        .split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
        .next()?
        .trim_matches(separator);
    if line.starts_with(['{', '[']) || uuid::Uuid::parse_str(line).is_ok() {
        return None;
    }
    let mut words = line.split(separator).filter(|word| !word.is_empty());
    let title: String = words
        .next()?
        .chars()
        .chain(words.flat_map(|word| std::iter::once(' ').chain(word.chars())))
        .take(TITLE_LIMIT)
        .collect();
    Some(title.trim_end().into())
}

pub(crate) fn title(description: &str, task: &str, role: &str, id: &str) -> String {
    // Older callers may omit the title. Only derive a display excerpt; never
    // shorten the assignment that is recorded and sent to the child.
    title_line(description)
        .or_else(|| title_line(task))
        .unwrap_or_else(|| format!("{role} · {}", clip(id, 6)))
}

pub fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "spawn_agent" | "send_agent_message" | "wait_agent" | "close_agent"
    )
}
pub(crate) fn definitions() -> Vec<Value> {
    let text = json!({"type":"string","minLength":1});
    let tool = |name: &str, description: &str, properties: Value, required: Vec<&str>| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","additionalProperties":false,"properties":properties,"required":required}}});
    vec![
        tool(
            "spawn_agent",
            concat!(
                "Start a temporary local Cell agent asynchronously. Supply a short display title in description and the full assignment in task. ",
                "Handle simple tasks yourself. Delegate distinct parallel work or context-heavy research, never duplicate it. Give workers disjoint file ownership. Explorer is read-only; worker implements; default solves general tasks. ",
                "On retry reuse the key and identical arguments. By default only task is shared. Fork adds recent public conversation text (Personal: current user input only); omit it for sensitive work. ",
                "You integrate, verify and deliver; recover from individual failures. Uncollected results arrive automatically before your turn ends."
            ),
            json!({
                "role": {"enum": ["default", "explorer", "worker"], "type": "string"},
                "description": {"type": "string", "maxLength": TITLE_LIMIT, "description": "User-facing title: a short, single-line action phrase in the user's language (e.g. 核对封面比例). No IDs, structured data, sensitive details or claims of success. Keep it unchanged on retry. Not sent to the child."},
                "task": {"type": "string", "minLength": 1, "description": "Full, self-contained assignment for the child: include the goal, scope, necessary context, constraints and expected deliverable. It can be multiline; do not shorten it to fit the display title."},
                "key": text, "model": text, "reasoning_effort": text, "fork_context": {"type": "boolean"}
            }),
            vec!["task"],
        ),
        tool(
            "send_agent_message",
            "Steer your running temporary agent at its next step.",
            json!({"id":text,"message":text}),
            vec!["id", "message"],
        ),
        tool(
            "wait_agent",
            "Wait for any listed uncollected result, or all with all=true. Default 30s. Results delivered once; use offset for more text.",
            json!({"ids":{"type":"array","items":text,"minItems":1},"all":{"type":"boolean"},"timeout_ms":{"type":"integer","minimum":1,"maximum":120000},"offset":{"type":"integer","minimum":0}}),
            vec!["ids"],
        ),
        tool(
            "close_agent",
            "Cancel one temporary agent. Safe to repeat; history is preserved.",
            json!({"id":text}),
            vec!["id"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn old_summaries_do_not_present_cumulative_tokens_as_latest_usage() {
        let summary: Summary = serde_json::from_value(json!({"tokens": 1500})).unwrap();
        assert_eq!(summary.tokens, 1500);
        assert_eq!((summary.input_tokens, summary.output_tokens), (None, None));
    }

    #[test]
    fn spawn_schema_distinguishes_optional_title_and_required_full_task() {
        let tool = definitions()
            .into_iter()
            .find(|d| d["function"]["name"] == "spawn_agent")
            .unwrap();
        let params = &tool["function"]["parameters"];
        assert_eq!(params["required"], json!(["task"]));
        assert_eq!(
            params["properties"]["description"]["maxLength"],
            json!(TITLE_LIMIT)
        );
        assert!(params["properties"]["task"].get("maxLength").is_none());
        for field in ["description", "task"] {
            assert!(params["properties"][field]["description"].is_string());
        }
    }

    #[test]
    fn explicit_title_is_single_line_with_normalized_spacing() {
        for separator in ["\r\n", "\r", "\n", "\u{85}", "\u{2028}", "\u{2029}"] {
            let description = format!("\t核对\t 封面比例{separator}不要显示这行");
            assert_eq!(
                title(&description, "Complete assignment", "worker", ID),
                "核对 封面比例"
            );
        }
    }

    #[test]
    fn invalid_or_omitted_title_falls_back_to_a_task_excerpt() {
        let task = "  Review\tinput routing\nPreserve full instructions and verification steps.";
        for description in ["", " \t\0", "{\"scope\":1}", "[1, 2]", ID] {
            assert_eq!(
                title(description, task, "worker", ID),
                "Review input routing"
            );
        }
        let id_then_details = format!("{ID}\nDo not show this either");
        assert_eq!(
            title(&id_then_details, "{\"scope\":1}", "worker", ID),
            "worker · 012345…"
        );
    }

    #[test]
    fn title_limit_counts_chars_instead_of_bytes() {
        let long = "字".repeat(TITLE_LIMIT + 1);
        let bounded = "字".repeat(TITLE_LIMIT);
        assert_eq!(title(&long, "Full assignment", "worker", ID), bounded);
        assert_eq!(title("", &long, "worker", ID), bounded);
        let almost = "字".repeat(TITLE_LIMIT - 1);
        let title_with_gap = format!("{almost}  rest");
        assert_eq!(
            title(&title_with_gap, "Full assignment", "worker", ID),
            almost
        );
    }
}

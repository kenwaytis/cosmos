//! Questions and answers correspond by position. The Host, not the client or
//! provider, supplies the durable call node that identifies a pending request.
use crate::*;

pub const WAITING: &str = "Waiting for your answer";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Questions {
    pub questions: Vec<Question>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default)]
    pub multi_select: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    pub description: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom: String,
}

impl Questions {
    pub fn parse(args: &str) -> Result<Self> {
        let input: Self = serde_json::from_str(args)?;
        ensure!(!input.questions.is_empty(), "No questions");
        for q in &input.questions {
            ensure!(!q.question.trim().is_empty(), "Empty question");
            let mut labels = std::collections::HashSet::new();
            for opt in &q.options {
                ensure!(
                    !opt.label.trim().is_empty() && labels.insert(opt.label.trim()),
                    "Expected distinct nonempty option labels"
                );
            }
        }
        Ok(input)
    }
    pub fn validate(&self, answers: &[Answer]) -> Result<()> {
        ensure!(
            self.questions.len() == answers.len(),
            "Answer every question"
        );
        for (q, a) in self.questions.iter().zip(answers) {
            let mut seen = std::collections::HashSet::new();
            ensure!(
                a.selected
                    .iter()
                    .all(|s| seen.insert(s) && q.options.iter().any(|o| &o.label == s)),
                "Invalid option"
            );
            ensure!(
                a.custom.is_empty() || !a.custom.trim().is_empty(),
                "Empty answer"
            );
            let count = a.selected.len() + usize::from(!a.custom.is_empty());
            ensure!(
                count == 1 || (q.multi_select && count > 1),
                "Invalid answer count"
            );
        }
        Ok(())
    }
}

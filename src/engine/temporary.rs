//! No Session, Store reference, system files, extension, title job, tool loop,
//! diagnostics or cursor. History lives exclusively in the open Desktop view.
use super::*;

fn request(m: &Model, nonce: &str, messages: Vec<String>) -> Result<Value> {
    ensure!(
        uuid::Uuid::parse_str(nonce).is_ok()
            && messages.len() % 2 == 1
            && messages.len() <= 99
            && messages.iter().all(|s| !s.trim().is_empty()),
        "Invalid temporary conversation"
    );
    ensure!(
        messages.iter().map(String::len).sum::<usize>() <= 96000,
        "Temporary conversation too long"
    );
    let messages = messages
        .into_iter()
        .enumerate()
        .map(|(i, t)| json!({"role":if i%2==0{"user"}else{"assistant"},"content":t}))
        .collect();
    Ok(model::body(
        m,
        &format!("temporary-{nonce}"),
        messages,
        vec![],
    ))
}
impl Engine {
    pub(super) async fn temporary(
        &self,
        route: String,
        nonce: String,
        messages: Vec<String>,
    ) -> Result<Reply> {
        let models = self.providers.available(&self.lock().config).1;
        if messages.is_empty() {
            let routes = models
                .iter()
                .filter_map(recollection::compatible)
                .collect::<Vec<_>>();
            return Ok(Reply {
                text: serde_json::to_string(&routes)?,
                ..Default::default()
            });
        }
        let mut m = models
            .into_iter()
            .find(|m| recollection::compatible(m).is_some_and(|r| r.key == route))
            .context("Temporary model unavailable")?;
        m.single_attempt = true;
        let body = request(&m, &nonce, messages)?;
        let mut answer = model::Answer::default();
        let meter = metrics::Meter::default();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(120),
            model::complete(
                &self.providers,
                &m,
                body,
                &mut answer,
                &meter,
                |_| {},
                model::Origin::Temporary,
            ),
        )
        .await;
        ensure!(
            matches!(result, Ok(Ok(())))
                && answer.calls.is_empty()
                && !answer.text.trim().is_empty(),
            "Temporary response unavailable"
        );
        Ok(Reply {
            text: clip(&answer.text, 48000),
            ..Default::default()
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_has_only_the_explicit_transcript() -> Result<()> {
        let mut m = Config::parse(TEMPLATE)?.models.remove(0);
        m.api = "openai".into();
        m.extra = Value::Null;
        let id = uuid::Uuid::new_v4().to_string();
        let input = vec!["temporary".into(), "reply".into(), "next".into()];
        let body = request(&m, &id, input)?;
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][0]["content"], "temporary");
        assert!(body.get("tools").is_none());
        assert!(request(&m, &id, vec!["a".into(), "b".into()]).is_err());
        Ok(())
    }
}

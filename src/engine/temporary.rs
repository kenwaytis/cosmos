//! Only the explicit Desktop transcript crosses turns. Attachment authority and
//! tool messages live in one request future, never in a Session or Store.
use super::*;
use attachments::Attachment;
use std::time::Duration;

const UNAVAILABLE: &str = "Temporary response unavailable";
const TOOL_HINT: &str = "Temporary attachment request failed. Choose a model that supports tool calls or remove the attachments.";
const BUDGET: &str = "Temporary attachment budget exceeded; request a smaller range";
const INVALID: &str = "Invalid temporary attachment call";

fn transcript(nonce: &str, mut messages: Vec<String>, files: &[Attachment]) -> Result<Vec<Value>> {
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
    if let Some(last) = messages.last_mut() {
        last.push_str(&attachments::metadata(files));
    }
    Ok(messages
        .into_iter()
        .enumerate()
        .map(|(i, t)| json!({"role":if i%2==0{"user"}else{"assistant"},"content":t}))
        .collect())
}

const READ_ONLY: [&str; 2] = ["read_attachment", "search_attachment"];

fn definitions() -> Vec<Value> {
    attachments::tools()
        .into_iter()
        .filter(|t| {
            t["name"]
                .as_str()
                .is_some_and(|name| READ_ONLY.contains(&name))
        })
        .map(|t| {
            json!({"type":"function", "function":{
                "name":t["name"], "description":t["description"], "parameters":t["inputSchema"]
            }})
        })
        .collect()
}

async fn converse<F: Future<Output = Result<Entry>>>(
    m: &Model,
    nonce: &str,
    messages: Vec<String>,
    files: &[Attachment],
    mut complete: impl FnMut(Value) -> F,
) -> Result<Reply> {
    let mut history = transcript(nonce, messages, files)?;
    let id = format!("temporary-{nonce}");
    let mut remaining_calls = 8;
    let mut remaining_bytes: usize = 192_000;
    let mut ids = std::collections::HashSet::new();
    // Four batches at most, followed by one final model response. The same
    // deadline covers provider I/O, parsing and all attachment reads.
    for round in 0..=4 {
        let defs = if files.is_empty() {
            Vec::new()
        } else {
            definitions()
        };
        let body = model::body(m, &id, history.clone(), defs);
        let assistant = complete(body).await.map_err(|_| {
            anyhow::anyhow!(if files.is_empty() {
                UNAVAILABLE
            } else {
                TOOL_HINT
            })
        })?;
        let calls = assistant.data["calls"].as_array().context(UNAVAILABLE)?;
        if calls.is_empty() {
            ensure!(!assistant.text.trim().is_empty(), UNAVAILABLE);
            return Ok(Reply {
                text: clip(&assistant.text, 48000),
                ..Default::default()
            });
        }
        ensure!(!files.is_empty(), UNAVAILABLE);
        ensure!(round < 4 && calls.len() <= remaining_calls, BUDGET);
        remaining_calls -= calls.len();
        // Count replayed reasoning/native output too, not just tool results.
        remaining_bytes = remaining_bytes
            .checked_sub(serde_json::to_vec(&assistant)?.len())
            .context(BUDGET)?;
        let mut batch = Vec::new();
        for call in calls {
            let c: model::Call =
                serde_json::from_value(call.clone()).map_err(|_| anyhow::anyhow!(INVALID))?;
            ensure!(
                READ_ONLY.contains(&c.name.as_str())
                    && !c.id.trim().is_empty()
                    && c.id.len() <= 256
                    && ids.insert(c.id.clone())
                    && c.arguments.len() <= 8192,
                INVALID
            );
            let args: Value =
                serde_json::from_str(&c.arguments).map_err(|_| anyhow::anyhow!(INVALID))?;
            ensure!(args.is_object(), INVALID);
            let q = attachments::Query::parse(&c.name, args.clone())
                .map_err(|_| anyhow::anyhow!(INVALID))?;
            ensure!(files.iter().any(|a| a.id == q.id), INVALID);
            batch.push((c, args));
        }
        let mut entries = vec![assistant];
        for (call, args) in batch {
            let text = attachments::execute(files, &call.name, args)
                .await
                .map_err(|_| {
                    anyhow::anyhow!(
                        "Temporary attachment unavailable; check the file and select it again"
                    )
                })?;
            remaining_bytes = remaining_bytes.checked_sub(text.len()).context(BUDGET)?;
            entries.push(Entry {
                kind: "tool".into(),
                text,
                data: json!({"id":call.id}),
                ..Default::default()
            });
        }
        history.extend(model::history(&entries, m));
    }
    anyhow::bail!(BUDGET)
}

async fn bounded(
    cancel: &CancellationToken,
    limit: Duration,
    work: impl Future<Output = Result<Reply>>,
) -> Result<Reply> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => anyhow::bail!("Temporary request cancelled"),
        _ = tokio::time::sleep(limit) => anyhow::bail!("Temporary request timed out"),
        reply = work => reply,
    }
}

impl Engine {
    pub(super) async fn temporary(
        &self,
        route: String,
        nonce: String,
        messages: Vec<String>,
        attachments: Vec<Attachment>,
    ) -> Result<Reply> {
        let models = self.providers.available(&self.lock().config).1;
        if messages.is_empty() {
            ensure!(attachments.is_empty(), "Attachments require a chat message");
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
        let meter = metrics::Meter::default();
        let m = &m;
        let meter = &meter;
        let work = converse(m, &nonce, messages, &attachments, |body| async move {
            let mut answer = model::Answer::default();
            model::complete(
                &self.providers,
                m,
                body,
                &mut answer,
                meter,
                |_| {},
                model::Origin::Temporary,
            )
            .await?;
            let mut entry = answer.draft(&m.name, false, 0);
            entry.data["model_id"] = json!(m.id);
            entry.data["account"] = json!(m.account);
            entry.data["provider"] = json!(m.api);
            entry.data["output"] = Value::Array(answer.items.into_values().collect());
            Ok(entry)
        });
        bounded(&self.shutdown, Duration::from_secs(120), work).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NONCE: &str = "00000000-0000-4000-8000-000000000001";

    async fn simulate(
        m: &Model,
        nonce: &str,
        messages: Vec<String>,
        files: &[Attachment],
        mut complete: impl FnMut(Value) -> Result<Entry>,
    ) -> Result<Reply> {
        // Independent simulated chats run in one test process. Do not race
        // their scripted successes against the global reader admission cap.
        static SIMULATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _turn = SIMULATION.lock().await;
        converse(m, nonce, messages, files, |body| {
            std::future::ready(complete(body))
        })
        .await
    }
    fn model() -> Model {
        let mut m = Config::parse(TEMPLATE).unwrap().models.remove(0);
        m.api = "openai".into();
        m.extra = Value::Null;
        m
    }
    fn fixture() -> Result<(tempfile::TempDir, Attachment)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sample.txt");
        std::fs::write(
            &path,
            "first-fragment\nneedle second-fragment\nnever-read\n",
        )?;
        Ok((dir, attachments::select(&path)?))
    }
    fn answer(calls: Vec<Value>) -> Entry {
        Entry {
            kind: "assistant".into(),
            text: "done".into(),
            data: json!({"calls": calls}),
            ..Default::default()
        }
    }
    fn call(id: &str, name: &str, args: Value) -> Value {
        json!({"id":id,"name":name,"arguments":args.to_string()})
    }

    #[tokio::test]
    async fn temporary_has_only_the_explicit_transcript() -> Result<()> {
        let input = vec!["temporary".into(), "reply".into(), "next".into()];
        let reply = simulate(&model(), NONCE, input, &[], |body| {
            assert_eq!(body["messages"].as_array().unwrap().len(), 3);
            assert_eq!(body["messages"][0]["content"], "temporary");
            assert_eq!(body["messages"][2]["content"], "next");
            assert!(body.get("tools").is_none());
            Ok(answer(vec![]))
        })
        .await?;
        assert_eq!(reply.text, "done");
        assert!(transcript(NONCE, vec!["a".into(), "b".into()], &[]).is_err());
        assert!(transcript(NONCE, vec!["x".repeat(96001)], &[]).is_err());
        assert!(transcript("bad", vec!["a".into()], &[]).is_err());
        let result = simulate(&model(), NONCE, vec!["a".into()], &[], |_| {
            Ok(answer(vec![call("c", "read_attachment", json!({}))]))
        })
        .await;
        assert_eq!(result.unwrap_err().to_string(), UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn metadata_then_only_requested_results_and_no_reuse() -> Result<()> {
        let (dir, a) = fixture()?;
        let files = [a.clone()];
        let mut requests = Vec::new();
        let reply = simulate(
            &model(),
            NONCE,
            vec!["old".into(), "ok".into(), "inspect".into()],
            &files,
            |body| {
                requests.push(body);
                Ok(if requests.len() == 1 {
                    answer(vec![
                        call("r", "read_attachment", json!({"id":a.id,"limit":1})),
                        call(
                            "s",
                            "search_attachment",
                            json!({"id":a.id,"query":"needle"}),
                        ),
                    ])
                } else {
                    answer(vec![])
                })
            },
        )
        .await?;
        assert_eq!(requests.len(), 2);
        let first = &requests[0];
        assert_eq!(first["messages"][0]["content"], "old");
        assert_eq!(
            first["messages"][2]["content"],
            format!("inspect{}", attachments::metadata(&files))
        );
        assert_eq!(first["tools"].as_array().unwrap().len(), 2);
        assert_eq!(first["tools"][0]["function"]["name"], "read_attachment");
        assert_eq!(first["tools"][1]["function"]["name"], "search_attachment");
        assert_eq!(
            first["tools"][0]["function"]["parameters"]["additionalProperties"],
            false
        );
        for forbidden in [
            "first-fragment",
            "second-fragment",
            "never-read",
            "\"path\"",
            "identity",
            dir.path().file_name().unwrap().to_str().unwrap(),
        ] {
            assert!(!first.to_string().contains(forbidden));
        }
        let replay = &requests[1]["messages"];
        assert_eq!(replay[3]["tool_calls"][0]["id"], "r");
        assert_eq!(replay[4]["tool_call_id"], "r");
        assert_eq!(replay[5]["tool_call_id"], "s");
        assert!(replay[4].to_string().contains("first-fragment"));
        assert!(replay[5].to_string().contains("second-fragment"));
        assert!(!replay.to_string().contains("never-read"));
        assert_eq!(reply.text, "done");
        assert!(!serde_json::to_string(&reply)?.contains("first-fragment"));
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        let (_other, b) = fixture()?;
        let err = simulate(&model(), NONCE, vec!["again".into()], &[b], |body| {
            assert!(!body.to_string().contains(&a.id));
            Ok(answer(vec![call(
                "r",
                "read_attachment",
                json!({"id":a.id}),
            )]))
        })
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), INVALID);
        Ok(())
    }

    #[tokio::test]
    async fn provider_tool_shapes_use_existing_adapters() -> Result<()> {
        let (_dir, a) = fixture()?;
        for api in ["anthropic", "responses", "chatgpt", "deepseek"] {
            let mut m = model();
            m.api = api.into();
            m.effort = "high".into();
            m.capabilities.parallel = Some(false);
            let mut first = true;
            simulate(
                &m,
                NONCE,
                vec!["inspect".into()],
                std::slice::from_ref(&a),
                |body| {
                    if first {
                        first = false;
                        let mut entry = answer(vec![call(
                            "r",
                            "read_attachment",
                            json!({"id":a.id,"limit":1}),
                        )]);
                        entry.data["model"] = json!(m.name);
                        entry.data["model_id"] = json!(m.id);
                        entry.data["account"] = json!(m.account);
                        entry.data["provider"] = json!(m.api);
                        entry.data["reasoning"] = json!("reason");
                        return Ok(entry);
                    }
                    match api {
                        "anthropic" => {
                            assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
                            assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "r");
                        }
                        "responses" | "chatgpt" => {
                            assert_eq!(body["store"], false);
                            assert_eq!(body["parallel_tool_calls"], false);
                            assert_eq!(body["input"][3]["type"], "function_call_output");
                            if api == "chatgpt" {
                                assert_eq!(body["input"][2]["namespace"], "cosmos");
                            }
                        }
                        _ => assert_eq!(body["messages"][1]["reasoning_content"], "reason"),
                    }
                    Ok(answer(vec![]))
                },
            )
            .await?;
            assert!(!first);
        }
        Ok(())
    }

    #[tokio::test]
    async fn rejects_malformed_calls_before_reading_and_hides_errors() -> Result<()> {
        let (_dir, a) = fixture()?;
        std::fs::remove_file(&a.path)?;
        let valid = call("a", "read_attachment", json!({"id":a.id}));
        for bad in [
            call("b", "shell", json!({"id":a.id})),
            call("b", "read_attachment", json!({"id":a.id,"path":"other"})),
            call(
                "b",
                "read_attachment",
                json!({"id":a.id,"member":"../escape"}),
            ),
            call("b", "read_attachment", json!({"id":a.id,"limit":201})),
            call("b", "search_attachment", json!({"id":a.id})),
            json!({"id":"b","name":"read_attachment","arguments":"{"}),
            valid.clone(),
        ] {
            let err = simulate(
                &model(),
                NONCE,
                vec!["test".into()],
                std::slice::from_ref(&a),
                |_| Ok(answer(vec![valid.clone(), bad.clone()])),
            )
            .await
            .unwrap_err();
            assert_eq!(err.to_string(), INVALID);
        }
        let err = simulate(
            &model(),
            NONCE,
            vec!["test".into()],
            std::slice::from_ref(&a),
            |_| Ok(answer(vec![valid.clone()])),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("select it again"));
        assert!(!format!("{err:#}").contains(&a.path));
        let err = simulate(&model(), NONCE, vec!["test".into()], &[a], |_| {
            anyhow::bail!("unsupported tools: sensitive provider detail")
        })
        .await
        .unwrap_err();
        assert_eq!(format!("{err:#}"), TOOL_HINT);
        Ok(())
    }

    #[tokio::test]
    async fn bounds_rounds_calls_and_replay_bytes() -> Result<()> {
        let (_dir, a) = fixture()?;
        for (count, bytes, expected) in [(1, 0, 5), (3, 0, 3), (1, 192000, 1)] {
            let mut n = 0;
            let err = simulate(
                &model(),
                NONCE,
                vec!["test".into()],
                std::slice::from_ref(&a),
                |_| {
                    n += 1;
                    let mut entry = answer(
                        (0..count)
                            .map(|i| {
                                call(&format!("{n}-{i}"), "read_attachment", json!({"id":a.id}))
                            })
                            .collect(),
                    );
                    entry.data["reasoning"] = "x".repeat(bytes).into();
                    Ok(entry)
                },
            )
            .await
            .unwrap_err();
            assert_eq!(err.to_string(), BUDGET);
            assert_eq!(n, expected);
        }
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_and_timeout_drop_work() {
        let cancel = CancellationToken::new();
        let result = bounded(&cancel, Duration::from_secs(1), async {
            cancel.cancel();
            std::future::pending().await
        })
        .await;
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        let result = bounded(
            &CancellationToken::new(),
            Duration::from_millis(1),
            std::future::pending(),
        )
        .await;
        assert!(result.unwrap_err().to_string().contains("timed out"));
    }
}

//! Adapter-independent tool schemas and a stdio MCP frontend. The Host, not
//! the model, supplies the short-lived sender capability.
use crate::*;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};

pub fn tools() -> Vec<Value> {
    let string = json!({"type":"string"});
    let number = json!({"type":"integer","minimum":0});
    let tool = |name: &str, description: &str, mut props: Value, required: &[&str]| {
        props["host"] = json!({"type":"string","description":"Optional authorized remote host name from list_sessions"});
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}})
    };
    vec![
        tool(
            "list_sessions",
            "Discover directly linked Cosmos sessions, agents and native model routes.",
            json!({}),
            &[],
        ),
        tool(
            "read_session",
            "Read public history on the active branch, optionally after a node. Omit session for self.",
            json!({"session":string,"after":number,"limit":number}),
            &[],
        ),
        tool(
            "start_session",
            "Start a connected peer in this workspace. Use an advertised agent id, optional model route, and a unique stable key for retries. Optional wait in seconds.",
            json!({"agent":string,"model":string,"message":string,"key":string,"wait":number}),
            &["agent", "message", "key"],
        ),
        tool(
            "send_message",
            "Send to a connected peer at its next step by default (steer), or after completion (follow). Use a stable unique key for retries. Optional wait in seconds. Never auto-reply in a loop.",
            json!({"session":string,"message":string,"key":string,"wait":number,"mode":{"type":"string","enum":["steer","follow"]}}),
            &["session", "message", "key"],
        ),
    ]
}
pub fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "list_sessions" | "read_session" | "start_session" | "send_message"
    )
}
pub fn extension(exe: &std::path::Path) -> Result<String> {
    Ok(include_str!("peer.mjs")
        .replace("__EXE__", &serde_json::to_string(exe)?)
        .replace("__TOOLS__", &serde_json::to_string(&tools())?))
}
async fn invoke(params: &Value) -> Result<String> {
    let token = std::env::var("COSMOS_PEER_TOKEN")?;
    let mut client = transport::Client::connect(&Host::default()).await?;
    Ok(client
        .call(Request::Peer {
            token,
            name: params["name"].as_str().context("missing tool name")?.into(),
            arguments: params["arguments"].clone(),
        })
        .await?
        .text)
}
pub async fn serve(single: bool) -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let r: Value = serde_json::from_str(&line)?;
        if single {
            println!("{}", invoke(&r).await?);
            break;
        }
        if r["id"].is_null() {
            continue;
        }
        let result = match r["method"].as_str().unwrap_or_default() {
            "initialize" => {
                json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"cosmos","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools":tools()}),
            "tools/call" => {
                let output = invoke(&r["params"]).await;
                json!({"isError":output.is_err(),"content":[{"type":"text","text":output.unwrap_or_else(|e|e.to_string())}]})
            }
            _ => {
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","id":r["id"],"error":{"code":-32601,"message":"Unsupported method"}})
                );
                continue;
            }
        };
        println!("{}", json!({"jsonrpc":"2.0","id":r["id"],"result":result}));
    }
    Ok(())
}

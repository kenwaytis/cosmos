//! Register the installed binary in the `prompt` slot. No Cosmos SDK required.
use serde::Deserialize;
use std::io;

#[derive(Deserialize)]
struct Draft {
    input: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let draft: Draft = serde_json::from_reader(io::stdin().lock())?;
    let subject = match draft.input.trim() {
        "" => "the current working tree",
        text => text,
    };
    println!("Review {subject}. Do not edit files.\n");
    println!("1. Trace the behavior from public entry points.");
    println!("2. Report concrete regressions with paths, line numbers and a reproduction.");
    println!("3. Separate confirmed defects from missing coverage and open questions.");
    Ok(())
}

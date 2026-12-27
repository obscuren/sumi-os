//! Prints the rules and all tools as a model gets them, as one JSON object. The trial with a real model
//! reads this, so that it asks with the very same bytes.
//!
//! ```sh
//! cargo run -q --manifest-path frameworks/Cargo.toml -p sumi-ai --example tools
//! ```

use serde_json::{Value, json};
use sumi_ai::{About, Code, Skills, Tools};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tools = Tools::WINDOWS
        | Tools::LOOK
        | Tools::FIND
        | Tools::SAVE
        | Tools::WEB_FETCH
        | Tools::WEB_SEARCH
        | Tools::WORK
        | Tools::SKILL;
    // The host example uses the reviewed source files. Kokoro gets only the sealed directory.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../share/skills");
    let mut files = Vec::new();
    for name in include_str!("../../../share/skills.txt").lines() {
        if !Skills::valid_name(name) || files.len() == Skills::MAX {
            return Err("invalid skill list".into());
        }
        let bytes = std::fs::read(root.join(name).join("SKILL.md"))?;
        files.push((name.into(), bytes));
    }
    let skills = Skills::system(files)
        .filter(|s| !s.is_empty())
        .ok_or("invalid example recipes")?;
    let about = About {
        place: "another computer (My Mac)",
        called: Some("Qwen3.8 27B"),
    };
    let code = Code::kept("K7QD").ok_or("this is no code")?;
    let list = tools.list().into_iter().map(|tool| {
        let schema: Value = serde_json::from_str(&tool.schema)?;
        let function = json!({"name": tool.name, "description": tool.text, "parameters": schema});
        Ok(json!({"type": "function", "function": function}))
    });
    let list = list.collect::<serde_json::Result<Vec<_>>>()?;
    let rules = format!("{}\n\n{}", tools.rules(&about, &code), skills.catalogue());
    let all = json!({"code": code.secret(), "rules": rules, "tools": list});
    println!("{}", serde_json::to_string_pretty(&all)?);
    Ok(())
}

# Writing a New Agent Adapter for `agx`

Adding support for a new AI coding agent (e.g. OpenCode, Aider, Cursor CLI, Roo Code) takes **one file** under `src/adapters/<agent>.rs`!

## 1. Implement `AgentAdapter`

```rust
use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session};
use anyhow::Result;
use std::path::Path;

pub struct MyAgentAdapter;

impl AgentAdapter for MyAgentAdapter {
    fn id(&self) -> &'static str { "my-agent" }
    fn display_name(&self) -> &'static str { "MyAgent" }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        // Scan native storage read-only and return normalized Session structs
        Ok(vec![])
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        // Parse native JSON/JSONL/SQLite into NormalizedMessage
        Ok(vec![])
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["my-agent".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["my-agent".into()]
    }
}
```

## 2. Register in `src/adapters/mod.rs`
Add `pub mod my_agent;` and append `Box::new(my_agent::MyAgentAdapter)` inside `builtin_adapters()`.

## 3. Guidelines
- **Never write to or delete** the agent's native session files.
- **Never collect secret values** (tokens/API keys/env values) when extracting metadata.
- Keep `discover_sessions` fast (<50ms) by peeking headers/metadata first and deferring full message parsing to `parse_messages`.

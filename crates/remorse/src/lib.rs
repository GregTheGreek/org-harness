pub use remorse_claude::{
    ClaudeOptions, ClaudePrompt, compose_claude, compose_claude_configured,
    compose_claude_with_prompt, compose_claude_with_tools,
};
pub use remorse_nanocode::history::projection as history_projection;
pub use remorse_nanocode::{compose_ephemeral_harness, compose_harness};
pub use remorse_runtime::prompt::{TurnAuthorization, TurnContextSource, assemble_turn_context};
pub use remorse_runtime::*;

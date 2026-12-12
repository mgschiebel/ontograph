//! Tool-handler contract. The eight MCP tools (service spec §3.2) each implement this seam;
//! no handler logic exists in the foundation slice.

use crate::response::ToolResponse;

pub struct ToolRequest {
    pub tool: String,
    pub input: String,
}

#[derive(Debug)]
pub struct ToolError(pub String);

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

pub trait ToolHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError>;
}

//! Small helpers shared across tool modules.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// Note for maintainers: the `account` doc-string is duplicated on every
// tool's arg struct rather than hoisted to a shared constant —
// `#[doc = CONST]` isn't accepted as attribute input, and schemars
// needs a literal to walk. The duplication is the trade-off.

/// Input schema shared by tools whose only parameter is the optional
/// `account` selector (no pagination, no IDs, no body).
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct AccountOnlyArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// Acknowledgement returned by tools that target Hevy endpoints which
/// respond with an empty body on success (currently body-measurement
/// writes).
///
/// A typed ack gives the LLM a well-defined output schema instead of the
/// opaque `null` the wire protocol would otherwise surface.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct OperationAck {
    /// Always `true` — the tool would have failed otherwise.
    pub ok: bool,
}

impl OperationAck {
    #[must_use]
    pub const fn success() -> Self {
        Self { ok: true }
    }
}

/// Normalise a user-supplied page size to a value the server accepts.
/// * `None` → `default`
/// * `Some(0)` → `1`
/// * otherwise clamped to `[1, default]`
#[must_use]
pub fn clamp_page_size(provided: Option<u32>, default: u32) -> u32 {
    match provided {
        None => default,
        Some(0) => 1,
        Some(n) => n.min(default).max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_defaults_when_missing() {
        assert_eq!(clamp_page_size(None, 10), 10);
    }

    #[test]
    fn clamp_rejects_zero() {
        assert_eq!(clamp_page_size(Some(0), 10), 1);
    }

    #[test]
    fn clamp_caps_at_default() {
        assert_eq!(clamp_page_size(Some(100), 10), 10);
    }

    #[test]
    fn clamp_passes_through_valid() {
        assert_eq!(clamp_page_size(Some(5), 10), 5);
    }
}

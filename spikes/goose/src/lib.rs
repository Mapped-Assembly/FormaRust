//! P0 compile-time boundary probe; not a robot controller.
pub use oi_kit_agent::{events, inference, machine, max_turns, tool};
pub use oi_kit_provider_types as provider_types;
pub use oi_kit_providers as providers;

/// Verify that the existing canonical error contract can cross the adapter boundary.
pub fn unavailable_action() -> forma_core::Error {
    forma_core::Error::new(
        "action_unavailable",
        "robot",
        "P0 probe; no physics action executed",
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn canonical_error_is_preserved() {
        let error = super::unavailable_action();
        assert_eq!(error.code, "action_unavailable");
        assert_eq!(error.path, "robot");
    }
}

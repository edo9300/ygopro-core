//! The `Debug` script library. Upstream: `libdebug.cpp`.

use crate::script::lua::{Cx, DuelHandle, Flow, ScriptError, State};

/// `Debug.Message(...)`: each argument is logged as a line from the script.
fn message(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    for i in 1..=cx.arg_count() {
        let text = cx.display_string(i).unwrap_or_else(|| "userdata".to_owned());
        if let Some(h) = cx.context::<DuelHandle>() {
            h.duel().log_from_script(&text);
        }
    }
    Ok(Flow::Return)
}

/// Registers the `Debug` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library("Debug", &[("Message", message)]);
}

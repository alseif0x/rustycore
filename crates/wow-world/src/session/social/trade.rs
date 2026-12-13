//! Represented trade sessions at the Session boundary.
//!
//! Moved out of the Session root under #615 and reduced to the Session-side
//! adapter under #1263 F5: the trade bodies and their canonical/represented
//! transitions now live in `wow-world-social::trade_handlers`, and this
//! module only builds the borrowed context for the World callers that still
//! need it.

use super::*;
use wow_world_social::TradeHandlerCxLikeCpp;

impl WorldSession {
    fn trade_handler_cx_like_cpp(&mut self) -> TradeHandlerCxLikeCpp<'_> {
        let (social, inventory, spell_state, hub) = crate::session::split_trade_mut(self);
        TradeHandlerCxLikeCpp::new(hub, social, inventory, spell_state)
    }

    pub(crate) fn clear_represented_active_trade_partner_like_cpp(&mut self) -> bool {
        self.trade_handler_cx_like_cpp()
            .clear_represented_active_trade_partner_like_cpp()
    }

    pub(crate) fn set_represented_trade_accepted_like_cpp_for_command(
        &mut self,
        accepted: bool,
    ) -> bool {
        self.trade_handler_cx_like_cpp()
            .set_represented_trade_accepted_like_cpp_for_command(accepted)
    }
}

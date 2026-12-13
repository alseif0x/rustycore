//! Represented area, zone, trigger and weather state.
//!
//! Moved out of the Session root under #632. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

#[cfg(test)]
pub(crate) fn set_area_trigger_script_dispatcher_for_test(
    session: &mut WorldSession,
    dispatcher: AreaTriggerScriptDispatcherLikeCpp,
) {
    session
        .view
        .set_area_trigger_script_dispatcher_like_cpp(dispatcher);
}

impl WorldSession {
    pub(crate) fn dispatch_area_trigger_script_like_cpp(
        &mut self,
        dispatcher: Option<&AreaTriggerScriptDispatcherLikeCpp>,
        script_id: ScriptIdLikeCpp,
        trigger_id: u32,
        entered: bool,
    ) -> Option<bool> {
        let dispatcher = Arc::clone(dispatcher?);
        Some(dispatcher(self, script_id, trigger_id, entered))
    }
    pub fn set_area_table_store(&mut self, store: Arc<AreaTableStore>) {
        self.core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
        self.catalogs.area_table_store = Some(store);
    }
}

impl crate::session::state::SessionWorldView {
    #[cfg(test)]
    pub(crate) fn set_area_trigger_script_dispatcher_like_cpp(
        &mut self,
        dispatcher: AreaTriggerScriptDispatcherLikeCpp,
    ) {
        self.area_trigger_script_dispatcher_like_cpp = Some(dispatcher);
    }
}

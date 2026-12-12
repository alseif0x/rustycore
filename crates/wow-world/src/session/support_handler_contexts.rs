//! Support handler host adapter (#1263 F5).

use wow_handler::HandlerFuture;
use wow_world_lifecycle::{SupportHandlerCxLikeCpp, SupportHandlerHostLikeCpp};

use crate::handlers::character_login_host::logout_player_after_object_update_failed_like_cpp as self_logout;
use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};

impl SupportHandlerHostLikeCpp<SessionHandlerCatalogsLikeCpp> for WorldSession {
    fn support_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
    ) -> SupportHandlerCxLikeCpp<'a> {
        let (lifecycle, hub) = crate::session::split_lifecycle_mut(self);
        SupportHandlerCxLikeCpp::new(lifecycle, hub, catalogs.support_feature_policy.as_ref())
    }
    fn logout_player_after_object_update_failed_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(self_logout(self, catalogs))
    }
}

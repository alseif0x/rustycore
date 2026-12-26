// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::sync::Arc;
use tracing::warn;
use wow_core::ObjectGuid;

/// Compute C++ `Player::m_nextMailDelivereTime` (`Player::UpdateNextMailTimeAndUnreads`,
/// `Player.cpp:2604-2621`) from hydrated mails: minimum `deliver_time` strictly greater
/// than `now_secs` among non-deleted mails, or `0` if none remain.
pub(crate) fn earliest_future_mail_deliver_time_like_cpp(
    mails: &[wow_entities::PlayerMailRecord],
    now_secs: i64,
) -> i64 {
    mails
        .iter()
        .filter(|mail| !mail.is_deleted())
        .filter_map(|mail| {
            let deliver_time = i64::try_from(mail.deliver_time).unwrap_or(i64::MAX);
            (deliver_time > now_secs).then_some(deliver_time)
        })
        .min()
        .unwrap_or(0)
}

impl crate::session::HubMut<'_> {
    /// Returns `false` after kicking when mail hydration fails; login aborts.
    pub async fn load_character_mail_for_login_like_cpp(
        &mut self,
        player_lifecycle_port: &Arc<dyn wow_persistence::PlayerLifecyclePortLikeCpp>,
        guid: ObjectGuid,
    ) -> bool {
        let mail_rows = match player_lifecycle_port
            .load_login_auxiliary_like_cpp(
                wow_persistence::PlayerLoginAuxiliaryLoadRequestLikeCpp::Mail {
                    player_guid: guid.counter() as u64,
                },
            )
            .await
        {
            wow_persistence::PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                wow_persistence::PlayerLoginAuxiliaryLoadedLikeCpp::Mail(rows),
            ) => rows,
            wow_persistence::PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Failed { reason } => {
                warn!(player_guid = guid.counter(), %reason, "failed to load canonical Player mail owner");
                self.core
                    .kick("WorldSession::HandlePlayerLogin Player mail hydration failed");
                return false;
            }
            _ => {
                self.core
                    .kick("WorldSession::HandlePlayerLogin invalid Player mail hydration outcome");
                return false;
            }
        };
        let mails: Vec<wow_entities::PlayerMailRecord> = mail_rows
            .into_iter()
            .map(|row| wow_entities::PlayerMailRecord {
                mail_id: row.mail_id,
                message_type: row.message_type,
                sender: row.sender,
                receiver: row.receiver,
                template_id: (row.template_id != 0).then_some(row.template_id),
                deliver_time: row.deliver_time,
                expire_time: row.expire_time,
                checked_flags: row.checked_flags,
                stationery_id: row.stationery_id,
                subject: row.subject,
                body: row.body,
                money: row.money,
                cod: row.cod,
                items: Vec::new(),
                state: wow_constants::mail::mail_state::MAIL_STATE_UNCHANGED,
            })
            .collect();
        let now_secs = crate::session::connection_identity::unix_now();
        let next_future_deliver = earliest_future_mail_deliver_time_like_cpp(&mails, now_secs);
        if !self.shared().replace_owned_player_mails_like_cpp(mails) {
            self.core
                .kick("WorldSession::HandlePlayerLogin canonical Player mail owner disappeared");
            return false;
        }
        let _ = self.core.with_owned_player_mut_like_cpp(|player| {
            player
                .gameplay_state_mut()
                .next_mail_deliver_time_secs_like_cpp = next_future_deliver;
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::earliest_future_mail_deliver_time_like_cpp;
    use wow_constants::mail::mail_state;
    use wow_entities::PlayerMailRecord;

    #[test]
    fn earliest_future_mail_deliver_time_ignores_past_equal_and_deleted_mails() {
        let mails = vec![
            PlayerMailRecord {
                mail_id: 1,
                deliver_time: 900,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 2,
                deliver_time: 1_000,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 3,
                deliver_time: 1_050,
                state: mail_state::MAIL_STATE_DELETED,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 4,
                deliver_time: 4_600,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 5,
                deliver_time: 1_900,
                ..Default::default()
            },
        ];
        assert_eq!(
            earliest_future_mail_deliver_time_like_cpp(&mails, 1_000),
            1_900
        );
        assert_eq!(earliest_future_mail_deliver_time_like_cpp(&mails, 4_600), 0);
        assert_eq!(earliest_future_mail_deliver_time_like_cpp(&[], 1_000), 0);
    }
}

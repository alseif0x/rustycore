// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Login-database RBAC catalog and account-permission loaders (`AccountMgr::LoadRBAC`,
//! `RBACData::LoadFromDB`).

use std::sync::atomic::{AtomicBool, Ordering};

use crate::{LoginDatabase, LoginStatements};

static RBAC_CATALOG_FETCHED_LIKE_CPP: AtomicBool = AtomicBool::new(false);

/// Raw `auth.{rbac_permissions, rbac_linked_permissions, rbac_default_permissions}`
/// rows fetched once per process for `RbacCatalogLikeCpp::from_db_rows_like_cpp`.
pub struct RbacCatalogDbRowsLikeCpp {
    pub permissions: Vec<(u32, String)>,
    pub linked: Vec<(u32, u32)>,
    pub defaults: Vec<(u8, u32)>,
}

/// Fetch `auth` RBAC catalog tables once per process. Returns `Some(rows)` on
/// the first successful non-empty fetch and `None` on subsequent calls or DB failure.
pub async fn load_rbac_catalog_rows_once_like_cpp(
    login_db: &LoginDatabase,
    realm_id: u16,
) -> Option<RbacCatalogDbRowsLikeCpp> {
    if RBAC_CATALOG_FETCHED_LIKE_CPP
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return None;
    }

    let perms_stmt = login_db.prepare(LoginStatements::SEL_RBAC_PERMISSIONS);
    let links_stmt = login_db.prepare(LoginStatements::SEL_RBAC_LINKED_PERMISSIONS);
    let mut defaults_stmt = login_db.prepare(LoginStatements::SEL_RBAC_DEFAULT_PERMISSIONS);
    defaults_stmt.set_i32(0, i32::from(realm_id));

    let (Ok(mut perms_res), Ok(mut links_res), Ok(mut defaults_res)) = (
        login_db.query(&perms_stmt).await,
        login_db.query(&links_stmt).await,
        login_db.query(&defaults_stmt).await,
    ) else {
        tracing::warn!(
            realm_id,
            "Failed to load RBAC catalog tables from auth DB; retaining built-in WotLK RBAC defaults"
        );
        RBAC_CATALOG_FETCHED_LIKE_CPP.store(false, Ordering::Release);
        return None;
    };

    let mut permissions = Vec::new();
    if !perms_res.is_empty() {
        loop {
            let id: u32 = perms_res.read(0);
            let name: String = perms_res.try_read(1).unwrap_or_default();
            permissions.push((id, name));
            if !perms_res.next_row() {
                break;
            }
        }
    }

    let mut linked = Vec::new();
    if !links_res.is_empty() {
        loop {
            let id: u32 = links_res.read(0);
            let linked_id: u32 = links_res.read(1);
            linked.push((id, linked_id));
            if !links_res.next_row() {
                break;
            }
        }
    }

    let mut defaults = Vec::new();
    if !defaults_res.is_empty() {
        loop {
            let sec_id: u8 = defaults_res.read(0);
            let perm_id: u32 = defaults_res.read(1);
            defaults.push((sec_id, perm_id));
            if !defaults_res.next_row() {
                break;
            }
        }
    }

    if permissions.is_empty() || defaults.is_empty() {
        tracing::warn!(
            realm_id,
            permissions = permissions.len(),
            defaults = defaults.len(),
            "Auth DB RBAC catalog is empty; retaining built-in WotLK RBAC defaults"
        );
        return None;
    }

    Some(RbacCatalogDbRowsLikeCpp {
        permissions,
        linked,
        defaults,
    })
}

/// Load all explicit `auth.rbac_account_permissions` rows for `(account_id, realm_id)`
/// in C++ SQL precedence order (`ORDER BY permissionId, realmId`).
pub async fn load_rbac_account_permissions_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
    realm_id: u16,
) -> Vec<(u32, bool)> {
    let mut rbac_stmt = login_db.prepare(LoginStatements::SEL_RBAC_ACCOUNT_PERMISSIONS);
    rbac_stmt.set_u32(0, account_id);
    rbac_stmt.set_i32(1, i32::from(realm_id));
    match login_db.query(&rbac_stmt).await {
        Ok(mut result) => {
            let mut permissions = Vec::new();
            if !result.is_empty() {
                loop {
                    let permission_id: u32 = result.read(0);
                    let granted: bool = result.read(1);
                    permissions.push((permission_id, granted));
                    if !result.next_row() {
                        break;
                    }
                }
            }
            permissions
        }
        Err(e) => {
            tracing::error!(
                "DB error loading RBAC permissions for account {account_id}, realm {realm_id}: {e}; using default security only"
            );
            Vec::new()
        }
    }
}

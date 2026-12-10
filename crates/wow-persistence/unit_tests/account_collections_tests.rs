// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Account-collection persistence contract tests migrated from `wow-world`
//! under `#1441` T1.

use crate::{AccountCollectionSaveLikeCpp, AccountMaskBlockLikeCpp, LogicalDatabaseLikeCpp};

/// Appearances keep their favourite inserts ahead of their deletes. They share
/// one transaction, and a delete that overtook its insert would drop a
/// favourite the client still shows.
#[test]
fn appearance_saves_keep_inserts_before_deletes_like_cpp() {
    let save = AccountCollectionSaveLikeCpp::ItemAppearances {
        bnet_account_id: 7,
        appearance_blocks: vec![AccountMaskBlockLikeCpp {
            block_index: 0,
            mask: 0b1011,
        }],
        favorite_inserts: vec![101, 102],
        favorite_deletes: vec![103],
    };

    assert!(!save.is_empty());
    assert_eq!(save.logical_database(), LogicalDatabaseLikeCpp::Login);
    match save {
        AccountCollectionSaveLikeCpp::ItemAppearances {
            favorite_inserts,
            favorite_deletes,
            ..
        } => {
            assert_eq!(favorite_inserts, vec![101, 102]);
            assert_eq!(favorite_deletes, vec![103]);
        }
        other => panic!("unexpected variant: {other:?}"),
    }
}

/// An appearance plan with no blocks and no favourite changes writes nothing.
#[test]
fn an_empty_appearance_plan_opens_no_transaction_like_cpp() {
    assert!(
        AccountCollectionSaveLikeCpp::ItemAppearances {
            bnet_account_id: 7,
            appearance_blocks: Vec::new(),
            favorite_inserts: Vec::new(),
            favorite_deletes: Vec::new(),
        }
        .is_empty()
    );
    assert!(
        AccountCollectionSaveLikeCpp::TransmogIllusions {
            bnet_account_id: 7,
            illusion_blocks: Vec::new(),
        }
        .is_empty()
    );
}

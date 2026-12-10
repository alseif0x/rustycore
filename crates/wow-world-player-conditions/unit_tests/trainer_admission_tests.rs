//! Session-free trainer condition admission proof test moved from `wow-world`
//! (`handlers/trainer/tests/admission.rs`) under #1441 T1.

use crate::{TrainerAdmissionProofLikeCpp, trainer_condition_admission_proof_like_cpp};

#[test]
fn trainer_condition_supported_or_success_outweighs_irrelevant_uncertainty_like_cpp() {
    assert_eq!(
        trainer_condition_admission_proof_like_cpp(true, true),
        TrainerAdmissionProofLikeCpp::Proven(true)
    );
    assert_eq!(
        trainer_condition_admission_proof_like_cpp(false, true),
        TrainerAdmissionProofLikeCpp::Indeterminate
    );
    assert_eq!(
        trainer_condition_admission_proof_like_cpp(false, false),
        TrainerAdmissionProofLikeCpp::Proven(false)
    );
}

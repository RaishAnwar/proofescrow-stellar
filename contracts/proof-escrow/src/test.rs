#![cfg(test)]

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token, vec, Env,
};

struct Setup {
    env: Env,
    client_addr: Address,
    freelancer: Address,
    arbiter: Address,
    token_addr: Address,
    contract: ProofEscrowClient<'static>,
}

fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.timestamp = 1_000_000);
    let client_addr = Address::generate(&env);
    let freelancer = Address::generate(&env);
    let arbiter = Address::generate(&env);
    let token_admin = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(token_admin.clone());
    let token_addr = token.address();
    token::StellarAssetClient::new(&env, &token_addr).mint(&client_addr, &10_000_000_000);
    let contract_id = env.register(ProofEscrow, ());
    // SAFETY of lifetime: test env lives in Setup; client borrows it via
    // the SDK's internal Rc, the 'static transmute pattern used in
    // soroban examples for struct-held clients.
    let contract: ProofEscrowClient<'static> =
        unsafe { core::mem::transmute(ProofEscrowClient::new(&env, &contract_id)) };
    Setup {
        env,
        client_addr,
        freelancer,
        arbiter,
        token_addr,
        contract,
    }
}

impl Setup {
    fn balance(&self, who: &Address) -> i128 {
        token::Client::new(&self.env, &self.token_addr).balance(who)
    }
    /// Agreement: milestones 100 + 50 (base units x1e7 style amounts kept
    /// small: 1_000_000 + 500_000), min_rows 1000, target 500_000, 1-day window.
    fn create(&self) -> u64 {
        self.contract.create_agreement(
            &self.client_addr,
            &self.freelancer,
            &self.arbiter,
            &self.token_addr,
            &vec![&self.env, 1_000_000i128, 500_000],
            &1000u32,
            &500_000i128,
            &86_400u64,
        )
    }
    fn create_funded(&self) -> u64 {
        let id = self.create();
        self.contract.fund(&id, &self.client_addr);
        id
    }
    /// Perfect proof: score 10_000.
    fn proof_perfect(&self, id: u64, m: u32) -> u32 {
        self.contract.submit_proof(
            &id,
            &m,
            &BytesN::from_array(&self.env, &[7u8; 32]),
            &self.freelancer,
            &1000u32,
            &12u32,
            &50u32,
            &50u32,
            &500_000i128,
        )
    }
    /// Half proof: rows 500/1000 (1750) + checks 25/50 (1750) + faults
    /// 3 of target 5 (600) + recon 250k/500k (1000) = 5100 bps.
    fn proof_half(&self, id: u64, m: u32) -> u32 {
        self.contract.submit_proof(
            &id,
            &m,
            &BytesN::from_array(&self.env, &[9u8; 32]),
            &self.freelancer,
            &500u32,
            &3u32,
            &25u32,
            &50u32,
            &250_000i128,
        )
    }
}

#[test]
fn full_lifecycle_perfect_score_pays_full() {
    let s = setup();
    let id = s.create_funded();
    assert_eq!(s.proof_perfect(id, 0), 10_000);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    let paid = s.contract.release(&id, &0);
    assert_eq!(paid, 1_000_000);
    assert_eq!(s.balance(&s.freelancer), 1_000_000);
    let m = s.contract.get_milestone(&id, &0);
    assert_eq!(m.status, MilestoneStatus::Released);
    assert_eq!(m.refunded_to_client, 0);
}

#[test]
fn half_score_pays_proportional_and_refunds_rest() {
    let s = setup();
    let id = s.create_funded();
    let before = s.balance(&s.client_addr);
    assert_eq!(s.proof_half(id, 0), 5_100);
    s.contract.countersign(&id, &0, &s.client_addr, &4);
    let paid = s.contract.release(&id, &0);
    assert_eq!(paid, 510_000);
    assert_eq!(s.balance(&s.freelancer), 510_000);
    assert_eq!(s.balance(&s.client_addr), before + 490_000);
}

#[test]
fn multi_milestone_completes_agreement() {
    let s = setup();
    let id = s.create_funded();
    for m in 0..2 {
        s.proof_perfect(id, m);
        s.contract.countersign(&id, &m, &s.client_addr, &5);
        s.contract.release(&id, &m);
    }
    let ag = s.contract.get_agreement(&id);
    assert_eq!(ag.status, AgreementStatus::Completed);
    assert_eq!(s.balance(&s.freelancer), 1_500_000);
}

#[test]
fn score_formula_hand_recomputable() {
    let s = setup();
    // 3500*800/1000=2800, 3500*40/50=2800, faults 8/8 target=1000,
    // 2000*400k/500k=1600 -> 8200
    assert_eq!(
        s.contract
            .compute_score(&800, &1000, &8, &40, &50, &400_000, &500_000),
        8_200
    );
    // over-target caps at 10_000
    assert_eq!(
        s.contract
            .compute_score(&5000, &1000, &60, &50, &50, &999_999, &500_000),
        10_000
    );
}

#[test]
fn self_approval_create_rejected() {
    let s = setup();
    let r = s.contract.try_create_agreement(
        &s.client_addr,
        &s.client_addr,
        &s.arbiter,
        &s.token_addr,
        &vec![&s.env, 100i128],
        &10u32,
        &0i128,
        &86_400u64,
    );
    assert_eq!(r, Err(Ok(Error::SameParty)));
}

#[test]
fn arbiter_conflict_rejected() {
    let s = setup();
    let r = s.contract.try_create_agreement(
        &s.client_addr,
        &s.freelancer,
        &s.client_addr,
        &s.token_addr,
        &vec![&s.env, 100i128],
        &10u32,
        &0i128,
        &86_400u64,
    );
    assert_eq!(r, Err(Ok(Error::ArbiterConflict)));
}

#[test]
fn zero_and_empty_milestones_rejected() {
    let s = setup();
    let r = s.contract.try_create_agreement(
        &s.client_addr,
        &s.freelancer,
        &s.arbiter,
        &s.token_addr,
        &vec![&s.env, 0i128],
        &10u32,
        &0i128,
        &86_400u64,
    );
    assert_eq!(r, Err(Ok(Error::ZeroAmount)));
    let r2 = s.contract.try_create_agreement(
        &s.client_addr,
        &s.freelancer,
        &s.arbiter,
        &s.token_addr,
        &vec![&s.env],
        &10u32,
        &0i128,
        &86_400u64,
    );
    assert_eq!(r2, Err(Ok(Error::NoMilestones)));
}

#[test]
fn bad_window_and_targets_rejected() {
    let s = setup();
    let r = s.contract.try_create_agreement(
        &s.client_addr,
        &s.freelancer,
        &s.arbiter,
        &s.token_addr,
        &vec![&s.env, 100i128],
        &10u32,
        &0i128,
        &10u64,
    );
    assert_eq!(r, Err(Ok(Error::BadWindow)));
    let r2 = s.contract.try_create_agreement(
        &s.client_addr,
        &s.freelancer,
        &s.arbiter,
        &s.token_addr,
        &vec![&s.env, 100i128],
        &0u32,
        &0i128,
        &86_400u64,
    );
    assert_eq!(r2, Err(Ok(Error::BadTargets)));
}

#[test]
fn double_fund_rejected() {
    let s = setup();
    let id = s.create_funded();
    let r = s.contract.try_fund(&id, &s.client_addr);
    assert_eq!(r, Err(Ok(Error::BadState)));
}

#[test]
fn fund_by_wrong_client_rejected() {
    let s = setup();
    let id = s.create();
    let stranger = Address::generate(&s.env);
    let r = s.contract.try_fund(&id, &stranger);
    assert_eq!(r, Err(Ok(Error::Unauthorized)));
}

#[test]
fn proof_before_fund_rejected() {
    let s = setup();
    let id = s.create();
    let r = s.contract.try_submit_proof(
        &id,
        &0,
        &BytesN::from_array(&s.env, &[1u8; 32]),
        &s.freelancer,
        &1000u32,
        &0u32,
        &50u32,
        &50u32,
        &500_000i128,
    );
    assert_eq!(r, Err(Ok(Error::BadState)));
}

#[test]
fn proof_by_wrong_freelancer_rejected() {
    let s = setup();
    let id = s.create_funded();
    let stranger = Address::generate(&s.env);
    let r = s.contract.try_submit_proof(
        &id,
        &0,
        &BytesN::from_array(&s.env, &[1u8; 32]),
        &stranger,
        &1000u32,
        &0u32,
        &50u32,
        &50u32,
        &500_000i128,
    );
    assert_eq!(r, Err(Ok(Error::Unauthorized)));
}

#[test]
fn bad_metrics_rejected() {
    let s = setup();
    let id = s.create_funded();
    // faults > rows
    let r = s.contract.try_submit_proof(
        &id,
        &0,
        &BytesN::from_array(&s.env, &[1u8; 32]),
        &s.freelancer,
        &100u32,
        &101u32,
        &50u32,
        &50u32,
        &0i128,
    );
    assert_eq!(r, Err(Ok(Error::BadMetrics)));
    // checks_passed > checks_total
    let r2 = s.contract.try_submit_proof(
        &id,
        &0,
        &BytesN::from_array(&s.env, &[1u8; 32]),
        &s.freelancer,
        &100u32,
        &1u32,
        &51u32,
        &50u32,
        &0i128,
    );
    assert_eq!(r2, Err(Ok(Error::BadMetrics)));
}

#[test]
fn resubmit_proof_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    let r = s.contract.try_submit_proof(
        &id,
        &0,
        &BytesN::from_array(&s.env, &[2u8; 32]),
        &s.freelancer,
        &1000u32,
        &0u32,
        &50u32,
        &50u32,
        &500_000i128,
    );
    assert_eq!(r, Err(Ok(Error::BadState)));
}

#[test]
fn release_before_countersign_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    let r = s.contract.try_release(&id, &0);
    assert_eq!(r, Err(Ok(Error::BadState)));
}

#[test]
fn double_release_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    s.contract.release(&id, &0);
    let r = s.contract.try_release(&id, &0);
    assert_eq!(r, Err(Ok(Error::BadState)));
    assert_eq!(s.balance(&s.freelancer), 1_000_000);
}

#[test]
fn countersign_wrong_client_and_bad_rating() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    let stranger = Address::generate(&s.env);
    assert_eq!(
        s.contract.try_countersign(&id, &0, &stranger, &5),
        Err(Ok(Error::Unauthorized))
    );
    assert_eq!(
        s.contract.try_countersign(&id, &0, &s.client_addr, &6),
        Err(Ok(Error::BadRating))
    );
    assert_eq!(
        s.contract.try_countersign(&id, &0, &s.client_addr, &0),
        Err(Ok(Error::BadRating))
    );
}

#[test]
fn dispute_freezes_and_arbiter_refunds() {
    let s = setup();
    let id = s.create_funded();
    let before = s.balance(&s.client_addr);
    s.proof_half(id, 0);
    s.contract.dispute(&id, &0, &s.client_addr);
    // release blocked while disputed
    assert_eq!(s.contract.try_release(&id, &0), Err(Ok(Error::BadState)));
    let paid = s.contract.resolve(&id, &0, &s.arbiter, &false);
    assert_eq!(paid, 0);
    assert_eq!(s.balance(&s.client_addr), before + 1_000_000);
    let rep = s.contract.reputation(&s.freelancer);
    assert_eq!(rep.dispute_count, 1);
    assert_eq!(rep.points, 0);
}

#[test]
fn arbiter_resolve_to_freelancer_proportional() {
    let s = setup();
    let id = s.create_funded();
    s.proof_half(id, 0);
    s.contract.dispute(&id, &0, &s.client_addr);
    let paid = s.contract.resolve(&id, &0, &s.arbiter, &true);
    assert_eq!(paid, 510_000);
    assert_eq!(s.balance(&s.freelancer), 510_000);
}

#[test]
fn resolve_by_non_arbiter_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    s.contract.dispute(&id, &0, &s.client_addr);
    assert_eq!(
        s.contract.try_resolve(&id, &0, &s.client_addr, &true),
        Err(Ok(Error::Unauthorized))
    );
}

#[test]
fn dispute_after_release_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    s.contract.release(&id, &0);
    assert_eq!(
        s.contract.try_dispute(&id, &0, &s.client_addr),
        Err(Ok(Error::BadState))
    );
}

#[test]
fn claim_before_window_rejected_then_auto_release() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    assert_eq!(
        s.contract.try_claim_expired(&id, &0, &s.freelancer),
        Err(Ok(Error::WindowOpen))
    );
    s.env.ledger().with_mut(|l| l.timestamp += 86_401);
    let paid = s.contract.claim_expired(&id, &0, &s.freelancer);
    assert_eq!(paid, 1_000_000);
    let m = s.contract.get_milestone(&id, &0);
    assert!(m.auto_released);
    // reduced reputation: 4 + 10000/2000 = 9, no unique-client bonus
    let rep = s.contract.reputation(&s.freelancer);
    assert_eq!(rep.points, 9);
    assert_eq!(rep.unique_clients, 0);
    assert_eq!(rep.auto_released_count, 1);
}

#[test]
fn dispute_after_window_rejected() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    s.env.ledger().with_mut(|l| l.timestamp += 86_401);
    assert_eq!(
        s.contract.try_dispute(&id, &0, &s.client_addr),
        Err(Ok(Error::WindowClosed))
    );
}

#[test]
fn reputation_countersigned_with_unique_client_bonus_once() {
    let s = setup();
    let id = s.create_funded();
    // milestone 0: 10 + 5*2 + 10000/1000 + 5 unique = 35
    s.proof_perfect(id, 0);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    s.contract.release(&id, &0);
    // milestone 1 same client: 10 + 4*2 + 10 = 28, no second bonus
    s.proof_perfect(id, 1);
    s.contract.countersign(&id, &1, &s.client_addr, &4);
    s.contract.release(&id, &1);
    let rep = s.contract.reputation(&s.freelancer);
    assert_eq!(rep.points, 63);
    assert_eq!(rep.unique_clients, 1);
    assert_eq!(rep.released_count, 2);
    assert_eq!(rep.total_earned, 1_500_000);
}

#[test]
fn verify_receipt_agent_pays_micro_fee() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    s.contract.release(&id, &0);
    let agent = Address::generate(&s.env);
    token::StellarAssetClient::new(&s.env, &s.token_addr).mint(&agent, &1_000_000);
    let view = s.contract.verify_receipt(&id, &0, &agent, &100_000);
    assert_eq!(view.score_bps, 10_000);
    assert_eq!(view.paid_to_freelancer, 1_000_000);
    assert_eq!(view.reputation_points, 35);
    // fee went to the freelancer
    assert_eq!(s.balance(&s.freelancer), 1_100_000);
    assert_eq!(s.balance(&agent), 900_000);
}

#[test]
fn verify_receipt_fee_bounds_and_pending_rejected() {
    let s = setup();
    let id = s.create_funded();
    let agent = Address::generate(&s.env);
    token::StellarAssetClient::new(&s.env, &s.token_addr).mint(&agent, &10_000_000);
    // pending milestone has no receipt
    assert_eq!(
        s.contract.try_verify_receipt(&id, &0, &agent, &100),
        Err(Ok(Error::BadState))
    );
    s.proof_perfect(id, 0);
    assert_eq!(
        s.contract.try_verify_receipt(&id, &0, &agent, &0),
        Err(Ok(Error::BadFee))
    );
    assert_eq!(
        s.contract.try_verify_receipt(&id, &0, &agent, &1_000_001),
        Err(Ok(Error::BadFee))
    );
}

#[test]
fn cancel_only_before_funding() {
    let s = setup();
    let id = s.create();
    s.contract.cancel(&id, &s.client_addr);
    assert_eq!(
        s.contract.get_agreement(&id).status,
        AgreementStatus::Cancelled
    );
    let id2 = s.create_funded();
    assert_eq!(
        s.contract.try_cancel(&id2, &s.client_addr),
        Err(Ok(Error::BadState))
    );
}

#[test]
fn unknown_agreement_rejected() {
    let s = setup();
    assert_eq!(s.contract.try_get_agreement(&999), Err(Ok(Error::NotFound)));
    assert_eq!(s.contract.agreement_count(), 0);
}

#[test]
fn countersign_after_window_rejected_then_claim_expired_works() {
    let s = setup();
    let id = s.create_funded();
    s.proof_perfect(id, 0);
    // exactly at window end: countersign still allowed on milestone 1 path
    s.env.ledger().with_mut(|l| l.timestamp += 86_400);
    s.contract.countersign(&id, &0, &s.client_addr, &5);
    s.contract.release(&id, &0);
    // milestone 1: proof, then window passes -> late countersign rejected,
    // freelancer claim_expired governs instead
    s.proof_perfect(id, 1);
    s.env.ledger().with_mut(|l| l.timestamp += 86_401);
    assert_eq!(
        s.contract.try_countersign(&id, &1, &s.client_addr, &5),
        Err(Ok(Error::WindowClosed))
    );
    let paid = s.contract.claim_expired(&id, &1, &s.freelancer);
    assert_eq!(paid, 500_000);
    let rep = s.contract.reputation(&s.freelancer);
    assert_eq!(rep.auto_released_count, 1);
}

#[test]
fn dispute_won_earns_reduced_reputation_no_unique_bonus() {
    let s = setup();
    let id = s.create_funded();
    s.proof_half(id, 0); // score 5100
    s.contract.dispute(&id, &0, &s.client_addr);
    let paid = s.contract.resolve(&id, &0, &s.arbiter, &true);
    assert_eq!(paid, 510_000);
    let rep = s.contract.reputation(&s.freelancer);
    // 2 + 5100/2000 = 4, far below countersigned weight (10+0+5+5=20)
    assert_eq!(rep.points, 4);
    assert_eq!(rep.unique_clients, 0);
    assert_eq!(rep.dispute_count, 1);
    assert_eq!(rep.released_count, 1);
    assert_eq!(rep.total_earned, 510_000);
}

#[test]
fn faults_found_moves_score_capped_at_1000() {
    let s = setup();
    // identical metrics, only faults differ: 0 faults vs >=1% of rows
    let no_faults = s
        .contract
        .compute_score(&1000, &1000, &0, &50, &50, &500_000, &500_000);
    let with_faults = s
        .contract
        .compute_score(&1000, &1000, &10, &50, &50, &500_000, &500_000);
    assert_eq!(no_faults, 9_000);
    assert_eq!(with_faults, 10_000);
    // reporting far more faults cannot exceed the 1000 cap
    let many_faults = s
        .contract
        .compute_score(&1000, &1000, &900, &50, &50, &500_000, &500_000);
    assert_eq!(many_faults, 10_000);
    // partial fault reporting scales: 5 of target 10 -> 500
    let half_faults = s
        .contract
        .compute_score(&1000, &1000, &5, &50, &50, &500_000, &500_000);
    assert_eq!(half_faults, 9_500);
}

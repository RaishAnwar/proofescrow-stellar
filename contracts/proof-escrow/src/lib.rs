#![no_std]
// Contract entry points take flat arguments by design (Soroban ABI);
// events use the classic publish API, still supported in SDK 30.
#![allow(clippy::too_many_arguments, deprecated)]
//! ProofEscrow — quantitative proof-of-work receipts gating proportional
//! stablecoin milestone release on Stellar/Soroban.
//!
//! The product is the receipt, not the escrow. A freelancer submits a
//! proof receipt carrying measurable QA metrics (rows checked, faults
//! found, checks passed/total, reconciled total, artifact hash). The
//! contract scores it deterministically in basis points; the client
//! countersigns (or disputes inside the window); release pays
//! `milestone * score_bps / 10_000` to the freelancer and refunds the
//! remainder to the client in the same call. Silence past the dispute
//! window auto-releases at the same proportional amount but earns
//! reduced reputation. Anyone — including an agent — can pay a capped
//! micro-fee to verify a receipt on-chain (`verify_receipt`); the free
//! read path (`get_milestone`) stays open for judges.
//!
//! Score formula (published, hand-recomputable):
//!   completeness   = 3500 * min(rows_checked, min_rows) / min_rows
//!   quality        = 3500 * checks_passed / checks_total
//!   fault_reporting = 1000 * min(faults_found, rows_checked/100)
//!                     / max(1, rows_checked/100)
//!                     (reporting faults at >=1% of rows checked earns the
//!                     full component; capped so inventing faults can gain
//!                     at most 10% and the client can still dispute)
//!   reconciliation = 2000 * min(reconciled_total, target) / target
//!                    (2000 if target == 0: the client set no
//!                    reconciliation target, so the component is waived)
//!   score_bps = completeness + quality + fault_reporting
//!               + reconciliation                          (0..=10_000)
//!
//! Reputation points per released milestone (capped, anti-farming):
//!   countersigned: 10 + rating*2 + score_bps/1000        (max 30)
//!                  + 5 first time this client pays this freelancer
//!   auto-release :  4 + score_bps/2000                   (max 9, no bonus)
//!   dispute won  :  2 + score_bps/2000                   (max 7, no bonus;
//!                  the dispute itself is counted permanently, so a
//!                  disputed win never earns countersigned weight)
//!   dispute lost :  0 points, dispute count permanent

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, Address, BytesN, Env,
    Vec,
};

const MAX_MILESTONES: u32 = 10;
const MIN_WINDOW_SECS: u64 = 60;
const MAX_WINDOW_SECS: u64 = 30 * 24 * 3600;
/// Cap on the agent verification micro-fee, in token base units.
/// For a 7-decimal stablecoin this is 0.1 token — a micro-fee, not rent.
const MAX_VERIFY_FEE: i128 = 1_000_000;
const TTL_THRESHOLD: u32 = 100_000;
const TTL_EXTEND: u32 = 500_000;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    SameParty = 1,
    ArbiterConflict = 2,
    NoMilestones = 3,
    TooManyMilestones = 4,
    ZeroAmount = 5,
    BadWindow = 6,
    BadTargets = 7,
    NotFound = 8,
    BadState = 9,
    Unauthorized = 10,
    BadRating = 11,
    BadMetrics = 12,
    WindowOpen = 13,
    WindowClosed = 14,
    BadFee = 15,
    Overflow = 16,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgreementStatus {
    Created,
    Funded,
    Completed,
    Cancelled,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MilestoneStatus {
    Pending,
    ProofSubmitted,
    Countersigned,
    Disputed,
    Released,
    Refunded,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct Agreement {
    pub client: Address,
    pub freelancer: Address,
    pub arbiter: Address,
    pub token: Address,
    pub total: i128,
    pub milestone_count: u32,
    pub settled_count: u32,
    pub min_rows: u32,
    pub target_reconciled: i128,
    pub dispute_window_secs: u64,
    pub status: AgreementStatus,
    pub created_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct Milestone {
    pub amount: i128,
    pub status: MilestoneStatus,
    pub artifact_hash: BytesN<32>,
    pub rows_checked: u32,
    pub faults_found: u32,
    pub checks_passed: u32,
    pub checks_total: u32,
    pub reconciled_total: i128,
    pub score_bps: u32,
    pub rating: u32,
    pub submitted_at: u64,
    pub paid_to_freelancer: i128,
    pub refunded_to_client: i128,
    pub auto_released: bool,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct Reputation {
    pub points: u32,
    pub released_count: u32,
    pub auto_released_count: u32,
    pub dispute_count: u32,
    pub unique_clients: u32,
    pub total_earned: i128,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiptView {
    pub agreement_id: u64,
    pub milestone: u32,
    pub freelancer: Address,
    pub client: Address,
    pub status: MilestoneStatus,
    pub artifact_hash: BytesN<32>,
    pub rows_checked: u32,
    pub faults_found: u32,
    pub checks_passed: u32,
    pub checks_total: u32,
    pub reconciled_total: i128,
    pub score_bps: u32,
    pub rating: u32,
    pub paid_to_freelancer: i128,
    pub refunded_to_client: i128,
    pub auto_released: bool,
    pub reputation_points: u32,
}

/// How a milestone reached release; decides reputation weight.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RepKind {
    Countersigned,
    AutoRelease,
    DisputeWon,
}

#[contracttype]
enum DataKey {
    NextId,
    Agreement(u64),
    Milestone(u64, u32),
    Reputation(Address),
    SeenClient(Address, Address), // (freelancer, client)
}

#[contract]
pub struct ProofEscrow;

#[contractimpl]
impl ProofEscrow {
    /// Create an agreement. Caller is the client; funding is separate so
    /// terms are visible on-chain before money moves.
    #[allow(clippy::too_many_arguments)]
    pub fn create_agreement(
        env: Env,
        client: Address,
        freelancer: Address,
        arbiter: Address,
        token: Address,
        milestone_amounts: Vec<i128>,
        min_rows: u32,
        target_reconciled: i128,
        dispute_window_secs: u64,
    ) -> Result<u64, Error> {
        client.require_auth();
        if client == freelancer {
            return Err(Error::SameParty);
        }
        if arbiter == client || arbiter == freelancer {
            return Err(Error::ArbiterConflict);
        }
        let count = milestone_amounts.len();
        if count == 0 {
            return Err(Error::NoMilestones);
        }
        if count > MAX_MILESTONES {
            return Err(Error::TooManyMilestones);
        }
        if !(MIN_WINDOW_SECS..=MAX_WINDOW_SECS).contains(&dispute_window_secs) {
            return Err(Error::BadWindow);
        }
        if min_rows == 0 || target_reconciled < 0 {
            return Err(Error::BadTargets);
        }
        let mut total: i128 = 0;
        for amt in milestone_amounts.iter() {
            if amt <= 0 {
                return Err(Error::ZeroAmount);
            }
            total = total.checked_add(amt).ok_or(Error::Overflow)?;
        }

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextId)
            .unwrap_or(0u64);
        env.storage().instance().set(&DataKey::NextId, &(id + 1));

        let agreement = Agreement {
            client,
            freelancer,
            arbiter,
            token,
            total,
            milestone_count: count,
            settled_count: 0,
            min_rows,
            target_reconciled,
            dispute_window_secs,
            status: AgreementStatus::Created,
            created_at: env.ledger().timestamp(),
        };
        Self::save_agreement(&env, id, &agreement);
        for (i, amt) in milestone_amounts.iter().enumerate() {
            let m = Milestone {
                amount: amt,
                status: MilestoneStatus::Pending,
                artifact_hash: BytesN::from_array(&env, &[0u8; 32]),
                rows_checked: 0,
                faults_found: 0,
                checks_passed: 0,
                checks_total: 0,
                reconciled_total: 0,
                score_bps: 0,
                rating: 0,
                submitted_at: 0,
                paid_to_freelancer: 0,
                refunded_to_client: 0,
                auto_released: false,
            };
            Self::save_milestone(&env, id, i as u32, &m);
        }
        env.events().publish((symbol_short!("created"), id), total);
        Ok(id)
    }

    /// Client funds the full agreement total into the contract, once.
    pub fn fund(env: Env, id: u64, client: Address) -> Result<(), Error> {
        let mut ag = Self::load_agreement(&env, id)?;
        client.require_auth();
        if client != ag.client {
            return Err(Error::Unauthorized);
        }
        if ag.status != AgreementStatus::Created {
            return Err(Error::BadState);
        }
        let token_client = token::Client::new(&env, &ag.token);
        token_client.transfer(&ag.client, env.current_contract_address(), &ag.total);
        ag.status = AgreementStatus::Funded;
        Self::save_agreement(&env, id, &ag);
        env.events()
            .publish((symbol_short!("funded"), id), ag.total);
        Ok(())
    }

    /// Client cancels before funding. Funded agreements cannot be
    /// unilaterally cancelled — milestones settle or dispute instead.
    pub fn cancel(env: Env, id: u64, client: Address) -> Result<(), Error> {
        let mut ag = Self::load_agreement(&env, id)?;
        client.require_auth();
        if client != ag.client {
            return Err(Error::Unauthorized);
        }
        if ag.status != AgreementStatus::Created {
            return Err(Error::BadState);
        }
        ag.status = AgreementStatus::Cancelled;
        Self::save_agreement(&env, id, &ag);
        env.events().publish((symbol_short!("cancel"), id), ());
        Ok(())
    }

    /// Freelancer submits the quantitative proof receipt for a milestone.
    /// Score is computed here, deterministically, and frozen on-chain.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_proof(
        env: Env,
        id: u64,
        milestone: u32,
        artifact_hash: BytesN<32>,
        freelancer: Address,
        rows_checked: u32,
        faults_found: u32,
        checks_passed: u32,
        checks_total: u32,
        reconciled_total: i128,
    ) -> Result<u32, Error> {
        let ag = Self::load_agreement(&env, id)?;
        freelancer.require_auth();
        if freelancer != ag.freelancer {
            return Err(Error::Unauthorized);
        }
        if ag.status != AgreementStatus::Funded {
            return Err(Error::BadState);
        }
        if rows_checked == 0
            || faults_found > rows_checked
            || checks_total == 0
            || checks_passed > checks_total
            || reconciled_total < 0
        {
            return Err(Error::BadMetrics);
        }
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::Pending {
            return Err(Error::BadState);
        }
        let score = Self::score_bps(
            rows_checked,
            ag.min_rows,
            faults_found,
            checks_passed,
            checks_total,
            reconciled_total,
            ag.target_reconciled,
        );
        m.status = MilestoneStatus::ProofSubmitted;
        m.artifact_hash = artifact_hash;
        m.rows_checked = rows_checked;
        m.faults_found = faults_found;
        m.checks_passed = checks_passed;
        m.checks_total = checks_total;
        m.reconciled_total = reconciled_total;
        m.score_bps = score;
        m.submitted_at = env.ledger().timestamp();
        Self::save_milestone(&env, id, milestone, &m);
        env.events()
            .publish((symbol_short!("proof"), id, milestone), score);
        Ok(score)
    }

    /// Client countersigns the receipt with a 1–5 rating, inside the
    /// dispute window only. Only the named client can do this;
    /// self-approval is impossible by construction. After the window the
    /// freelancer's claim_expired path governs, so a late countersign
    /// cannot pre-empt auto-release or rewrite the reputation path.
    pub fn countersign(
        env: Env,
        id: u64,
        milestone: u32,
        client: Address,
        rating: u32,
    ) -> Result<(), Error> {
        let ag = Self::load_agreement(&env, id)?;
        client.require_auth();
        if client != ag.client {
            return Err(Error::Unauthorized);
        }
        if !(1..=5).contains(&rating) {
            return Err(Error::BadRating);
        }
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::ProofSubmitted {
            return Err(Error::BadState);
        }
        if env.ledger().timestamp() > m.submitted_at + ag.dispute_window_secs {
            return Err(Error::WindowClosed);
        }
        m.status = MilestoneStatus::Countersigned;
        m.rating = rating;
        Self::save_milestone(&env, id, milestone, &m);
        env.events()
            .publish((symbol_short!("counters"), id, milestone), rating);
        Ok(())
    }

    /// Client disputes inside the window. Funds freeze until the arbiter
    /// resolves. Disputing after release or after the window fails.
    pub fn dispute(env: Env, id: u64, milestone: u32, client: Address) -> Result<(), Error> {
        let ag = Self::load_agreement(&env, id)?;
        client.require_auth();
        if client != ag.client {
            return Err(Error::Unauthorized);
        }
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::ProofSubmitted {
            return Err(Error::BadState);
        }
        if env.ledger().timestamp() > m.submitted_at + ag.dispute_window_secs {
            return Err(Error::WindowClosed);
        }
        m.status = MilestoneStatus::Disputed;
        Self::save_milestone(&env, id, milestone, &m);
        Self::bump_dispute(&env, &ag.freelancer);
        env.events()
            .publish((symbol_short!("dispute"), id, milestone), ());
        Ok(())
    }

    /// Release a countersigned milestone: proportional pay to freelancer,
    /// remainder refunded to client, exactly once. Anyone may call it —
    /// the amounts are already fixed by the receipt score.
    pub fn release(env: Env, id: u64, milestone: u32) -> Result<i128, Error> {
        let mut ag = Self::load_agreement(&env, id)?;
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::Countersigned {
            return Err(Error::BadState);
        }
        let paid = Self::pay_proportional(&env, &ag, &mut m);
        m.status = MilestoneStatus::Released;
        Self::save_milestone(&env, id, milestone, &m);
        Self::award_reputation(&env, &ag, &m, RepKind::Countersigned);
        Self::settle_one(&env, &mut ag, id);
        env.events()
            .publish((symbol_short!("released"), id, milestone), paid);
        Ok(paid)
    }

    /// Silence past the dispute window: freelancer claims the same
    /// proportional amount, at reduced reputation weight.
    pub fn claim_expired(
        env: Env,
        id: u64,
        milestone: u32,
        freelancer: Address,
    ) -> Result<i128, Error> {
        let mut ag = Self::load_agreement(&env, id)?;
        freelancer.require_auth();
        if freelancer != ag.freelancer {
            return Err(Error::Unauthorized);
        }
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::ProofSubmitted {
            return Err(Error::BadState);
        }
        if env.ledger().timestamp() <= m.submitted_at + ag.dispute_window_secs {
            return Err(Error::WindowOpen);
        }
        let paid = Self::pay_proportional(&env, &ag, &mut m);
        m.status = MilestoneStatus::Released;
        m.auto_released = true;
        Self::save_milestone(&env, id, milestone, &m);
        Self::award_reputation(&env, &ag, &m, RepKind::AutoRelease);
        Self::settle_one(&env, &mut ag, id);
        env.events()
            .publish((symbol_short!("auto_rel"), id, milestone), paid);
        Ok(paid)
    }

    /// Arbiter resolves a disputed milestone: proportional release to the
    /// freelancer, or full refund to the client.
    pub fn resolve(
        env: Env,
        id: u64,
        milestone: u32,
        arbiter: Address,
        to_freelancer: bool,
    ) -> Result<i128, Error> {
        let mut ag = Self::load_agreement(&env, id)?;
        arbiter.require_auth();
        if arbiter != ag.arbiter {
            return Err(Error::Unauthorized);
        }
        let mut m = Self::load_milestone(&env, id, milestone)?;
        if m.status != MilestoneStatus::Disputed {
            return Err(Error::BadState);
        }
        let paid = if to_freelancer {
            let p = Self::pay_proportional(&env, &ag, &mut m);
            m.status = MilestoneStatus::Released;
            p
        } else {
            let token_client = token::Client::new(&env, &ag.token);
            token_client.transfer(&env.current_contract_address(), &ag.client, &m.amount);
            m.refunded_to_client = m.amount;
            m.status = MilestoneStatus::Refunded;
            0
        };
        Self::save_milestone(&env, id, milestone, &m);
        if to_freelancer {
            Self::award_reputation(&env, &ag, &m, RepKind::DisputeWon);
        }
        Self::settle_one(&env, &mut ag, id);
        env.events()
            .publish((symbol_short!("resolved"), id, milestone), paid);
        Ok(paid)
    }

    /// Agent-payable verification: payer pays a capped micro-fee (to the
    /// freelancer whose reputation is being checked) and receives the
    /// full receipt view. This is the paid API surface; `get_milestone`
    /// remains the free read path.
    pub fn verify_receipt(
        env: Env,
        id: u64,
        milestone: u32,
        payer: Address,
        fee: i128,
    ) -> Result<ReceiptView, Error> {
        payer.require_auth();
        if fee <= 0 || fee > MAX_VERIFY_FEE {
            return Err(Error::BadFee);
        }
        let ag = Self::load_agreement(&env, id)?;
        let m = Self::load_milestone(&env, id, milestone)?;
        if m.status == MilestoneStatus::Pending {
            return Err(Error::BadState);
        }
        let token_client = token::Client::new(&env, &ag.token);
        token_client.transfer(&payer, &ag.freelancer, &fee);
        env.events()
            .publish((symbol_short!("verified"), id, milestone), fee);
        Ok(Self::receipt_view(&env, id, milestone, &ag, &m))
    }

    // ---- views (free read path) ----

    pub fn get_agreement(env: Env, id: u64) -> Result<Agreement, Error> {
        Self::load_agreement(&env, id)
    }

    pub fn get_milestone(env: Env, id: u64, milestone: u32) -> Result<Milestone, Error> {
        Self::load_milestone(&env, id, milestone)
    }

    pub fn get_receipt(env: Env, id: u64, milestone: u32) -> Result<ReceiptView, Error> {
        let ag = Self::load_agreement(&env, id)?;
        let m = Self::load_milestone(&env, id, milestone)?;
        Ok(Self::receipt_view(&env, id, milestone, &ag, &m))
    }

    pub fn reputation(env: Env, freelancer: Address) -> Reputation {
        env.storage()
            .persistent()
            .get(&DataKey::Reputation(freelancer))
            .unwrap_or(Reputation {
                points: 0,
                released_count: 0,
                auto_released_count: 0,
                dispute_count: 0,
                unique_clients: 0,
                total_earned: 0,
            })
    }

    pub fn agreement_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::NextId)
            .unwrap_or(0u64)
    }

    /// Pure score function, exposed so any judge/agent can recompute a
    /// receipt score off-chain and compare with the stored value.
    pub fn compute_score(
        _env: Env,
        rows_checked: u32,
        min_rows: u32,
        faults_found: u32,
        checks_passed: u32,
        checks_total: u32,
        reconciled_total: i128,
        target_reconciled: i128,
    ) -> u32 {
        Self::score_bps(
            rows_checked,
            min_rows,
            faults_found,
            checks_passed,
            checks_total,
            reconciled_total,
            target_reconciled,
        )
    }

    // ---- internals ----

    fn score_bps(
        rows_checked: u32,
        min_rows: u32,
        faults_found: u32,
        checks_passed: u32,
        checks_total: u32,
        reconciled_total: i128,
        target_reconciled: i128,
    ) -> u32 {
        if min_rows == 0 || checks_total == 0 || rows_checked == 0 {
            return 0;
        }
        let completeness = 3500u64 * rows_checked.min(min_rows) as u64 / min_rows as u64;
        let quality = 3500u64 * checks_passed.min(checks_total) as u64 / checks_total as u64;
        // Fault reporting: full component at faults >= 1% of rows checked.
        // Capped at 1000 bps so it rewards inspection depth without making
        // invented faults profitable beyond 10% (client can still dispute).
        let fault_target = (rows_checked / 100).max(1) as u64;
        let fault_reporting = 1000u64 * (faults_found as u64).min(fault_target) / fault_target;
        let reconciliation: u64 = if target_reconciled <= 0 {
            2000
        } else {
            let capped = reconciled_total.clamp(0, target_reconciled);
            (2000i128 * capped / target_reconciled) as u64
        };
        (completeness + quality + fault_reporting + reconciliation) as u32
    }

    fn pay_proportional(env: &Env, ag: &Agreement, m: &mut Milestone) -> i128 {
        let paid = m.amount * m.score_bps as i128 / 10_000;
        let refund = m.amount - paid;
        let token_client = token::Client::new(env, &ag.token);
        if paid > 0 {
            token_client.transfer(&env.current_contract_address(), &ag.freelancer, &paid);
        }
        if refund > 0 {
            token_client.transfer(&env.current_contract_address(), &ag.client, &refund);
        }
        m.paid_to_freelancer = paid;
        m.refunded_to_client = refund;
        paid
    }

    fn award_reputation(env: &Env, ag: &Agreement, m: &Milestone, kind: RepKind) {
        let mut rep = Self::reputation(env.clone(), ag.freelancer.clone());
        if kind == RepKind::AutoRelease {
            rep.points += 4 + m.score_bps / 2000;
            rep.auto_released_count += 1;
        } else if kind == RepKind::DisputeWon {
            // Arbiter sided with the freelancer, but the client disputed:
            // reduced weight, no rating component (rating is 0), no
            // unique-client bonus. Dispute count was already recorded.
            rep.points += 2 + m.score_bps / 2000;
        } else {
            rep.points += 10 + m.rating * 2 + m.score_bps / 1000;
            let seen_key = DataKey::SeenClient(ag.freelancer.clone(), ag.client.clone());
            if !env.storage().persistent().has(&seen_key) {
                env.storage().persistent().set(&seen_key, &true);
                env.storage()
                    .persistent()
                    .extend_ttl(&seen_key, TTL_THRESHOLD, TTL_EXTEND);
                rep.unique_clients += 1;
                rep.points += 5;
            }
        }
        rep.released_count += 1;
        rep.total_earned += m.paid_to_freelancer;
        let key = DataKey::Reputation(ag.freelancer.clone());
        env.storage().persistent().set(&key, &rep);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }

    fn bump_dispute(env: &Env, freelancer: &Address) {
        let mut rep = Self::reputation(env.clone(), freelancer.clone());
        rep.dispute_count += 1;
        let key = DataKey::Reputation(freelancer.clone());
        env.storage().persistent().set(&key, &rep);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }

    fn settle_one(env: &Env, ag: &mut Agreement, id: u64) {
        ag.settled_count += 1;
        if ag.settled_count >= ag.milestone_count {
            ag.status = AgreementStatus::Completed;
        }
        Self::save_agreement(env, id, ag);
    }

    fn receipt_view(
        env: &Env,
        id: u64,
        milestone: u32,
        ag: &Agreement,
        m: &Milestone,
    ) -> ReceiptView {
        ReceiptView {
            agreement_id: id,
            milestone,
            freelancer: ag.freelancer.clone(),
            client: ag.client.clone(),
            status: m.status.clone(),
            artifact_hash: m.artifact_hash.clone(),
            rows_checked: m.rows_checked,
            faults_found: m.faults_found,
            checks_passed: m.checks_passed,
            checks_total: m.checks_total,
            reconciled_total: m.reconciled_total,
            score_bps: m.score_bps,
            rating: m.rating,
            paid_to_freelancer: m.paid_to_freelancer,
            refunded_to_client: m.refunded_to_client,
            auto_released: m.auto_released,
            reputation_points: Self::reputation(env.clone(), ag.freelancer.clone()).points,
        }
    }

    fn load_agreement(env: &Env, id: u64) -> Result<Agreement, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::Agreement(id))
            .ok_or(Error::NotFound)
    }

    fn load_milestone(env: &Env, id: u64, milestone: u32) -> Result<Milestone, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(id, milestone))
            .ok_or(Error::NotFound)
    }

    fn save_agreement(env: &Env, id: u64, ag: &Agreement) {
        let key = DataKey::Agreement(id);
        env.storage().persistent().set(&key, ag);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }

    fn save_milestone(env: &Env, id: u64, milestone: u32, m: &Milestone) {
        let key = DataKey::Milestone(id, milestone);
        env.storage().persistent().set(&key, m);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }
}

mod test;

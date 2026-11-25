use super::*;
use serde_json::json;

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn cursor_preserves_latest_finalized_state_after_delayed_reads() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let proposal:String=sqlx::query_scalar("WITH offer AS (
            INSERT INTO public.market_offers(owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
            VALUES('seller','Seller','Review','Data','Review',1,'[]',true) RETURNING id
        ), brief AS (
            INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
            VALUES('buyer','Data','Validate','Complete',10,current_date) RETURNING id
        ) INSERT INTO public.market_proposals(client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,
            qualifications,brief_id,brief_revision,title,description,criteria,deadline)
            SELECT 'buyer','seller',offer.id,1,'Review','Seller','[]',brief.id,1,'Data','Validate','Complete',current_date
            FROM offer,brief RETURNING id").fetch_one(&mut *tx).await.unwrap();
    let deployment = "disposable-test";
    sqlx::query("INSERT INTO public.booking_keys(proposal_id,deployment,salt) VALUES($1,$2,$3)")
        .bind(&proposal)
        .bind(deployment)
        .bind([3_u8; 32].as_slice())
        .execute(&mut *tx)
        .await
        .unwrap();
    let read: Option<i64> =
        sqlx::query_scalar("SELECT block_height FROM public.booking_sync WHERE proposal_id=$1")
            .bind(&proposal)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(read, None);
    let pending = json!({"request":{"status":"Pending"},"work":null});
    let closed = json!({"request":{"status":"Confirmed"},"work":{"phase":"Closed"}});
    save_snapshot(&mut tx, &proposal, deployment, 51, "pending", &pending)
        .await
        .unwrap();
    save_snapshot(&mut tx, &proposal, deployment, 52, "accepted", &closed)
        .await
        .unwrap();
    save_snapshot(&mut tx, &proposal, deployment, 51, "pending", &pending)
        .await
        .unwrap();
    save_snapshot(
        &mut tx,
        &proposal,
        deployment,
        52,
        "conflicting-hash",
        &pending,
    )
    .await
    .unwrap();
    let (height,hash,snapshot,finished):(i64,String,Value,bool)=sqlx::query_as("SELECT block_height,block_hash,snapshot,next_read='infinity' FROM public.booking_sync WHERE proposal_id=$1")
        .bind(&proposal).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        (height, hash, snapshot, finished),
        (52, "accepted".into(), closed, true)
    );
    tx.rollback().await.unwrap();
}

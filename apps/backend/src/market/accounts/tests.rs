use super::*;
use crate::market::router;
use serde_json::Value;
use sqlx::PgPool;
use tokio::net::TcpListener;

async fn serve(pool: &PgPool, mode: Mode) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = router(pool.clone(), mode);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn get(url: String) -> (StatusCode, Value) {
    let response = reqwest::get(url).await.unwrap();
    let status = response.status();
    let body = serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
    (status, body)
}

async fn insert_offer(pool: &PgPool, owner: &str, published: bool) -> String {
    sqlx::query_scalar(
        "INSERT INTO public.market_offers(owner_id, owner_name, title, specialty,
        description, hourly_rate_micro_ccd, qualifications, published)
        VALUES($1,$1,'Data review','Data','Review',1000000,'[]',$2) RETURNING id",
    )
    .bind(owner)
    .bind(published)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn rejects_invalid_addresses_and_isolates_local_network_before_querying() {
    let pool = PgPool::connect_lazy("postgresql://localhost/unused").unwrap();
    let local = serve(&pool, Mode::Local).await;
    let testnet = serve(&pool, Mode::ReadOnly).await;
    let address = AccountAddress([3; 32]);
    assert_eq!(
        get(format!("{local}/api/accounts/{address}")).await.0,
        StatusCode::NOT_FOUND
    );
    for input in [
        "local:specialist".to_owned(),
        format!("wallet:testnet:{address}"),
        format!("{address}1"),
    ] {
        assert_eq!(
            get(format!("{testnet}/api/accounts/{input}")).await.0,
            StatusCode::BAD_REQUEST
        );
    }
}

#[tokio::test]
#[ignore = "requires a migrated disposable PostgreSQL database in CSH_TEST_DATABASE_URL"]
async fn account_aliases_show_only_the_same_public_material_in_postgres() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let base = serve(&pool, Mode::Wallet).await;
    let address = AccountAddress(rand::random()).get_alias_unchecked(0);
    let client = AccountAddress(rand::random()).get_alias_unchecked(0);
    let other = AccountAddress(rand::random()).get_alias_unchecked(0);
    let actor = wallet_actor(address);
    let client_id = wallet_actor(client).id;
    let other_id = wallet_actor(other).id;
    let local_lookalike = format!("local:{address}");

    let offer_id = insert_offer(&pool, &actor.id, true).await;
    insert_offer(&pool, &actor.id, false).await;
    insert_offer(&pool, &client_id, false).await;
    insert_offer(&pool, &other_id, true).await;
    insert_offer(&pool, &local_lookalike, true).await;
    sqlx::query("INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
        VALUES($1,'Private client brief','Private details','Private criteria',1000000,CURRENT_DATE)")
        .bind(&client_id).execute(&pool).await.unwrap();
    let digest = "ac".repeat(32);
    sqlx::query("INSERT INTO public.profile_avatars(actor_id,digest,image) VALUES($1,$2,$3)")
        .bind(&actor.id)
        .bind(&digest)
        .bind(vec![1u8])
        .execute(&pool)
        .await
        .unwrap();

    let (status, offer) = get(format!("{base}/api/offers/{offer_id}")).await;
    assert_eq!(status, StatusCode::OK);
    let avatar = format!("/api/avatars/{}/{digest}", actor.id);
    let expected = json!({
        "address": address.to_string(),
        "network": "testnet",
        "avatarUrl": avatar,
        "offers": [offer]
    });
    for address in [address, address.get_alias_unchecked(42)] {
        assert_eq!(
            get(format!("{base}/api/accounts/{address}")).await,
            (StatusCode::OK, expected.clone())
        );
    }
    let read_only = serve(&pool, Mode::ReadOnly).await;
    assert_eq!(
        get(format!("{read_only}/api/accounts/{address}")).await,
        (StatusCode::OK, expected)
    );
    for address in [
        client,
        AccountAddress(rand::random()).get_alias_unchecked(0),
    ] {
        let expected = json!({
            "address":address.to_string(),"network":"testnet","avatarUrl":null,"offers":[]
        });
        assert_eq!(
            get(format!("{base}/api/accounts/{address}")).await,
            (StatusCode::OK, expected)
        );
    }
    sqlx::query("UPDATE public.market_offers SET published=false WHERE id=$1")
        .bind(offer_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        get(format!("{base}/api/accounts/{address}")).await,
        (
            StatusCode::OK,
            json!({
                "address": address.to_string(), "network": "testnet", "avatarUrl": avatar, "offers": []
            })
        )
    );
}

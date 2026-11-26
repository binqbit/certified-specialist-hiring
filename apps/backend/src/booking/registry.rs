//! Account onboarding and discovery through the configured audit and marketplace instances.
use super::*;
use auditor_interface::{AuditorList, AuditorTerms, ListKey, ListRef};
use axum::extract::Query;
use concordium_rust_sdk::{constants::TESTNET_GENESIS_BLOCK_HASH, contract_client::ViewError};
use concordium_std::AccountAddress;
use marketplace::{QualificationClaim, QualificationProfile};
use serde::Deserialize;

pub(super) fn routes() -> Router<Workspace> {
    Router::new()
        .route("/api/registry/account", get(account))
        .route("/api/registry/lists", get(directory))
        .route("/api/registry/lists/inspect", post(inspect_list))
}

async fn wallet(w: &Workspace, headers: &HeaderMap) -> ApiResult<AccountAddress> {
    let actor = identity::require_actor(&w.pool, headers, w.mode).await?;
    terms::account(&actor.id)
}

async fn account(State(w): State<Workspace>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let owner = wallet(&w, &headers).await?;
    let mut snapshot = Snapshot::finalized().await.map_err(unavailable)?;
    let mut audit = snapshot.audit().await.map_err(unavailable)?;
    let (auditor, profile) = tokio::try_join!(
        audit.view::<_, Option<AuditorTerms>, ViewError>(
            "viewAuditor",
            &owner,
            snapshot.head.block
        ),
        snapshot
            .head
            .market
            .view::<_, Option<QualificationProfile>, ViewError>(
                "viewQualifications",
                &owner,
                snapshot.head.block
            )
    )
    .map_err(unavailable)?;
    let auditor = auditor.map(|info| json!({
        "revision":info.revision.to_string(),"active":info.active,"termsHash":hex::encode(info.terms_hash),
        "firstRound":amount(info.fees.first_round),"repeatRound":amount(info.fees.repeat_round),
        "fallback":amount(info.fees.fallback)
    }));
    let profile = profile.map(|p| {
        let claims: Vec<_> = p
            .claims
            .into_iter()
            .map(|claim| match claim {
                QualificationClaim::Web3Id { qualification } => {
                    json!({"kind":"web3Id","policy":hex::encode(qualification)})
                }
                QualificationClaim::External {
                    title,
                    issuer,
                    verification_url,
                } => {
                    json!({"kind":"external","title":title,"issuer":issuer,"url":verification_url})
                }
            })
            .collect();
        json!({"revision":p.revision.to_string(),"claims":claims})
    });
    Ok(Json(json!({
        "genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH),
        "marketplace":{"index":snapshot.head.market.address.index.to_string(),"subindex":snapshot.head.market.address.subindex.to_string()},
        "marketplaceModule":snapshot.module.to_string(),
        "audit":{"index":audit.address.index.to_string(),"subindex":audit.address.subindex.to_string(),"module":snapshot.head.config.auditor_registry_module.to_string()},
        "block":snapshot.head.block.to_string(),"auditor":auditor,"profile":profile
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListQuery {
    publisher: String,
    list_id: String,
}

async fn inspect_list(
    State(w): State<Workspace>,
    headers: HeaderMap,
    Json(input): Json<ListQuery>,
) -> ApiResult<Json<Value>> {
    wallet(&w, &headers).await?;
    let key = ListKey {
        publisher: input
            .publisher
            .parse::<AccountAddress>()
            .map_err(|_| bad("Enter a Concordium publisher address."))?
            .get_alias_unchecked(0),
        id: input
            .list_id
            .parse()
            .map_err(|_| bad("Enter an unsigned list ID."))?,
    };
    let s = Snapshot::finalized().await.map_err(unavailable)?;
    let mut audit = s.audit().await.map_err(unavailable)?;
    let revision = audit
        .view::<_, Option<u64>, ViewError>("viewListRevision", &key, s.head.block)
        .await
        .map_err(unavailable)?;
    let Some(revision) = revision else {
        return Ok(Json(Value::Null));
    };
    let list = audit
        .view::<_, Option<AuditorList>, ViewError>(
            "viewList",
            &ListRef { key, revision },
            s.head.block,
        )
        .await
        .map_err(unavailable)?
        .ok_or_else(|| unavailable("missing audit list revision"))?;
    let publisher = key.publisher.to_string();
    let id = key.id.to_string();
    observe(
        &mut *w.pool.acquire().await.map_err(unavailable)?,
        &s.key,
        &ListRef { key, revision },
        &list,
    )
    .await
    .map_err(unavailable)?;
    Ok(Json(
        json!({"publisher":publisher,"id":id,"revision":revision.to_string(),"name":list.name,
        "members": list.members.iter().map(ToString::to_string).collect::<Vec<_>>() }),
    ))
}

async fn observe(
    db: &mut sqlx::PgConnection,
    deployment: &str,
    reference: &ListRef,
    list: &AuditorList,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO public.auditor_list_directory(deployment,publisher,list_id,revision,name,member_count)
        VALUES($1,$2,$3,$4::text::numeric,$5,$6)
        ON CONFLICT (deployment,publisher,list_id) DO UPDATE
        SET revision=EXCLUDED.revision,name=EXCLUDED.name,member_count=EXCLUDED.member_count
        WHERE auditor_list_directory.revision < EXCLUDED.revision",
    )
    .bind(deployment)
    .bind(reference.key.publisher.to_string())
    .bind(reference.key.id.to_string())
    .bind(reference.revision.to_string())
    .bind(&list.name)
    .bind(list.members.len() as i32)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    after_publisher: Option<String>,
    after_id: Option<String>,
}

async fn directory(
    State(w): State<Workspace>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> ApiResult<Json<Value>> {
    wallet(&w, &headers).await?;
    let (publisher, id) = match (page.after_publisher, page.after_id) {
        (None, None) => (String::new(), String::new()),
        (Some(p), Some(id)) => (
            p.parse::<AccountAddress>()
                .map_err(|_| bad("Invalid list cursor."))?
                .to_string(),
            id.parse::<u64>()
                .map_err(|_| bad("Invalid list cursor."))?
                .to_string(),
        ),
        _ => return Err(bad("Incomplete list cursor.")),
    };
    let deployment = chain::deployment()
        .map_err(unavailable)?
        .ok_or_else(|| unavailable("missing marketplace pin"))?;
    Ok(Json(
        directory_page(
            &mut *w.pool.acquire().await.map_err(unavailable)?,
            &deployment.key(),
            &publisher,
            &id,
        )
        .await
        .map_err(unavailable)?,
    ))
}

async fn directory_page(
    db: &mut sqlx::PgConnection,
    deployment: &str,
    publisher: &str,
    id: &str,
) -> Result<Value, sqlx::Error> {
    let rows: Vec<(String, String, String, String, i32)> = sqlx::query_as(
        "SELECT publisher,list_id,revision::text,name,member_count FROM public.auditor_list_directory
        WHERE deployment=$1 AND (publisher,list_id)>($2,$3) ORDER BY publisher,list_id LIMIT 26",
    )
    .bind(deployment)
    .bind(publisher)
    .bind(id)
    .fetch_all(db)
    .await?;
    let more = rows.len() > 25;
    let lists:Vec<_> = rows.into_iter().take(25).map(|(publisher,id,revision,name,count)| {
        json!({"publisher":publisher, "id":id, "revision":revision, "name":name, "memberCount":count})
    }).collect();
    Ok(json!({"lists":lists,"more":more}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
    async fn published_lists_preserve_latest_revision_and_page_within_deployment() {
        let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        let publisher = AccountAddress([0x33; 32]);
        let list = AuditorList {
            name: "Peer reviewers".into(),
            members: vec![publisher],
        };
        for id in 0..26 {
            let key = ListKey { publisher, id };
            observe(
                &mut tx,
                "directory-test",
                &ListRef {
                    key,
                    revision: u64::MAX,
                },
                &list,
            )
            .await
            .unwrap();
            let old = AuditorList {
                name: "Old".into(),
                members: list.members.clone(),
            };
            observe(
                &mut tx,
                "directory-test",
                &ListRef { key, revision: 1 },
                &old,
            )
            .await
            .unwrap();
        }
        let first = directory_page(&mut tx, "directory-test", "", "")
            .await
            .unwrap();
        let rows = first["lists"].as_array().unwrap();
        assert_eq!(rows.len(), 25);
        assert_eq!(first["more"], true);
        assert!(rows.iter().all(|r| r["name"] == "Peer reviewers"
            && r["revision"].as_str() == Some("18446744073709551615")));
        let last = rows.last().unwrap();
        let next = directory_page(
            &mut tx,
            "directory-test",
            last["publisher"].as_str().unwrap(),
            last["id"].as_str().unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(next["lists"].as_array().unwrap().len(), 1);
        assert_eq!(next["more"], false);
        assert!(!rows.contains(&next["lists"][0]));
        assert_eq!(
            directory_page(&mut tx, "other", "", "").await.unwrap()["lists"],
            json!([])
        );
        tx.rollback().await.unwrap();
    }
}

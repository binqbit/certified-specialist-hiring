use super::*;
use serde::Serialize;
use sqlx::{Postgres, Transaction};

pub(super) struct Mutation<'a> {
    pub tx: Transaction<'a, Postgres>,
    actor_id: String,
    key: String,
    pub previous: Option<Value>,
}

impl<'a> Mutation<'a> {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub async fn begin<T: Serialize>(
        market: &'a Market,
        actor: &Actor,
        headers: &HeaderMap,
        operation: &str,
        payload: &T,
    ) -> Result<Self> {
        Self::begin_with_key(
            &market.pool,
            actor,
            request_key(headers),
            operation,
            payload,
        )
        .await
    }

    pub async fn begin_with_key<T: Serialize>(
        pool: &'a PgPool,
        actor: &Actor,
        key: &str,
        operation: &str,
        payload: &T,
    ) -> Result<Self> {
        if key.is_empty() || key.len() > 128 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(invalid(
                "Supply an Idempotency-Key of 1 to 128 visible ASCII characters.",
            ));
        }
        let encoded = serde_json::to_vec(&(operation, payload))
            .map_err(|_| invalid("Cannot encode request."))?;
        let mut tx = pool.begin().await?;
        // PostgreSQL waits on the key's unique index if the first writer has not committed.
        let inserted = sqlx::query(
            "INSERT INTO public.market_mutations(actor_id,request_key,digest)
            VALUES ($1,$2,sha256($3)) ON CONFLICT DO NOTHING",
        )
        .bind(&actor.id)
        .bind(key)
        .bind(&encoded)
        .execute(&mut *tx)
        .await?;
        let previous = if inserted.rows_affected() == 0 {
            let (matches, response): (bool, Option<Value>) = sqlx::query_as(
                "SELECT digest = sha256($3), response FROM public.market_mutations WHERE actor_id=$1 AND request_key=$2")
                .bind(&actor.id).bind(key).bind(encoded).fetch_one(&mut *tx).await?;
            if !matches {
                return Err(error(
                    StatusCode::CONFLICT,
                    "This request key was already used for different inputs.",
                ));
            }
            Some(response.ok_or_else(|| {
                error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Original response unavailable.",
                )
            })?)
        } else {
            None
        };
        Ok(Self {
            tx,
            actor_id: actor.id.clone(),
            key: key.to_owned(),
            previous,
        })
    }
    pub async fn finish(self, response: Value) -> Reply {
        self.complete(response).await.map(Json)
    }

    pub async fn complete(mut self, response: Value) -> Result<Value> {
        sqlx::query(
            "UPDATE public.market_mutations SET response=$3 WHERE actor_id=$1 AND request_key=$2",
        )
        .bind(&self.actor_id)
        .bind(&self.key)
        .bind(&response)
        .execute(&mut *self.tx)
        .await?;
        self.tx.commit().await?;
        Ok(response)
    }
}

pub(super) fn request_key(headers: &HeaderMap) -> &str {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

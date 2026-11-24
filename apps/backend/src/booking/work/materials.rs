use super::*;
use axum::{
    body::{self, Body},
    extract::Request,
    http::header,
    response::Response,
};
use sha2::{Digest as _, Sha256};

#[derive(sqlx::FromRow)]
pub(super) struct Material {
    pub digest: String,
    pub agreement: String,
    pub kind: String,
    pub uploader: String,
    case_id: Option<String>,
    pub bytes: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

fn allowed(work: &Work, file: &Material) -> bool {
    file.visible(
        work.role,
        work.account,
        work.record.agreement,
        work.record.dispute.as_ref(),
        work.case.as_ref().map(|(case, _)| case),
    )
}

impl Material {
    fn visible(
        &self,
        role: &str,
        account: AccountAddress,
        agreement: Digest,
        dispute: Option<&marketplace::WorkDispute>,
        case: Option<&AuditCase>,
    ) -> bool {
        if matches!(role, "buyer" | "specialist") {
            return true;
        }
        let (Some(dispute), Some(case)) = (dispute, case) else {
            return false;
        };
        if !matches!(role, "panel" | "fallback")
            || self.agreement != hex::encode(agreement)
            || case.subject != agreement
            || case.question != dispute.question
            || case.claimant != dispute.claimant
        {
            return false;
        }
        // Clause, delivery and claimant evidence may be uploaded before a case exists.
        // Responses and private auditor drafts are attached to an already open case.
        if matches!(self.kind.as_str(), "response" | "report")
            && self.case_id.as_deref() != Some(hex::encode(dispute.key.id).as_str())
        {
            return false;
        }
        let referenced = match self.kind.as_str() {
            "clause" => Some(dispute.clause),
            "delivery" => dispute.delivery,
            "evidence" => Some(case.evidence),
            "response" => case.response,
            "report" => return terms::account(&self.uploader).ok() == Some(account),
            _ => None,
        };
        referenced.is_some_and(|digest| self.digest == hex::encode(digest))
    }
}

pub(super) async fn list(pool: &PgPool, proposal: &str, work: &Work) -> ApiResult<Vec<Material>> {
    let items = sqlx::query_as::<_, Material>(
        "SELECT digest,agreement,kind,uploader,bytes,created_at,case_id FROM public.work_materials
        WHERE proposal_id=$1 AND deployment=$2 AND booking_terms=$3 ORDER BY created_at DESC,digest",
    )
    .bind(proposal)
    .bind(&work.snapshot.key)
    .bind(work.request.terms_digest.as_slice())
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    Ok(items.into_iter().filter(|m| allowed(work, m)).collect())
}

pub(super) async fn upload(
    State(w): State<Workspace>,
    Path((proposal, agreement, kind, digest)): Path<(String, String, String, String)>,
    req: Request,
) -> Reply {
    let actor = identity::require_actor(&w.pool, req.headers(), w.mode)
        .await
        .map_err(AccessError::Session)?;
    let work = resolve(&w, &actor, &proposal).await?.ok_or_else(hidden)?;
    if work.request.status != marketplace::RequestStatus::Confirmed
        || agreement != hex::encode(work.record.agreement)
    {
        return Err(bad("Refresh the confirmed agreement first.").into());
    }
    use marketplace::WorkPhase;
    let accepting_work = matches!(
        work.record.phase,
        WorkPhase::Working | WorkPhase::CorrectionRequested
    );
    let permitted = work.record.phase != WorkPhase::Closed
        && match kind.as_str() {
            "delivery" | "change" => work.role == "specialist" && accepting_work,
            "correction" => {
                work.role == "buyer"
                    && work.record.phase == WorkPhase::Review
                    && work.record.corrections < work.record.policy.max_corrections
            }
            "evidence" | "clause" => work.party() && work.record.dispute.is_none(),
            "settlement" => work.party(),
            "response" => work.case.as_ref().is_some_and(|(c, _)| {
                c.respondent == work.account && c.phase == CasePhase::Response
            }),
            "report" => work.case.as_ref().is_some_and(|(c, _)| {
                matches!(
                    (work.role, c.phase),
                    ("panel", CasePhase::Panel(_)) | ("fallback", CasePhase::Fallback)
                )
            }),
            _ => false,
        };
    if !permitted {
        return Err(hidden().into());
    }
    let data = body::to_bytes(req.into_body(), storage::MAX_BYTES)
        .await
        .map_err(|_| {
            Error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Material exceeds 16 MiB.".to_owned(),
            )
        })?;
    if data.is_empty() || digest != hex::encode(Sha256::digest(&data)) {
        return Err(bad("Supply nonempty bytes and their exact SHA-256 digest.").into());
    }
    let bytes = data.len() as i32;
    let key = storage::object_key(&work.snapshot.key, &proposal, &agreement, &digest);
    storage::configured()
        .await
        .map_err(unavailable)?
        .put(&key, data, &digest)
        .await
        .map_err(unavailable)?;
    sqlx::query("INSERT INTO public.work_materials(proposal_id,deployment,agreement,digest,kind,uploader,bytes,case_id,booking_terms)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING")
        .bind(proposal).bind(work.snapshot.key.clone()).bind(agreement).bind(&digest).bind(kind)
        .bind(actor.id).bind(bytes).bind(work.case_id()).bind(work.request.terms_digest.as_slice()).execute(&w.pool).await.map_err(unavailable)?;
    Ok(Json(json!({"digest":digest,"bytes":bytes})))
}

pub(super) async fn download(
    State(w): State<Workspace>,
    Path((proposal, digest)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, AccessError> {
    let actor = identity::require_actor(&w.pool, &headers, w.mode)
        .await
        .map_err(AccessError::Session)?;
    let work = resolve(&w, &actor, &proposal).await?.ok_or_else(hidden)?;
    let candidates = sqlx::query_as::<_, Material>(
        "SELECT digest,agreement,kind,uploader,bytes,created_at,case_id FROM public.work_materials
        WHERE proposal_id=$1 AND deployment=$2 AND digest=$3 AND booking_terms=$4 ORDER BY created_at DESC",
    )
    .bind(&proposal)
    .bind(&work.snapshot.key)
    .bind(&digest)
    .bind(work.request.terms_digest.as_slice())
    .fetch_all(&w.pool)
    .await
    .map_err(unavailable)?;
    let file = candidates
        .iter()
        .find(|f| allowed(&work, f))
        .ok_or_else(hidden)?;
    let key = storage::object_key(&work.snapshot.key, &proposal, &file.agreement, &file.digest);
    let data = storage::configured()
        .await
        .map_err(unavailable)?
        .get(&key, &digest)
        .await
        .map_err(unavailable)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CONTENT_DISPOSITION, "attachment"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Body::from(data),
    )
        .into_response())
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;

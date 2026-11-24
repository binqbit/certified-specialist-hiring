SELECT p.id, p.client_id, p.specialist_id, p.offer_id, p.offer_revision, p.offer_title,
           p.specialist_name, p.qualifications, p.required_qualification, p.brief_id, p.brief_revision,
           p.title, p.description, p.criteria, to_char(p.deadline, 'YYYY-MM-DD') AS deadline,
           p.status, p.revision, COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'revision', q.revision, 'scope', q.scope, 'criteria', q.criteria,
                    'priceMicroCcd', q.price_micro_ccd, 'minutes', q.minutes,
                    'deadline', to_char(q.deadline, 'YYYY-MM-DD')
                ) ORDER BY q.revision)
                FROM public.market_quotes q WHERE q.proposal_id = p.id
           ), '[]'::jsonb) AS versions
    FROM public.market_proposals p
    WHERE ($1 = p.client_id OR $1 = p.specialist_id) AND ($2::text IS NULL OR p.id = $2)
    ORDER BY p.created_at DESC, p.id

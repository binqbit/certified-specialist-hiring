SELECT p.id, p.client_id, p.specialist_id, p.offer_id, p.offer_revision, p.offer_title, p.offer_description,
           p.specialist_name, p.qualifications, p.required_qualification, p.brief_id, p.brief_revision,
           p.title, p.description, p.criteria, to_char(p.deadline, 'YYYY-MM-DD') AS deadline,
           p.status, p.revision, COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'revision', q.revision, 'proposedBy', q.proposed_by,
                    'clientApproved', client_approval.party IS NOT NULL,
                    'specialistApproved', specialist_approval.party IS NOT NULL, 'scope', q.scope, 'criteria', q.criteria,
                    'priceMicroCcd', q.price_micro_ccd, 'minutes', q.minutes,
                    'deadline', to_char(q.deadline, 'YYYY-MM-DD')
                ) ORDER BY q.revision)
                FROM public.market_quotes q
                LEFT JOIN public.market_quote_approvals client_approval
                  ON (client_approval.proposal_id,client_approval.quote_revision,client_approval.party)=(q.proposal_id,q.revision,'client')
                LEFT JOIN public.market_quote_approvals specialist_approval
                  ON (specialist_approval.proposal_id,specialist_approval.quote_revision,specialist_approval.party)=(q.proposal_id,q.revision,'specialist')
                WHERE q.proposal_id = p.id
           ), '[]'::jsonb) AS versions
    FROM public.market_proposals p
    WHERE ($1 = p.client_id OR $1 = p.specialist_id) AND ($2::text IS NULL OR p.id = $2)
    ORDER BY p.created_at DESC, p.id

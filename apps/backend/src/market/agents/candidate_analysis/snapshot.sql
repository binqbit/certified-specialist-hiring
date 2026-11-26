-- Catalogue and public portfolio filters run before the bounded model comparison.
WITH brief AS (
    SELECT b.revision, b.title, b.description, b.criteria, b.deadline,
        greatest(b.budget_micro_ccd-coalesce(s.cost,0),0)::bigint AS remaining,
        coalesce(r.requirements,'{}') AS requirements
    FROM public.market_briefs b
    LEFT JOIN public.market_agreed_costs s ON s.brief_id=b.id
    LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
    WHERE b.id=$1 AND b.owner_id=$2
), demand AS (
    SELECT brief.*,
      (requirements->>'estimatedMinutes')::integer AS minutes,
      deadline-(now() AT TIME ZONE 'UTC')::date AS first_day,
      least(365,coalesce((requirements->>'latestDeadline')::date,deadline)-(now() AT TIME ZONE 'UTC')::date) AS last_day,
      (SELECT string_agg(array_to_tsvector(ARRAY[term])::text,' | ')::tsquery
       FROM (SELECT term
             FROM unnest(tsvector_to_array(to_tsvector('english',title || ' ' || description || ' ' || criteria))) AS term
             ORDER BY (term=ANY(tsvector_to_array(to_tsvector('english',title)))) DESC, term
             LIMIT 128) keywords) AS search
    FROM brief
), catalogue AS MATERIALIZED (
    SELECT o.id,o.revision,o.hourly_rate_micro_ccd,o.match_search,
      coalesce(t.experience_search,''::tsvector) AS experience_search,
      coalesce(t.deadline_rates,'[]') AS rates,
      (d.requirements->>'specialty' IS NULL OR lower(o.specialty)=lower(d.requirements->>'specialty')) AS specialty_matches,
      (coalesce(jsonb_array_length(d.requirements->'acceptedPolicyIds'),0)=0
          OR coalesce(q.accepted,false)) AS policy_matches,
      coalesce(q.preferred,false) AS preferred,
      coalesce(q.has_programme,false) AS has_programme
    FROM public.market_offers o CROSS JOIN demand d
    LEFT JOIN public.market_offer_terms t ON (t.offer_id,t.revision)=(o.id,o.revision)
    LEFT JOIN LATERAL (
        SELECT bool_or(c->>'policyId' IS NOT NULL) AS has_programme,
               bool_or(d.requirements->'acceptedPolicyIds' ? (c->>'policyId')) AS accepted,
               bool_or(d.requirements->'preferredPolicyIds' ? (c->>'policyId')) AS preferred
        FROM jsonb_array_elements(o.qualifications) AS c
    ) q ON true
    WHERE o.published AND o.owner_id<>$2 AND (o.owner_id LIKE 'local:%')=($2 LIKE 'local:%')
), ranked AS (
    SELECT o.id, o.revision, o.preferred,
      (o.has_programme AND coalesce(rate_fit.affordable,true)) AS potentially_bookable,
      coalesce(ts_rank_cd(o.match_search || o.experience_search,d.search),0) AS relevance,
      coalesce(rate_fit.affordable,true) AS potentially_affordable
    FROM catalogue o CROSS JOIN demand d
    -- Each tier applies after its predecessor and through its own threshold.
    -- Include the default rate for dates after the last threshold. Compare all
    -- applicable tiers inside the client's window using the Rust round-half-up formula.
    LEFT JOIN LATERAL (
        SELECT bool_or(round(o.hourly_rate_micro_ccd::numeric*d.minutes*bps/600000)
                        BETWEEN 1 AND d.remaining) AS affordable
        FROM (SELECT bps, last_day,
                     lag(last_day,1,-1) OVER (ORDER BY last_day) AS previous_day
              FROM (SELECT (tier->>'withinDays')::int AS last_day,
                           (tier->>'multiplierBps')::bigint AS bps
                    FROM jsonb_array_elements(o.rates) AS tier
                    UNION ALL SELECT 366,10000) thresholds) intervals
        WHERE d.minutes IS NOT NULL AND d.first_day BETWEEN 0 AND 365
          AND d.first_day <= last_day AND d.last_day > previous_day
    ) rate_fit ON true
    WHERE o.specialty_matches AND o.policy_matches
), pool AS (
    -- Pin all matching revisions, including later pages. Only compact metadata
    -- and one slice of ranked identifiers leave PostgreSQL.
    SELECT count(*) AS total,
           encode(sha256(convert_to(coalesce(string_agg(jsonb_build_array(id, revision)::text,
               E'\n' ORDER BY id), ''), 'UTF8')), 'hex') AS digest
    FROM catalogue WHERE specialty_matches AND policy_matches
), shortlist AS (
    -- A relevant potentially bookable offer beats a relevant blocked one. If
    -- no bookable source addresses the work, keep relevant external credentials
    -- discoverable and return their explicit booking blockers.
    SELECT * FROM ranked
    ORDER BY potentially_affordable DESC,(potentially_bookable AND relevance>0) DESC,relevance DESC,preferred DESC,id LIMIT $3 OFFSET $4
)
SELECT jsonb_build_object('briefRevision',d.revision,'remaining',d.remaining,
    'pricingDate',(now() AT TIME ZONE 'UTC')::date,
    'candidateCount',p.total,'catalogueDigest',p.digest,
    'emptyReason',CASE WHEN p.total > 0 THEN NULL
            WHEN NOT EXISTS (SELECT FROM catalogue) THEN 'noPublishedOffers'
            WHEN NOT EXISTS (SELECT FROM catalogue WHERE specialty_matches) THEN 'noSpecialtyMatch'
            ELSE 'noAcceptedQualification' END),
    coalesce((SELECT jsonb_agg(jsonb_build_array(id,revision,relevance>0)
        ORDER BY potentially_affordable DESC,(potentially_bookable AND relevance>0) DESC,relevance DESC,preferred DESC,id) FROM shortlist),'[]')
FROM demand d CROSS JOIN pool p

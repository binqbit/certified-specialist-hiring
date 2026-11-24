-- Select from the full published catalogue before inspecting at most eight
-- wallets at one finalized block. All query lexemes come from the brief.
WITH brief AS (
    SELECT b.revision, b.title, b.description, b.criteria,
        greatest(b.budget_micro_ccd-coalesce(s.cost,0),0)::bigint AS remaining,
        coalesce(r.requirements,'{}') AS requirements
    FROM public.market_briefs b
    LEFT JOIN public.market_agreed_costs s ON s.brief_id=b.id
    LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
    WHERE b.id=$1 AND b.owner_id=$2
), demand AS (
    SELECT brief.*,
      (SELECT string_agg(array_to_tsvector(ARRAY[term])::text,' | ')::tsquery
       FROM (SELECT term
             FROM unnest(tsvector_to_array(to_tsvector('english',title || ' ' || description || ' ' || criteria))) AS term
             -- Keep long briefs bounded and preserve title terms first. The
             -- vector serializer quotes lexemes containing query punctuation.
             ORDER BY (term=ANY(tsvector_to_array(to_tsvector('english',title)))) DESC, term
             LIMIT 128) keywords) AS search
    FROM brief
), shortlist AS (
    SELECT o.id, o.revision, count(*) OVER () AS total,
      coalesce(q.preferred,false) AS preferred,
      coalesce(ts_rank_cd(o.match_search,d.search),0) AS relevance
    FROM public.market_offers o CROSS JOIN demand d
    LEFT JOIN LATERAL (
        SELECT bool_or(d.requirements->'acceptedPolicyIds' ? (c->>'policyId')) AS accepted,
               bool_or(d.requirements->'preferredPolicyIds' ? (c->>'policyId')) AS preferred
        FROM jsonb_array_elements(o.qualifications) AS c
    ) q ON true
    WHERE o.published AND o.owner_id<>$2 AND (o.owner_id LIKE 'local:%')=($2 LIKE 'local:%')
      AND (d.requirements->>'specialty' IS NULL OR lower(o.specialty)=lower(d.requirements->>'specialty'))
      AND (coalesce(jsonb_array_length(d.requirements->'acceptedPolicyIds'),0)=0 OR q.accepted)
    ORDER BY relevance DESC,preferred DESC,o.id LIMIT 8
)
SELECT jsonb_build_object('briefRevision',d.revision,'remaining',d.remaining,
    'candidateCount',coalesce((SELECT max(total) FROM shortlist),0),
    'offers',coalesce((SELECT jsonb_agg(jsonb_build_array(id,revision)
        ORDER BY relevance DESC,preferred DESC,id) FROM shortlist),'[]'))
FROM demand d

-- Index the words specialists agreed to publish in this specific offer revision.
-- Identity handles and destinations are deliberately separate from work evidence.
ALTER TABLE public.market_offer_terms ADD COLUMN experience_search tsvector GENERATED ALWAYS AS (
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].title'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].role'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].contribution'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].excerpt'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].webpage.title'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].webpage.excerpt'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].github.language'),'["string"]'),'C') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(evidence,'$[*].github.title'),'["string"]'),'C')
) STORED;

-- Compare material eligibility when a completed wallet report is viewed.
ALTER TABLE public.match_analyses ADD COLUMN gate_hash bytea CHECK(octet_length(gate_hash)=32);
GRANT UPDATE (gate_hash) ON public.match_analyses TO csh_app;

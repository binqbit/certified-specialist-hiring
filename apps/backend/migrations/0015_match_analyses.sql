-- The shortlist ranks matching published offers without repeatedly tokenizing
-- source descriptions on each search. Source links contribute no search terms.
ALTER TABLE public.market_offers ADD COLUMN match_search tsvector GENERATED ALWAYS AS (
    setweight(to_tsvector('english'::regconfig,title),'A') ||
    setweight(to_tsvector('english'::regconfig,specialty),'B') ||
    setweight(to_tsvector('english'::regconfig,description),'C') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(qualifications,'$[*].title'),'["string"]'),'B') ||
    setweight(jsonb_to_tsvector('english'::regconfig,jsonb_path_query_array(qualifications,'$[*].issuer'),'["string"]'),'B')
) STORED;

CREATE TABLE public.match_analyses (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    brief_id text NOT NULL REFERENCES public.market_briefs(id),
    owner_id text NOT NULL,
    -- Includes remaining budget (which may change independently of the brief)
    -- and the ranked offer ids/revisions selected across the published catalogue.
    snapshot jsonb NOT NULL,
    model text NOT NULL,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending','running','completed','failed','stale','unavailable')),
    lease uuid,
    available_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    attempts integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    checked_at timestamptz,
    result jsonb,
    CHECK ((status='running')=(lease IS NOT NULL)),
    CHECK ((status='completed')=(result IS NOT NULL))
);
CREATE UNIQUE INDEX match_analyses_active ON public.match_analyses(brief_id)
    WHERE status IN ('pending','running');
CREATE INDEX match_analyses_history ON public.match_analyses(brief_id,created_at DESC,id DESC);
CREATE INDEX match_analyses_ready ON public.match_analyses(available_at,id)
    WHERE status IN ('pending','running');
GRANT SELECT,INSERT ON public.match_analyses TO csh_app;
GRANT UPDATE (status,lease,attempts,available_at,checked_at,result) ON public.match_analyses TO csh_app;

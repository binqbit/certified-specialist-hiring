-- Latest private analysis for this owner and proposal. This queue grants no
-- negotiation authority and has no relationship to intents or wallet writes.
CREATE TABLE public.proposal_research (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    owner_id text NOT NULL,
    id uuid NOT NULL UNIQUE DEFAULT gen_random_uuid(),
    snapshot bytea NOT NULL CHECK (octet_length(snapshot)=32),
    model text NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','completed','stale','failed','unavailable')),
    attempts integer NOT NULL DEFAULT 0,
    available_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    lease uuid,
    checked_at timestamptz,
    report jsonb,
    gate_hash bytea CHECK (octet_length(gate_hash)=32),
    PRIMARY KEY (proposal_id,owner_id),
    CHECK ((status='running')=(lease IS NOT NULL)),
    CHECK ((status='completed')=(report IS NOT NULL)),
    CHECK ((status='completed')=(gate_hash IS NOT NULL))
);
CREATE INDEX proposal_research_ready ON public.proposal_research(available_at,id) WHERE status IN ('pending','running');
GRANT SELECT,INSERT,UPDATE ON public.proposal_research TO csh_app;

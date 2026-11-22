CREATE TABLE public.market_offers (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
    owner_id text NOT NULL,
    owner_name text NOT NULL,
    title text NOT NULL,
    specialty text NOT NULL,
    description text NOT NULL,
    hourly_rate_micro_ccd bigint NOT NULL CHECK (hourly_rate_micro_ccd BETWEEN 1 AND 9007199254740991),
    qualifications jsonb NOT NULL CHECK (jsonb_typeof(qualifications) = 'array'),
    published boolean NOT NULL,
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0)
);
CREATE INDEX market_offers_owner ON public.market_offers (owner_id);

CREATE TABLE public.market_briefs (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
    owner_id text NOT NULL,
    title text NOT NULL,
    description text NOT NULL,
    criteria text NOT NULL,
    budget_micro_ccd bigint NOT NULL CHECK (budget_micro_ccd BETWEEN 1 AND 9007199254740991),
    deadline date NOT NULL,
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX market_briefs_owner ON public.market_briefs (owner_id, created_at DESC);

-- Invitations retain exactly the brief and offer facts the client shared.
-- The client's private spending ceiling belongs only to the original brief.
CREATE TABLE public.market_proposals (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
    client_id text NOT NULL,
    specialist_id text NOT NULL CHECK (specialist_id <> client_id),
    offer_id text NOT NULL REFERENCES public.market_offers(id),
    offer_revision integer NOT NULL,
    offer_title text NOT NULL,
    specialist_name text NOT NULL,
    qualifications jsonb NOT NULL CHECK (jsonb_typeof(qualifications) = 'array'),
    required_qualification jsonb,
    brief_id text NOT NULL REFERENCES public.market_briefs(id),
    brief_revision integer NOT NULL,
    title text NOT NULL,
    description text NOT NULL,
    criteria text NOT NULL,
    deadline date NOT NULL,
    status text NOT NULL DEFAULT 'invited' CHECK (status IN ('invited','quoted','agreed','declined')),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX market_proposals_client ON public.market_proposals (client_id, created_at DESC);
CREATE INDEX market_proposals_specialist ON public.market_proposals (specialist_id, created_at DESC);
CREATE UNIQUE INDEX market_proposals_one_open ON public.market_proposals (brief_id, offer_id)
    WHERE status <> 'declined';

CREATE TABLE public.market_quotes (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    revision integer NOT NULL CHECK (revision > 1),
    scope text NOT NULL,
    criteria text NOT NULL,
    price_micro_ccd bigint NOT NULL CHECK (price_micro_ccd BETWEEN 1 AND 9007199254740991),
    minutes integer NOT NULL CHECK (minutes > 0),
    deadline date NOT NULL,
    PRIMARY KEY (proposal_id, revision)
);

CREATE TABLE public.market_mutations (
    actor_id text NOT NULL,
    request_key text NOT NULL,
    digest bytea NOT NULL,
    response jsonb,
    PRIMARY KEY (actor_id, request_key)
);

GRANT SELECT, INSERT ON public.market_offers, public.market_briefs, public.market_proposals,
    public.market_quotes, public.market_mutations TO csh_app;
GRANT UPDATE (title, specialty, description, hourly_rate_micro_ccd, qualifications, published, revision)
    ON public.market_offers TO csh_app;
GRANT UPDATE (title, description, criteria, budget_micro_ccd, deadline, revision)
    ON public.market_briefs TO csh_app;
GRANT UPDATE (status, revision) ON public.market_proposals TO csh_app;
GRANT UPDATE (response) ON public.market_mutations TO csh_app;

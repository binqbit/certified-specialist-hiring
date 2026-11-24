-- Policies, grants and shared quote revisions have independent histories.
CREATE TABLE public.agent_quote_policies (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    owner_id text NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    min_price_micro_ccd bigint NOT NULL CHECK (min_price_micro_ccd > 0),
    max_price_micro_ccd bigint NOT NULL CHECK (max_price_micro_ccd BETWEEN min_price_micro_ccd AND 9007199254740991),
    max_minutes integer NOT NULL CHECK (max_minutes > 0),
    latest_deadline date NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (proposal_id, owner_id, revision)
);

-- One first-party negotiator represents this owner on this proposal. A new
-- policy requires fresh permission. An explicit revocation appends a row.
CREATE TABLE public.agent_quote_mandates (
    proposal_id text NOT NULL,
    owner_id text NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    policy_revision integer NOT NULL,
    proposal_revision integer NOT NULL CHECK (proposal_revision > 0),
    allow_propose_quote boolean NOT NULL,
    expires_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (allow_propose_quote = (expires_at IS NOT NULL)),
    PRIMARY KEY (proposal_id, owner_id, revision),
    FOREIGN KEY (proposal_id, owner_id, policy_revision)
        REFERENCES public.agent_quote_policies(proposal_id, owner_id, revision)
);

CREATE TABLE public.agent_intent_receipts (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    owner_id text NOT NULL,
    request_key text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('proposeQuote','requestOwnerReview')),
    outcome text NOT NULL CHECK (outcome IN ('draft','ownerReview','quotePublished')),
    reason text NOT NULL,
    proposal_revision integer NOT NULL CHECK (proposal_revision > 0),
    policy_revision integer NOT NULL CHECK (policy_revision >= 0),
    mandate_revision integer NOT NULL CHECK (mandate_revision >= 0),
    quote_revision integer,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((quote_revision IS NOT NULL) = (outcome = 'quotePublished')),
    PRIMARY KEY (owner_id, request_key),
    FOREIGN KEY (owner_id, request_key) REFERENCES public.market_mutations(actor_id, request_key),
    FOREIGN KEY (proposal_id, quote_revision) REFERENCES public.market_quotes(proposal_id, revision)
);
CREATE INDEX agent_intent_history ON public.agent_intent_receipts(proposal_id, owner_id, created_at DESC);

GRANT SELECT, INSERT ON public.agent_quote_policies, public.agent_quote_mandates,
    public.agent_intent_receipts TO csh_app;

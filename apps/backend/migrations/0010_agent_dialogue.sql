-- A mandate can independently enable numeric offers and a closed set of shared questions.
ALTER TABLE public.agent_quote_mandates DROP CONSTRAINT agent_quote_mandates_check;
ALTER TABLE public.agent_quote_mandates ADD COLUMN allow_clarification boolean NOT NULL DEFAULT false;
ALTER TABLE public.agent_quote_mandates ADD CHECK (
    (allow_propose_quote OR allow_clarification) = (expires_at IS NOT NULL)
);

ALTER TABLE public.agent_intent_receipts DROP CONSTRAINT agent_intent_receipts_kind_check;
ALTER TABLE public.agent_intent_receipts ADD CHECK (
    kind IN ('proposeQuote','proposeCounteroffer','requestOwnerReview','askClarification','answerClarification')
);
ALTER TABLE public.agent_intent_receipts DROP CONSTRAINT agent_intent_receipts_outcome_check;
ALTER TABLE public.agent_intent_receipts ADD CHECK (
    outcome IN ('draft','ownerReview','quotePublished','questionShared','answerShared')
);

CREATE TABLE public.agent_owner_reviews (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
    owner_id text NOT NULL,
    request_key text NOT NULL,
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    proposal_revision integer NOT NULL CHECK (proposal_revision>0),
    policy_revision integer NOT NULL,
    mandate_revision integer NOT NULL,
    reason text NOT NULL,
    terms jsonb,
    resolution text CHECK (resolution IN ('resume','end')),
    resolved_at timestamptz,
    followup_job_id uuid,
    CHECK ((resolution IS NULL) = (resolved_at IS NULL)),
    UNIQUE (owner_id,request_key),
    FOREIGN KEY (owner_id,request_key) REFERENCES public.market_mutations(actor_id,request_key)
);
CREATE INDEX agent_open_reviews ON public.agent_owner_reviews(proposal_id,owner_id) WHERE resolution IS NULL;
-- Preserve the existing owner's still-current requests across an upgrade.
INSERT INTO public.agent_owner_reviews(owner_id,request_key,proposal_id,proposal_revision,policy_revision,mandate_revision,reason)
SELECT r.owner_id,r.request_key,r.proposal_id,r.proposal_revision,r.policy_revision,r.mandate_revision,'ownerDecision'
FROM public.agent_intent_receipts r JOIN public.market_proposals p ON p.id=r.proposal_id
WHERE r.outcome='ownerReview' AND p.revision=r.proposal_revision AND p.status IN ('quoted','invited');

CREATE TABLE public.agent_clarifications (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    proposal_revision integer NOT NULL CHECK (proposal_revision>0),
    asked_by text NOT NULL,
    topic text NOT NULL CHECK (topic IN ('scope','acceptanceCriteria','deadline','effort','qualification')),
    asked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    answer text CHECK (answer IN ('confirmed','needsRevision')),
    answered_by text CHECK (answered_by<>asked_by),
    answered_at timestamptz,
    CHECK ((answer IS NULL) = (answered_by IS NULL) AND (answer IS NULL) = (answered_at IS NULL)),
    UNIQUE(proposal_id,proposal_revision,asked_by,topic)
);
GRANT SELECT,INSERT ON public.agent_owner_reviews,public.agent_clarifications TO csh_app;
GRANT UPDATE(resolution,resolved_at,followup_job_id) ON public.agent_owner_reviews TO csh_app;
GRANT UPDATE(answer,answered_by,answered_at) ON public.agent_clarifications TO csh_app;

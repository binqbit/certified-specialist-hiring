ALTER TABLE public.market_quotes ADD COLUMN proposed_by text NOT NULL DEFAULT 'specialist'
    CHECK (proposed_by IN ('specialist','specialistAgent','clientAgent'));

UPDATE public.market_quotes q SET proposed_by='specialistAgent'
FROM public.agent_intent_receipts r
WHERE q.proposal_id=r.proposal_id AND q.revision=r.quote_revision AND r.outcome='quotePublished';

CREATE TABLE public.market_quote_approvals (
    proposal_id text NOT NULL,
    quote_revision integer NOT NULL,
    party text NOT NULL CHECK (party IN ('client','specialist')),
    approved_at timestamptz DEFAULT clock_timestamp(),
    PRIMARY KEY (proposal_id,quote_revision,party),
    FOREIGN KEY (proposal_id,quote_revision) REFERENCES public.market_quotes(proposal_id,revision)
);

-- Earlier versions did not record approval times. Only backfill acts an owner took.
INSERT INTO public.market_quote_approvals(proposal_id,quote_revision,party,approved_at)
SELECT proposal_id, revision, 'specialist', NULL FROM public.market_quotes WHERE proposed_by='specialist';
INSERT INTO public.market_quote_approvals(proposal_id,quote_revision,party,approved_at)
SELECT id, revision-1, 'client', NULL FROM public.market_proposals WHERE status='agreed';

-- Keep the frozen booking reference. A signed legacy transaction may still be in flight.
ALTER TABLE public.market_proposals DROP CONSTRAINT market_proposals_status_check;
ALTER TABLE public.market_proposals ADD CHECK (status IN ('invited','quoted','agreed','declined','legacyReview'));
UPDATE public.market_proposals p SET status='legacyReview'
FROM public.market_quotes q WHERE p.status='agreed' AND q.proposal_id=p.id
    AND q.revision=p.revision-1 AND q.proposed_by='specialistAgent';

CREATE OR REPLACE VIEW public.market_agreed_costs AS
    SELECT p.brief_id,SUM(q.price_micro_ccd) AS cost
    FROM public.market_proposals p
    JOIN public.market_quotes q ON q.proposal_id=p.id AND q.revision=p.revision-1
    WHERE p.status='agreed' OR (p.status='legacyReview'
        AND EXISTS (SELECT FROM public.booking_keys k WHERE k.proposal_id=p.id))
    GROUP BY p.brief_id;

GRANT SELECT,INSERT ON public.market_quote_approvals TO csh_app;

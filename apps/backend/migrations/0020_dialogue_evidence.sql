ALTER TABLE public.agent_clarifications
    DROP CONSTRAINT agent_clarifications_topic_check,
    ADD CHECK (topic IN ('scope','acceptanceCriteria','deadline','effort','qualification','portfolioContribution','projectMaterials')),
    DROP CONSTRAINT agent_clarifications_answer_check,
    ADD CHECK (answer IN ('confirmed','needsRevision','notKnown')),
    ADD COLUMN human_question boolean NOT NULL DEFAULT false,
    ADD COLUMN question_text text CHECK (question_text IS NULL OR human_question AND length(question_text) BETWEEN 1 AND 1200),
    ADD COLUMN human_reply boolean NOT NULL DEFAULT false,
    ADD COLUMN note text,
    ADD COLUMN source_url text,
    ADD CHECK (NOT human_reply OR answer IS NOT NULL),
    ADD CHECK (note IS NULL OR human_reply AND length(note) BETWEEN 1 AND 1200),
    ADD CHECK (source_url IS NULL OR note IS NOT NULL AND length(source_url)<=2048);
GRANT UPDATE (human_reply,note,source_url) ON public.agent_clarifications TO csh_app;

-- The current row is a sound backfill only when it still represents the
-- invited revision. Older unavailable descriptions remain unknown.
ALTER TABLE public.market_proposals ADD COLUMN offer_description text;
UPDATE public.market_proposals p SET offer_description=o.description
    FROM public.market_offers o WHERE (p.offer_id,p.offer_revision)=(o.id,o.revision);

-- Re-read terminal work projections written before the outcome was recorded.
-- The next successful closed snapshot is terminal even if outcome is null.
UPDATE public.booking_sync SET next_read=clock_timestamp()
    WHERE next_read='infinity' AND snapshot#>>'{work,phase}'='Closed'
      AND NOT ((snapshot->'work') ? 'outcome');

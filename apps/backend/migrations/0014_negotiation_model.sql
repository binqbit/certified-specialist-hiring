-- Each participant authorizes external analysis separately, for a bounded number of turns.
CREATE TABLE public.agent_model_sessions (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    owner_id text NOT NULL,
    generation uuid NOT NULL DEFAULT gen_random_uuid(),
    policy_revision integer NOT NULL,
    mandate_revision integer NOT NULL,
    model text NOT NULL,
    enabled boolean NOT NULL,
    remaining integer NOT NULL CHECK (remaining BETWEEN 0 AND 3),
    PRIMARY KEY (proposal_id, owner_id)
);
GRANT SELECT, INSERT, UPDATE ON public.agent_model_sessions TO csh_app;

ALTER TABLE public.agent_jobs
    ADD COLUMN model_generation uuid,
    ADD COLUMN model_revision integer,
    ADD COLUMN explanation text,
    ADD COLUMN failure text,
    DROP CONSTRAINT agent_jobs_check,
    ADD CHECK (action IS NOT NULL OR incoming_revision IS NOT NULL OR model_generation IS NOT NULL),
    ADD CHECK ((model_generation IS NULL)=(model_revision IS NULL));
GRANT UPDATE(explanation,failure) ON public.agent_jobs TO csh_app;

-- Caller holds the proposal lock. Debiting a turn and recording its durable job commit together.
CREATE FUNCTION public.schedule_model_turn(proposal text, recipient text, revision integer)
RETURNS boolean LANGUAGE plpgsql AS $$
DECLARE session_id uuid;
BEGIN
    UPDATE public.agent_model_sessions s SET remaining=remaining-1
    WHERE s.proposal_id=proposal AND s.owner_id=recipient AND s.enabled AND s.remaining>0
      AND s.policy_revision=(SELECT max(p.revision) FROM public.agent_quote_policies p
                             WHERE p.proposal_id=proposal AND p.owner_id=recipient)
      AND s.mandate_revision=(SELECT max(m.revision) FROM public.agent_quote_mandates m
                              WHERE m.proposal_id=proposal AND m.owner_id=recipient)
      AND EXISTS (SELECT FROM public.agent_quote_mandates m WHERE m.proposal_id=proposal
                  AND m.owner_id=recipient AND m.revision=s.mandate_revision AND m.expires_at>clock_timestamp())
    RETURNING generation INTO session_id;
    IF NOT FOUND THEN RETURN false; END IF;
    INSERT INTO public.agent_jobs(proposal_id,owner_id,model_generation,model_revision)
    VALUES(proposal,recipient,session_id,revision);
    RETURN true;
END $$;

DROP TRIGGER queue_incoming_quote ON public.agent_intent_receipts;
DROP FUNCTION public.queue_incoming_quote();

-- Human quotes can also wake an opted-in client. Keep the original recipient
-- review when a delegated quote reaches someone who has no model turns available.
CREATE FUNCTION public.route_quote_to_agent() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE recipient text;
BEGIN
    SELECT CASE WHEN NEW.proposed_by='clientAgent' THEN specialist_id ELSE client_id END
      INTO STRICT recipient FROM public.market_proposals WHERE id=NEW.proposal_id;
    IF NOT public.schedule_model_turn(NEW.proposal_id,recipient,NEW.revision)
       AND NEW.proposed_by IN ('clientAgent','specialistAgent') THEN
        INSERT INTO public.agent_jobs(proposal_id,owner_id,incoming_revision)
        VALUES(NEW.proposal_id,recipient,NEW.revision);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER route_quote_to_agent AFTER INSERT ON public.market_quotes
FOR EACH ROW EXECUTE FUNCTION public.route_quote_to_agent();

CREATE FUNCTION public.route_clarification_to_agent() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE recipient text;
BEGIN
    IF NEW.answer IS NULL THEN
        SELECT CASE WHEN client_id=NEW.asked_by THEN specialist_id ELSE client_id END
          INTO STRICT recipient FROM public.market_proposals WHERE id=NEW.proposal_id;
    ELSE
        recipient := NEW.asked_by;
    END IF;
    PERFORM public.schedule_model_turn(NEW.proposal_id,recipient,NEW.proposal_revision);
    RETURN NEW;
END $$;
CREATE TRIGGER route_clarification_to_agent AFTER INSERT OR UPDATE OF answer ON public.agent_clarifications
FOR EACH ROW EXECUTE FUNCTION public.route_clarification_to_agent();

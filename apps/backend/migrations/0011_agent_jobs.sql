CREATE TABLE public.agent_jobs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    owner_id text NOT NULL,
    action jsonb,
    -- An incoming quote requests a private review by its recipient. Its terms
    -- and recipient are read from the shared proposal, never from model text.
    incoming_revision integer,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending','running','completed','stale','refused')),
    available_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    lease uuid,
    attempts integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    finished_at timestamptz,
    CHECK (action IS NOT NULL OR incoming_revision IS NOT NULL),
    CHECK ((status='running')=(lease IS NOT NULL)),
    UNIQUE (proposal_id, owner_id, incoming_revision)
);
CREATE INDEX agent_jobs_ready ON public.agent_jobs(available_at, id) WHERE status IN ('pending','running');
CREATE INDEX agent_jobs_owner ON public.agent_jobs(proposal_id,owner_id,created_at DESC);
GRANT SELECT,INSERT ON public.agent_jobs TO csh_app;
GRANT UPDATE(status,available_at,lease,attempts,finished_at,action) ON public.agent_jobs TO csh_app;

CREATE FUNCTION public.queue_incoming_quote() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO public.agent_jobs(proposal_id, owner_id, incoming_revision)
    SELECT NEW.proposal_id, CASE WHEN NEW.owner_id=p.client_id THEN p.specialist_id ELSE p.client_id END, NEW.quote_revision
    FROM public.market_proposals p WHERE p.id=NEW.proposal_id;
    RETURN NEW;
END
$$;
CREATE TRIGGER queue_incoming_quote AFTER INSERT ON public.agent_intent_receipts
FOR EACH ROW WHEN (NEW.quote_revision IS NOT NULL) EXECUTE FUNCTION public.queue_incoming_quote();

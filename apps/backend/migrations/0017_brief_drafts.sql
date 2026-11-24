-- One editable suggestion per account. Only the ordinary briefs API creates a brief.
CREATE TABLE public.agent_brief_drafts (
    owner_id text PRIMARY KEY,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    description text,
    model text NOT NULL,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending','running','completed','failed','unavailable')),
    attempts integer NOT NULL DEFAULT 0,
    lease uuid,
    available_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    draft jsonb,
    CHECK ((status = 'running') = (lease IS NOT NULL)),
    CHECK ((status = 'completed') = (draft IS NOT NULL)),
    CHECK ((status IN ('pending','running')) = (description IS NOT NULL))
);
CREATE INDEX agent_brief_drafts_ready ON public.agent_brief_drafts(available_at)
    WHERE status IN ('pending','running');
GRANT SELECT, INSERT, UPDATE ON public.agent_brief_drafts TO csh_app;

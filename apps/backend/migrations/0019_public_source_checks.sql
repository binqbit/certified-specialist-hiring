-- Immutable provider observations may be shared only by the owner that requested the check.
CREATE TABLE public.market_source_checks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    provider text NOT NULL CHECK (provider IN ('github','webpage')),
    owner_id text NOT NULL,
    url text NOT NULL,
    checked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    metadata jsonb NOT NULL
);
CREATE INDEX market_source_checks_owner_url ON public.market_source_checks(owner_id, provider, url, checked_at DESC);
GRANT SELECT, INSERT ON public.market_source_checks TO csh_app;

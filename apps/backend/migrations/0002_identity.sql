CREATE TABLE public.web_sessions (
    token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    actor_id text NOT NULL,
    expires_at timestamptz NOT NULL
);

CREATE INDEX web_sessions_expiry ON public.web_sessions (expires_at);
GRANT SELECT, INSERT, DELETE ON public.web_sessions TO csh_app;

CREATE TABLE public.wallet_challenges (
    nonce bytea PRIMARY KEY CHECK (octet_length(nonce) = 32),
    browser_hash bytea NOT NULL UNIQUE CHECK (octet_length(browser_hash) = 32),
    account text NOT NULL,
    origin text NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '5 minutes')
);

CREATE INDEX wallet_challenges_expiry ON public.wallet_challenges (expires_at);
GRANT SELECT, INSERT, DELETE ON public.wallet_challenges TO csh_app;
GRANT UPDATE (nonce, account, origin, expires_at) ON public.wallet_challenges TO csh_app;

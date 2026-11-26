-- Only the dedicated signer can report availability for its deployment and receipt key.
CREATE TABLE public.delivery_signer_health (
    deployment text NOT NULL,
    public_key bytea NOT NULL CHECK (octet_length(public_key) = 32),
    last_seen_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (deployment, public_key)
);
GRANT SELECT ON public.delivery_signer_health TO csh_app;

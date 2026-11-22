-- One wallet request ID per agreement and deployment, including across devices and retries.
CREATE TABLE public.booking_keys (
    proposal_id text NOT NULL REFERENCES public.market_proposals(id),
    deployment text NOT NULL,
    salt bytea NOT NULL CHECK (octet_length(salt) = 32),
    PRIMARY KEY (proposal_id, deployment)
);
CREATE TABLE public.booking_reviews (
    proposal_id text NOT NULL,
    deployment text NOT NULL,
    terms_digest bytea NOT NULL CHECK (octet_length(terms_digest) = 32),
    review jsonb NOT NULL,
    PRIMARY KEY (proposal_id, deployment, terms_digest),
    FOREIGN KEY (proposal_id, deployment) REFERENCES public.booking_keys
);
GRANT SELECT, INSERT ON public.booking_keys, public.booking_reviews TO csh_app;

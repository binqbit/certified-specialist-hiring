-- Reserve one wallet action per owner and booking before the extension is asked
-- to sign. Only the hash of the reviewed parameter survives the HTTP request.
CREATE TABLE public.wallet_attempts (
    id uuid PRIMARY KEY,
    proposal_id text NOT NULL,
    deployment text NOT NULL,
    actor text NOT NULL,
    method text NOT NULL,
    target_index text NOT NULL,
    target_subindex text NOT NULL,
    target_module text NOT NULL,
    parameter_digest bytea NOT NULL CHECK (octet_length(parameter_digest)=32),
    amount text NOT NULL,
    overtime jsonb,
    after_height bigint NOT NULL,
    state text NOT NULL DEFAULT 'awaiting' CHECK (state IN ('awaiting','submitted','late','succeeded','rejected','cancelled')),
    tx_hash text CHECK (tx_hash ~ '^[0-9a-f]{64}$'),
    block_hash text,
    tx_index bigint,
    reason text,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    next_check timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (proposal_id,deployment) REFERENCES public.booking_keys,
    CHECK ((state IN ('submitted','late','succeeded','rejected')) = (tx_hash IS NOT NULL)),
    CHECK ((state IN ('succeeded','rejected')) = (block_hash IS NOT NULL)),
    CHECK ((state IN ('succeeded','rejected')) = (tx_index IS NOT NULL))
);
-- A hash may arrive from an open wallet after a different device marked that
-- intent unsubmitted. Its late reconciliation must coexist with any subsequent
-- primary attempt. A late hash blocks preparation of additional actions.
CREATE UNIQUE INDEX wallet_one_active_attempt ON public.wallet_attempts(proposal_id,deployment,actor)
    WHERE state IN ('awaiting','submitted');
CREATE UNIQUE INDEX wallet_finalized_transaction ON public.wallet_attempts(deployment,tx_hash)
    WHERE state IN ('succeeded','rejected');
CREATE INDEX wallet_submitted_due ON public.wallet_attempts(deployment,next_check) WHERE state IN ('submitted','late');
CREATE INDEX wallet_attempt_history ON public.wallet_attempts(proposal_id,deployment,actor,created_at DESC);
GRANT SELECT,INSERT ON public.wallet_attempts TO csh_app;
GRANT UPDATE(state,tx_hash,block_hash,tx_index,reason,next_check) ON public.wallet_attempts TO csh_app;

-- Each prepared request has a durable polling cursor. It also covers wallet
-- submissions that finalize after the tab or worker which initiated them exits.
CREATE TABLE public.booking_sync (
    proposal_id text NOT NULL,
    deployment text NOT NULL,
    next_read timestamptz NOT NULL DEFAULT clock_timestamp(),
    block_height bigint,
    block_hash text,
    checked_at timestamptz,
    snapshot jsonb,
    PRIMARY KEY (proposal_id,deployment),
    FOREIGN KEY (proposal_id,deployment) REFERENCES public.booking_keys
);
CREATE INDEX booking_sync_due ON public.booking_sync(deployment,next_read);
INSERT INTO public.booking_sync(proposal_id,deployment) SELECT proposal_id,deployment FROM public.booking_keys;
CREATE FUNCTION public.track_booking_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO public.booking_sync(proposal_id,deployment) VALUES (NEW.proposal_id,NEW.deployment);
    RETURN NEW;
END
$$;
CREATE TRIGGER track_booking_key AFTER INSERT ON public.booking_keys
FOR EACH ROW EXECUTE FUNCTION public.track_booking_key();
GRANT SELECT,INSERT ON public.booking_sync TO csh_app;
GRANT UPDATE(next_read,block_height,block_hash,checked_at,snapshot) ON public.booking_sync TO csh_app;

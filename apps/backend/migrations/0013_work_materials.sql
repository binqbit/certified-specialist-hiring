CREATE TABLE public.work_materials (
    proposal_id text NOT NULL,
    deployment text NOT NULL,
    agreement text NOT NULL CHECK (agreement ~ '^[0-9a-f]{64}$'),
    digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
    kind text NOT NULL CHECK (kind IN ('delivery','change','correction','clause','evidence','response','report','settlement')),
    uploader text NOT NULL,
    bytes integer NOT NULL CHECK (bytes BETWEEN 1 AND 16777216),
    case_id text,
    booking_terms bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (proposal_id,deployment,agreement,digest,kind,uploader),
    FOREIGN KEY (proposal_id,deployment,booking_terms) REFERENCES public.booking_reviews(proposal_id,deployment,terms_digest)
);
CREATE TABLE public.delivery_receipts (
    proposal_id text NOT NULL,
    deployment text NOT NULL,
    agreement text NOT NULL,
    digest text NOT NULL,
    uploader text NOT NULL,
    kind text NOT NULL DEFAULT 'delivery' CHECK (kind='delivery'),
    granted_at bigint NOT NULL CHECK (granted_at>=0),
    signature bytea NOT NULL CHECK (octet_length(signature)=64),
    PRIMARY KEY (proposal_id,deployment,agreement,digest),
    FOREIGN KEY (proposal_id,deployment,agreement,digest,kind,uploader) REFERENCES public.work_materials
);
GRANT SELECT,INSERT ON public.work_materials TO csh_app;
GRANT SELECT ON public.delivery_receipts TO csh_app;

CREATE TABLE public.delivery_checks (
    proposal_id text NOT NULL, deployment text NOT NULL, agreement text NOT NULL, digest text NOT NULL,
    next_read timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (proposal_id,deployment,agreement,digest)
);
CREATE INDEX delivery_checks_due ON public.delivery_checks(deployment,next_read);
CREATE FUNCTION public.schedule_delivery_check() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog AS $$
BEGIN
    INSERT INTO public.delivery_checks(proposal_id,deployment,agreement,digest)
    VALUES(NEW.proposal_id,NEW.deployment,NEW.agreement,NEW.digest);
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION public.schedule_delivery_check() FROM PUBLIC;
CREATE TRIGGER schedule_delivery_check AFTER INSERT ON public.work_materials
FOR EACH ROW WHEN (NEW.kind='delivery') EXECUTE FUNCTION public.schedule_delivery_check();
CREATE VIEW public.delivery_recipients AS
SELECT m.proposal_id,m.deployment,m.agreement,m.digest,m.booking_terms,k.salt,p.client_id,p.specialist_id
FROM public.work_materials m JOIN public.booking_keys k USING (proposal_id,deployment)
JOIN public.market_proposals p ON p.id=m.proposal_id
WHERE m.kind='delivery' AND m.uploader=p.specialist_id;
